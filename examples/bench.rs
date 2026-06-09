use std::fs::{File, create_dir_all};
use std::hint::black_box;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use qsim_core::{Complex, State};

fn main() {
    let config = Config::from_env();
    let mut results = Vec::new();

    for &num_qubits in &config.sizes {
        results.extend(run_micro_benchmarks(
            num_qubits,
            config.micro_depth,
            config.repeats,
            config.warmup,
        ));
        results.push(run_macro_benchmark(
            num_qubits,
            config.depth,
            config.repeats,
            config.warmup,
        ));
    }

    if let Some(only) = &config.only {
        results.retain(|result| only.iter().any(|name| name == &result.benchmark));
    }

    print_results(&results);
    if let Some(path) = config.csv {
        write_csv(&path, &results).expect("write benchmark csv");
        println!("\nwrote csv: {}", path.display());
    }
}

#[derive(Debug)]
struct Config {
    sizes: Vec<usize>,
    depth: usize,
    micro_depth: usize,
    repeats: usize,
    warmup: usize,
    only: Option<Vec<String>>,
    csv: Option<PathBuf>,
}

impl Config {
    fn from_env() -> Self {
        let mut sizes = vec![12, 16, 20];
        let mut depth = 20;
        let mut micro_depth = 20;
        let mut repeats = 5;
        let mut warmup = 1;
        let mut only = None;
        let mut csv = None;

        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--heavy" => {
                    if !sizes.contains(&24) {
                        sizes.push(24);
                    }
                }
                "--sizes" => {
                    let value = args
                        .next()
                        .expect("--sizes requires a comma-separated value");
                    sizes = value
                        .split(',')
                        .map(|part| part.parse::<usize>().expect("invalid qubit size"))
                        .collect();
                }
                "--depth" => {
                    depth = args
                        .next()
                        .expect("--depth requires a value")
                        .parse()
                        .expect("invalid depth");
                }
                "--micro-depth" => {
                    micro_depth = args
                        .next()
                        .expect("--micro-depth requires a value")
                        .parse()
                        .expect("invalid micro depth");
                }
                "--repeats" => {
                    repeats = args
                        .next()
                        .expect("--repeats requires a value")
                        .parse()
                        .expect("invalid repeats");
                    assert!(repeats > 0, "--repeats must be greater than zero");
                }
                "--warmup" => {
                    warmup = args
                        .next()
                        .expect("--warmup requires a value")
                        .parse()
                        .expect("invalid warmup");
                }
                "--only" => {
                    let value = args.next().expect("--only requires a comma-separated value");
                    only = Some(
                        value
                            .split(',')
                            .filter(|part| !part.is_empty())
                            .map(str::to_string)
                            .collect(),
                    );
                }
                "--csv" => {
                    csv = Some(PathBuf::from(
                        args.next().expect("--csv requires a file path"),
                    ));
                }
                "--help" | "-h" => {
                    print_help();
                    std::process::exit(0);
                }
                other => panic!("unknown argument: {other}"),
            }
        }

        Self {
            sizes,
            depth,
            micro_depth,
            repeats,
            warmup,
            only,
            csv,
        }
    }
}

#[derive(Debug)]
struct BenchResult {
    backend: &'static str,
    benchmark: String,
    qubits: usize,
    depth: usize,
    repeats: usize,
    gates: usize,
    amplitude_updates: u128,
    min_elapsed: Duration,
    median_elapsed: Duration,
    max_elapsed: Duration,
}

impl BenchResult {
    fn min_ms(&self) -> f64 {
        self.min_elapsed.as_secs_f64() * 1_000.0
    }

    fn median_ms(&self) -> f64 {
        self.median_elapsed.as_secs_f64() * 1_000.0
    }

    fn max_ms(&self) -> f64 {
        self.max_elapsed.as_secs_f64() * 1_000.0
    }

    fn throughput(&self) -> f64 {
        self.gates as f64 / self.median_elapsed.as_secs_f64()
    }

