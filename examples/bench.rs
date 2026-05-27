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
        results.extend(run_micro_benchmarks(num_qubits, config.micro_depth));
        results.push(run_macro_benchmark(num_qubits, config.depth));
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
    csv: Option<PathBuf>,
}

impl Config {
    fn from_env() -> Self {
        let mut sizes = vec![12, 16, 20];
        let mut depth = 20;
        let mut micro_depth = 20;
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
            csv,
        }
    }
}

#[derive(Debug)]
struct BenchResult {
    backend: &'static str,
    benchmark: &'static str,
    qubits: usize,
    depth: usize,
    gates: usize,
    elapsed: Duration,
}

impl BenchResult {
    fn elapsed_ms(&self) -> f64 {
        self.elapsed.as_secs_f64() * 1_000.0
    }

    fn throughput(&self) -> f64 {
        self.gates as f64 / self.elapsed.as_secs_f64()
    }
}

fn run_micro_benchmarks(num_qubits: usize, depth: usize) -> Vec<BenchResult> {
    vec![
        bench_1q_gate("x", num_qubits, depth, |state, target| {
            state.apply_x(target)
        }),
        bench_1q_gate("h", num_qubits, depth, |state, target| {
            state.apply_h(target)
        }),
        bench_1q_gate("rz", num_qubits, depth, |state, target| {
            state.apply_rz(target, 0.125)
        }),
        bench_2q_gate("cx", num_qubits, depth, |state, control, target| {
            state.apply_cx(control, target)
        }),
        bench_1q_gate("matrix1_h", num_qubits, depth, |state, target| {
            state.apply_matrix1(target, &h_matrix())
        }),
        bench_2q_gate("matrix2_cx", num_qubits, depth, |state, control, target| {
            state.apply_matrix2(control, target, &cx_matrix())
        }),
    ]
}

fn bench_1q_gate(
    benchmark: &'static str,
    num_qubits: usize,
    depth: usize,
    mut apply: impl FnMut(&mut State, usize) -> qsim_core::QscResult<()>,
) -> BenchResult {
    let mut state = State::new_zero(num_qubits).expect("create state");
    let start = Instant::now();
    for _ in 0..depth {
        for target in 0..num_qubits {
            apply(&mut state, target).expect("apply gate");
        }
    }
    black_box(&state);
    BenchResult {
        backend: "rust",
        benchmark,
        qubits: num_qubits,
        depth,
        gates: depth * num_qubits,
        elapsed: start.elapsed(),
    }
}

fn bench_2q_gate(
    benchmark: &'static str,
    num_qubits: usize,
    depth: usize,
    mut apply: impl FnMut(&mut State, usize, usize) -> qsim_core::QscResult<()>,
) -> BenchResult {
    let mut state = State::new_zero(num_qubits).expect("create state");
    let start = Instant::now();
    for _ in 0..depth {
        for control in 0..(num_qubits - 1) {
            apply(&mut state, control, control + 1).expect("apply gate");
        }
    }
    black_box(&state);
    BenchResult {
        backend: "rust",
        benchmark,
        qubits: num_qubits,
        depth,
        gates: depth * (num_qubits - 1),
        elapsed: start.elapsed(),
    }
}

fn run_macro_benchmark(num_qubits: usize, depth: usize) -> BenchResult {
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
    BenchResult {
        backend: "rust",
        benchmark: "macro_h_rz_cx",
        qubits: num_qubits,
        depth,
        gates: depth * ((2 * num_qubits) + (num_qubits - 1)),
        elapsed: start.elapsed(),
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

fn print_results(results: &[BenchResult]) {
    println!(
        "{:<8} {:<14} {:>6} {:>7} {:>8} {:>12} {:>14}",
        "backend", "benchmark", "qubits", "depth", "gates", "elapsed_ms", "gates/sec"
    );
    for result in results {
        println!(
            "{:<8} {:<14} {:>6} {:>7} {:>8} {:>12.3} {:>14.2}",
            result.backend,
            result.benchmark,
            result.qubits,
            result.depth,
            result.gates,
            result.elapsed_ms(),
            result.throughput()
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
        "backend,benchmark,qubits,depth,gates,elapsed_ms,throughput_gates_per_sec"
    )?;
    for result in results {
        writeln!(
            writer,
            "{},{},{},{},{},{:.6},{:.6}",
            result.backend,
            result.benchmark,
            result.qubits,
            result.depth,
            result.gates,
            result.elapsed_ms(),
            result.throughput()
        )?;
    }
    Ok(())
}

fn print_help() {
    println!(
        "Usage: cargo run --release --example bench -- [--heavy] [--sizes 12,16,20] [--depth 20] [--micro-depth 20] [--csv path]"
    );
}
