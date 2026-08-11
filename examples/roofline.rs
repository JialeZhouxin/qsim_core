//! Roofline check: where does qsim_core stand against the memory-bandwidth
//! wall? A statevector gate application is a memory-bound problem — every
//! amplitude is read (and usually written) once. Measure the machine's
//! memcpy peak, then measure real gate throughput on a 24-qubit state and
//! report the achieved fraction of the roofline.
//!
//! Run: cargo run --release --example roofline

use qsim_core::State;
use std::time::Instant;

fn memcpy_peak_gb_s(dst: &mut [u8], src: &[u8], iters: usize) -> f64 {
    let t = Instant::now();
    for _ in 0..iters {
        unsafe {
            std::ptr::copy_nonoverlapping(src.as_ptr(), dst.as_mut_ptr(), dst.len());
        }
        // keep the copy observable: without this the compiler eliminates it
        // as dead store (the classic memcpy-benchmark trap)
        std::hint::black_box(&dst);
    }
    let secs = t.elapsed().as_secs_f64();
    // copy = read N bytes + write N bytes
    dst.len() as f64 * 2.0 * iters as f64 / secs / 1e9
}

/// Run `apply` `gates` times; return (GB/s achieved on the stated traffic,
/// µs per gate).
fn measure_gate(s: &mut State, gates: usize, traffic_per_gate: f64) -> (f64, f64) {
    let t = Instant::now();
    for _ in 0..gates {
        s.apply_x(0).unwrap();
    }
    let secs = t.elapsed().as_secs_f64();
    let gb_s = traffic_per_gate * gates as f64 / secs / 1e9;
    (gb_s, secs * 1e6 / gates as f64)
}

fn main() {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(0);
    println!("threads: {threads}");

    // memcpy peak: 256 MiB buffers, best of 3 rounds
    let size = 256 << 20;
    let (src, mut dst) = (vec![0u8; size], vec![0u8; size]);
    let mut peak = 0.0f64;
    for _ in 0..3 {
        peak = peak.max(memcpy_peak_gb_s(&mut dst, &src, 5));
    }
    println!("memcpy peak: {peak:.1} GB/s");

    let n = 24;
    let total_bytes = (1u64 << n) as f64 * 16.0; // re + im per amplitude
    println!(
        "state ({n}q): {:.0} MiB (re+im), huge pages: {}",
        total_bytes / (1 << 20) as f64,
        State::new_zero(n).unwrap().is_huge()
    );

    let mut s = State::new_zero(n).unwrap();
    let gates = 50usize;

    // X: every amplitude read and written -> 2 passes
    let (gb_s, us) = measure_gate(&mut s, gates, total_bytes * 2.0);
    let roofline_us = total_bytes * 2.0 / (peak * 1e9) * 1e6;
    println!(
        "apply_X  {n}q: {gb_s:6.1} GB/s  {us:8.1} us/gate  ({:.0}% of roofline; bound {roofline_us:.1} us)",
        gb_s / peak * 100.0
    );

    // Z: all amplitudes read, half written -> 1.5 passes
    let t = Instant::now();
    for _ in 0..gates {
        s.apply_z(0).unwrap();
    }
    let secs = t.elapsed().as_secs_f64();
    let gb_s = total_bytes * 1.5 * gates as f64 / secs / 1e9;
    let us = secs * 1e6 / gates as f64;
    let roofline_us = total_bytes * 1.5 / (peak * 1e9) * 1e6;
    println!(
        "apply_Z  {n}q: {gb_s:6.1} GB/s  {us:8.1} us/gate  ({:.0}% of roofline; bound {roofline_us:.1} us)",
        gb_s / peak * 100.0
    );

    // 26q: does the gap close on bigger states?
    let n26 = 26;
    let total26 = (1u64 << n26) as f64 * 16.0;
    let mut s26 = State::new_zero(n26).unwrap();
    println!(
        "state 26q: {:.0} MiB, huge pages: {}",
        (1u64 << n26) as f64 * 16.0 / (1 << 20) as f64,
        s26.is_huge()
    );
    let t = Instant::now();
    for _ in 0..10 {
        s26.apply_x(0).unwrap();
    }
    let secs = t.elapsed().as_secs_f64();
    let gb_s = total26 * 2.0 * 10.0 / secs / 1e9;
    let roofline_us = total26 * 2.0 / (peak * 1e9) * 1e6;
    println!(
        "apply_X 26q: {gb_s:6.1} GB/s  {:8.1} us/gate  ({:.0}% of roofline; bound {roofline_us:.1} us)",
        secs * 1e6 / 10.0,
        gb_s / peak * 100.0
    );

    // stride pattern: X on the top qubit touches pairs 2^23 apart
    let t = Instant::now();
    for _ in 0..10 {
        s.apply_x(23).unwrap();
    }
    let secs = t.elapsed().as_secs_f64();
    let gb_s = total_bytes * 2.0 * 10.0 / secs / 1e9;
    println!(
        "apply_X 24q target=23 (2^23 stride): {gb_s:6.1} GB/s  ({:.0}% of roofline)",
        gb_s / peak * 100.0
    );
}