    fn ns_per_amplitude(&self) -> f64 {
        self.median_elapsed.as_secs_f64() * 1_000_000_000.0 / self.amplitude_updates as f64
    }

    fn amplitude_updates_per_sec(&self) -> f64 {
        self.amplitude_updates as f64 / self.median_elapsed.as_secs_f64()
    }
}

fn run_micro_benchmarks(
    num_qubits: usize,
    depth: usize,
    repeats: usize,
    warmup: usize,
) -> Vec<BenchResult> {
    let mut results = vec![
        bench_1q_gate("x", num_qubits, depth, repeats, warmup, |state, target| {
            state.apply_x(target)
        }),
        bench_1q_gate("h", num_qubits, depth, repeats, warmup, |state, target| {
            state.apply_h(target)
        }),
        bench_1q_gate("rz", num_qubits, depth, repeats, warmup, |state, target| {
            state.apply_rz(target, 0.125)
        }),
        bench_1q_gate("z", num_qubits, depth, repeats, warmup, |state, target| {
            state.apply_z(target)
        }),
        bench_1q_gate("s", num_qubits, depth, repeats, warmup, |state, target| {
            state.apply_s(target)
        }),
        bench_1q_gate("sd", num_qubits, depth, repeats, warmup, |state, target| {
            state.apply_sd(target)
        }),
        bench_1q_gate("t", num_qubits, depth, repeats, warmup, |state, target| {
            state.apply_t(target)
        }),
        bench_1q_gate("td", num_qubits, depth, repeats, warmup, |state, target| {
            state.apply_td(target)
        }),
        bench_2q_gate(
            "cx",
            num_qubits,
            depth,
            repeats,
            warmup,
            cx_amplitude_updates_per_gate(num_qubits),
            |state, control, target| state.apply_cx(control, target),
        ),
        bench_2q_gate(
            "cz",
            num_qubits,
            depth,
            repeats,
            warmup,
            two_mask_amplitude_updates_per_gate(num_qubits),
            |state, control, target| state.apply_cz(control, target),
        ),
        bench_2q_gate(
            "cy",
            num_qubits,
            depth,
            repeats,
            warmup,
            two_mask_amplitude_updates_per_gate(num_qubits),
            |state, control, target| state.apply_cy(control, target),
        ),
        bench_2q_gate(
            "swap",
            num_qubits,
            depth,
            repeats,
            warmup,
            two_mask_amplitude_updates_per_gate(num_qubits),
            |state, control, target| state.apply_swap(control, target),
        ),
        bench_3q_gate(
            "ccx",
            num_qubits,
            depth,
            repeats,
            warmup,
            state_len_div_4(num_qubits),
            |state, a, b, t| state.apply_ccx(a, b, t),
        ),
        bench_3q_gate(
            "cswap",
            num_qubits,
            depth,
            repeats,
            warmup,
            state_len_div_4(num_qubits),
            |state, ctrl, a, b| state.apply_cswap(ctrl, a, b),
        ),
        bench_1q_gate(
            "matrix1_h",
            num_qubits,
            depth,
            repeats,
            warmup,
            |state, target| state.apply_matrix1(target, &h_matrix()),
        ),
        bench_2q_gate(
            "matrix2_cx",
            num_qubits,
            depth,
            repeats,
            warmup,
            state_len(num_qubits),
            |state, control, target| state.apply_matrix2(control, target, &cx_matrix()),
        ),
    ];

    for target in target_positions(num_qubits) {
        results.push(bench_1q_target(
            format!("h_q{}", target_label(target, num_qubits)),
            num_qubits,
            depth,
            repeats,
            warmup,
            target,
            |state, target| state.apply_h(target),
        ));
        results.push(bench_1q_target(
            format!("rz_q{}", target_label(target, num_qubits)),
            num_qubits,
            depth,
            repeats,
            warmup,
            target,
            |state, target| state.apply_rz(target, 0.125),
        ));
        results.push(bench_1q_target(
            format!("z_q{}", target_label(target, num_qubits)),
            num_qubits,
            depth,
            repeats,
            warmup,
            target,
            |state, target| state.apply_z(target),
        ));
        results.push(bench_1q_target(
            format!("s_q{}", target_label(target, num_qubits)),
            num_qubits,
            depth,
            repeats,
            warmup,
            target,
            |state, target| state.apply_s(target),
        ));
        results.push(bench_1q_target(
            format!("sd_q{}", target_label(target, num_qubits)),
            num_qubits,
            depth,
            repeats,
            warmup,
            target,
            |state, target| state.apply_sd(target),
        ));
        results.push(bench_1q_target(
            format!("t_q{}", target_label(target, num_qubits)),
            num_qubits,
            depth,
            repeats,
            warmup,
            target,
            |state, target| state.apply_t(target),
        ));
        results.push(bench_1q_target(
            format!("td_q{}", target_label(target, num_qubits)),
            num_qubits,
            depth,
            repeats,
            warmup,
            target,
            |state, target| state.apply_td(target),
        ));
    }

    for target in target_positions(num_qubits) {
        results.push(bench_collapse_target(
            format!("collapse_q{}", target_label(target, num_qubits)),
            num_qubits,
            depth,
            repeats,
            warmup,
            target,
        ));
    }

    for (control, target) in cx_pairs(num_qubits) {
        results.push(bench_2q_pair(
            format!("cx_{}", cx_pair_label(control, target, num_qubits)),
            num_qubits,
            depth,
            repeats,
            warmup,
            control,
            target,
            cx_amplitude_updates_per_gate(num_qubits),
            |state, control, target| state.apply_cx(control, target),
        ));
        results.push(bench_2q_pair(
            format!("cz_{}", cx_pair_label(control, target, num_qubits)),
            num_qubits,
            depth,
            repeats,
            warmup,
            control,
            target,
            two_mask_amplitude_updates_per_gate(num_qubits),
            |state, control, target| state.apply_cz(control, target),
        ));
        results.push(bench_2q_pair(
            format!("cy_{}", cx_pair_label(control, target, num_qubits)),
            num_qubits,
            depth,
            repeats,
            warmup,
            control,
            target,
            two_mask_amplitude_updates_per_gate(num_qubits),
            |state, control, target| state.apply_cy(control, target),
        ));
        results.push(bench_2q_pair(
            format!("swap_{}", cx_pair_label(control, target, num_qubits)),
            num_qubits,
            depth,
            repeats,
            warmup,
            control,
            target,
            two_mask_amplitude_updates_per_gate(num_qubits),
            |state, control, target| state.apply_swap(control, target),
        ));
    }

    results
}

