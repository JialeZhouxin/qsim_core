# qsim_core

`qsim_core` is a lightweight embeddable statevector simulator core. The v1
surface is intentionally small: Rust owns the state, C ABI exposes stable
handles, and Python provides a thin `ctypes` wrapper.

## v1 scope

- Ideal, noiseless statevector simulation.
- `f64` real and imaginary arrays using a structure-of-arrays layout.
- `q0` is the least significant bit in statevector indexing.
- Core-owned state handles with caller-owned export buffers.
- No RNG in the core. Measurement collapse receives a caller-provided `u`.
- No algorithms, symbolic parameters, noise models, GPU, or thread pool.

## Build

```powershell
cargo build
cargo test
```

The C ABI library is emitted under `target/debug` or `target/release`.
Set `QSIM_CORE_LIB` to that library path when using the Python wrapper from
source.

## Benchmarks

Rust benchmark runner:

```powershell
cargo run --release --example bench -- --repeats 5 --csv benchmark-results/rust.csv
```

NumPy baseline, using the project virtual environment:

```powershell
uv pip install numpy
.\.venv\Scripts\python benchmarks\python_baseline.py --repeats 5 --csv benchmark-results\numpy.csv
```

Defaults run `12/16/20` qubits. Add `--heavy` to include `24` qubits.
Both runners report `min_ms`, `median_ms`, `max_ms`, and statevector
amplitude update metrics. Use `median_ms` as the primary optimization signal.

Docker benchmark harness:

```powershell
.\scripts\run-bench-docker.ps1
```

The Docker harness builds `Dockerfile.bench`, runs with `--cpus=4 --memory=8g`,
writes Rust and NumPy CSV files under `benchmark-results/`, and records toolchain,
NumPy, CPU, and cgroup limit details in `benchmark-results/environment.txt`.