fn bench_1q_gate(
    benchmark: &'static str,
    num_qubits: usize,
    depth: usize,
    repeats: usize,
    warmup: usize,
    mut apply: impl FnMut(&mut State, usize) -> qsim_core::QscResult<()>,
) -> BenchResult {
    let samples = run_repeated(repeats, warmup, || {
        let mut state = State::new_zero(num_qubits).expect("create state");
        let start = Instant::now();
        for _ in 0..depth {
            for target in 0..num_qubits {
                apply(&mut state, target).expect("apply gate");
            }
        }
        black_box(&state);
        start.elapsed()
    });
    let (min_elapsed, median_elapsed, max_elapsed) = summarize_samples(&samples);
    let gates = depth * num_qubits;
    BenchResult {
        backend: "rust",
        benchmark: benchmark.to_string(),
        qubits: num_qubits,
        depth,
        repeats,
        gates,
        amplitude_updates: gates as u128 * state_len(num_qubits) as u128,
        min_elapsed,
        median_elapsed,
        max_elapsed,
    }
}

fn bench_1q_target(
    benchmark: String,
    num_qubits: usize,
    depth: usize,
    repeats: usize,
    warmup: usize,
    target: usize,
    mut apply: impl FnMut(&mut State, usize) -> qsim_core::QscResult<()>,
) -> BenchResult {
    let samples = run_repeated(repeats, warmup, || {
        let mut state = State::new_zero(num_qubits).expect("create state");
        let start = Instant::now();
        for _ in 0..depth {
            apply(&mut state, target).expect("apply gate");
        }
        black_box(&state);
        start.elapsed()
    });
    let (min_elapsed, median_elapsed, max_elapsed) = summarize_samples(&samples);
    BenchResult {
        backend: "rust",
        benchmark,
        qubits: num_qubits,
        depth,
        repeats,
        gates: depth,
        amplitude_updates: depth as u128 * state_len(num_qubits) as u128,
        min_elapsed,
        median_elapsed,
        max_elapsed,
    }
}

fn bench_2q_gate(
    benchmark: &'static str,
    num_qubits: usize,
    depth: usize,
    repeats: usize,
    warmup: usize,
    amplitude_updates_per_gate: usize,
    mut apply: impl FnMut(&mut State, usize, usize) -> qsim_core::QscResult<()>,
) -> BenchResult {
    let samples = run_repeated(repeats, warmup, || {
        let mut state = State::new_zero(num_qubits).expect("create state");
        let start = Instant::now();
        for _ in 0..depth {
            for control in 0..(num_qubits - 1) {
                apply(&mut state, control, control + 1).expect("apply gate");
            }
        }
        black_box(&state);
        start.elapsed()
    });
    let (min_elapsed, median_elapsed, max_elapsed) = summarize_samples(&samples);
    let gates = depth * (num_qubits - 1);
    BenchResult {
        backend: "rust",
        benchmark: benchmark.to_string(),
        qubits: num_qubits,
        depth,
        repeats,
        gates,
        amplitude_updates: gates as u128 * amplitude_updates_per_gate as u128,
        min_elapsed,
        median_elapsed,
        max_elapsed,
    }
}

fn bench_3q_gate(
    benchmark: &'static str,
    num_qubits: usize,
    depth: usize,
    repeats: usize,
    warmup: usize,
    amplitude_updates_per_gate: usize,
    mut apply: impl FnMut(&mut State, usize, usize, usize) -> qsim_core::QscResult<()>,
) -> BenchResult {
    let samples = run_repeated(repeats, warmup, || {
        let mut state = State::new_zero(num_qubits).expect("create state");
        let start = Instant::now();
        for _ in 0..depth {
            for ctrl_a in 0..(num_qubits - 2) {
                apply(&mut state, ctrl_a, ctrl_a + 1, ctrl_a + 2).expect("apply gate");
            }
        }
        black_box(&state);
        start.elapsed()
    });
    let (min_elapsed, median_elapsed, max_elapsed) = summarize_samples(&samples);
    let gates = depth * (num_qubits - 2);
    BenchResult {
        backend: "rust",
        benchmark: benchmark.to_string(),
        qubits: num_qubits,
        depth,
        repeats,
        gates,
        amplitude_updates: gates as u128 * amplitude_updates_per_gate as u128,
        min_elapsed,
        median_elapsed,
        max_elapsed,
    }
}

fn bench_2q_pair(
    benchmark: String,
    num_qubits: usize,
    depth: usize,
    repeats: usize,
    warmup: usize,
    control: usize,
    target: usize,
    amplitude_updates_per_gate: usize,
    mut apply: impl FnMut(&mut State, usize, usize) -> qsim_core::QscResult<()>,
) -> BenchResult {
    let samples = run_repeated(repeats, warmup, || {
        let mut state = State::new_zero(num_qubits).expect("create state");
        let start = Instant::now();
        for _ in 0..depth {
            apply(&mut state, control, target).expect("apply gate");
        }
        black_box(&state);
        start.elapsed()
    });
    let (min_elapsed, median_elapsed, max_elapsed) = summarize_samples(&samples);
    BenchResult {
        backend: "rust",
        benchmark,
        qubits: num_qubits,
        depth,
        repeats,
        gates: depth,
        amplitude_updates: depth as u128 * amplitude_updates_per_gate as u128,
        min_elapsed,
        median_elapsed,
        max_elapsed,
    }
}

fn bench_collapse_target(
    benchmark: String,
    num_qubits: usize,
    depth: usize,
    repeats: usize,
    warmup: usize,
    target: usize,
) -> BenchResult {
    let samples = run_repeated(repeats, warmup, || {
        let start = Instant::now();
        for _ in 0..depth {
            let mut state = State::new_zero(num_qubits).expect("create state");
            state.apply_h(target).expect("apply h");
            state.collapse_qubit(target, 0.75).expect("collapse qubit");
            black_box(&state);
        }
        start.elapsed()
    });
    let (min_elapsed, median_elapsed, max_elapsed) = summarize_samples(&samples);
    BenchResult {
        backend: "rust",
        benchmark,
        qubits: num_qubits,
        depth,
        repeats,
        gates: depth,
        amplitude_updates: depth as u128 * state_len(num_qubits) as u128,
        min_elapsed,
        median_elapsed,
        max_elapsed,
    }
}

fn run_macro_benchmark(
    num_qubits: usize,
    depth: usize,
    repeats: usize,
    warmup: usize,
) -> BenchResult {
    let samples = run_repeated(repeats, warmup, || {
        let mut state = State::new_zero(num_qubits).expect("create state");
        let start = Instant::now();
        for _ in 0..depth {
            for target in 0..num_qubits {
                state.apply_h(target).expect("apply h");
                state.apply_rz(target, 0.125).expect("apply rz");
            }
            for control in 0..(num_qubits - 1) {
                state.apply_cx(control, control + 1).expect("apply cx");
            }
        }
        black_box(&state);
        start.elapsed()
    });
    let (min_elapsed, median_elapsed, max_elapsed) = summarize_samples(&samples);
    let gates = depth * ((2 * num_qubits) + (num_qubits - 1));
    let one_qubit_updates = (depth * 2 * num_qubits) as u128 * state_len(num_qubits) as u128;
    let cx_updates =
        (depth * (num_qubits - 1)) as u128 * cx_amplitude_updates_per_gate(num_qubits) as u128;
    BenchResult {
        backend: "rust",
        benchmark: "macro_h_rz_cx".to_string(),
        qubits: num_qubits,
        depth,
        repeats,
        gates,
        amplitude_updates: one_qubit_updates + cx_updates,
        min_elapsed,
        median_elapsed,
        max_elapsed,
    }
}

fn h_matrix() -> [Complex; 4] {
    let inv = std::f64::consts::FRAC_1_SQRT_2;
    [
        Complex::new(inv, 0.0),
        Complex::new(inv, 0.0),
        Complex::new(inv, 0.0),
        Complex::new(-inv, 0.0),
    ]
}

fn cx_matrix() -> [Complex; 16] {
    [
        Complex::new(1.0, 0.0),
        Complex::new(0.0, 0.0),
        Complex::new(0.0, 0.0),
        Complex::new(0.0, 0.0),
        Complex::new(0.0, 0.0),
        Complex::new(0.0, 0.0),
        Complex::new(0.0, 0.0),
        Complex::new(1.0, 0.0),
        Complex::new(0.0, 0.0),
        Complex::new(0.0, 0.0),
        Complex::new(1.0, 0.0),
        Complex::new(0.0, 0.0),
        Complex::new(0.0, 0.0),
        Complex::new(1.0, 0.0),
        Complex::new(0.0, 0.0),
        Complex::new(0.0, 0.0),
    ]
}

fn run_repeated(repeats: usize, warmup: usize, mut run: impl FnMut() -> Duration) -> Vec<Duration> {
    for _ in 0..warmup {
        black_box(run());
    }
    (0..repeats).map(|_| run()).collect()
}

fn summarize_samples(samples: &[Duration]) -> (Duration, Duration, Duration) {
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let min = *sorted
        .first()
        .expect("benchmark must have at least one sample");
    let median = sorted[sorted.len() / 2];
    let max = *sorted
        .last()
        .expect("benchmark must have at least one sample");
    (min, median, max)
}

fn target_positions(num_qubits: usize) -> Vec<usize> {
    let mut targets = vec![0, num_qubits / 2, num_qubits - 1];
    targets.sort_unstable();
    targets.dedup();
    targets
}

fn cx_pairs(num_qubits: usize) -> Vec<(usize, usize)> {
    if num_qubits < 2 {
        return Vec::new();
    }

    let mut pairs = vec![
        (0, 1),
        ((num_qubits - 2) / 2, (num_qubits - 2) / 2 + 1),
        (num_qubits - 2, num_qubits - 1),
    ];
    pairs.sort_unstable();
    pairs.dedup();
    pairs
}

fn target_label(target: usize, num_qubits: usize) -> String {
    if target == 0 {
        "0".to_string()
    } else if target == num_qubits - 1 {
        "last".to_string()
    } else if target == num_qubits / 2 {
        "mid".to_string()
    } else {
        target.to_string()
    }
}

fn cx_pair_label(control: usize, target: usize, num_qubits: usize) -> String {
    if control == 0 && target == 1 {
        "0_1".to_string()
    } else if control == num_qubits - 2 && target == num_qubits - 1 {
        "last-1_last".to_string()
    } else if control == (num_qubits - 2) / 2 && target == ((num_qubits - 2) / 2) + 1 {
        "mid_mid+1".to_string()
    } else {
        format!("{}_{}", control, target)
    }
}

fn state_len(num_qubits: usize) -> usize {
    1usize << num_qubits
}

fn cx_amplitude_updates_per_gate(num_qubits: usize) -> usize {
    state_len(num_qubits) / 2
}

fn two_mask_amplitude_updates_per_gate(num_qubits: usize) -> usize {
    state_len(num_qubits) / 4
}

fn state_len_div_4(num_qubits: usize) -> usize {
    state_len(num_qubits) / 4
}

fn print_results(results: &[BenchResult]) {
    println!(
        "{:<8} {:<16} {:>6} {:>7} {:>7} {:>8} {:>15} {:>10} {:>10} {:>10} {:>12} {:>14}",
        "backend",
        "benchmark",
        "qubits",
        "depth",
        "repeats",
        "gates",
        "amp_updates",
        "min_ms",
        "median_ms",
        "max_ms",
        "ns/amp",
        "amp/sec"
    );
    for result in results {
        println!(
            "{:<8} {:<16} {:>6} {:>7} {:>7} {:>8} {:>15} {:>10.3} {:>10.3} {:>10.3} {:>12.3} {:>14.2}",
            result.backend,
            result.benchmark,
            result.qubits,
            result.depth,
            result.repeats,
            result.gates,
            result.amplitude_updates,
            result.min_ms(),
            result.median_ms(),
            result.max_ms(),
            result.ns_per_amplitude(),
            result.amplitude_updates_per_sec()
        );
    }
}

fn write_csv(path: &PathBuf, results: &[BenchResult]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            create_dir_all(parent)?;
        }
    }
    let mut writer = BufWriter::new(File::create(path)?);
    writeln!(
        writer,
        "backend,benchmark,qubits,depth,repeats,gates,amplitude_updates,min_ms,median_ms,max_ms,throughput_gates_per_sec,ns_per_amplitude,amplitude_updates_per_sec"
    )?;
    for result in results {
        writeln!(
            writer,
            "{},{},{},{},{},{},{},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6}",
            result.backend,
            result.benchmark,
            result.qubits,
            result.depth,
            result.repeats,
            result.gates,
            result.amplitude_updates,
            result.min_ms(),
            result.median_ms(),
            result.max_ms(),
            result.throughput(),
            result.ns_per_amplitude(),
            result.amplitude_updates_per_sec()
        )?;
    }
    Ok(())
}

fn print_help() {
    println!(
        "Usage: cargo run --release --example bench -- [--heavy] [--sizes 12,16,20] [--depth 20] [--micro-depth 20] [--repeats 5] [--warmup 1] [--only z,s,t] [--csv path]"
    );
}
