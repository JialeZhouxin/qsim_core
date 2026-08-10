# Repository Guidelines

## Project Structure & Module Organization

`qsim_core` is a lightweight statevector simulator. The Rust core lives in `src/`: `state.rs` owns simulator state and gate application, `compiler.rs` holds the gate-fusion compiler (`Circuit::compile`), `ffi.rs` exposes the C ABI, `gate.rs` and `error.rs` hold shared types, and `lib.rs` wires the crate. Public C declarations are in `include/qsim_core.h`. Python bindings are a thin `ctypes` wrapper under `python/qsim_core/`. Rust examples live in `examples/`, benchmark tooling in `benchmarks/` and `scripts/`, and notes or plans in `docs/`.

## Build, Test, and Development Commands

- `cargo build` builds the Rust library and C ABI artifacts.
- `cargo build --release` builds optimized artifacts under `target/release`.
- `cargo test` runs Rust unit tests.
- `cargo run --example verify_gates` runs the gate verification example.
- `cargo run --release --example bench -- --repeats 5 --csv benchmark-results/rust.csv` runs the Rust benchmark suite.
- `uv pip install numpy` installs the NumPy dependency for the Python baseline.
- `.\.venv\Scripts\python benchmarks\python_baseline.py --repeats 5 --csv benchmark-results\numpy.csv` runs the Python baseline.
- `.\scripts\run-bench-docker.ps1` builds and runs the Docker benchmark harness.

Set `QSIM_CORE_LIB` to the built dynamic library when using the Python wrapper from source.

## Coding Style & Naming Conventions

Use Rust 2024 idioms and keep formatting compatible with `cargo fmt`. Prefer small, direct functions over speculative abstractions. Public C ABI functions use the `qsc_*` prefix and must stay aligned with `include/qsim_core.h` and `python/qsim_core/core.py`. Python code uses 4-space indentation, type hints where useful, and thin wrapper logic.

## Testing Guidelines

Add focused Rust unit tests near the behavior they cover, following the existing `#[cfg(test)]` modules. Verify amplitudes or probabilities with tolerances where floating-point math is involved. When changing public ABI behavior, update Rust, C header declarations, and Python wrapper dispatch together. Run `cargo test` before submitting; run benchmarks only for performance-sensitive changes.

## Commit & Pull Request Guidelines

Recent commits use short prefixes such as `feat:`, `bench:`, and `docs:`. Keep subjects imperative and scoped, for example `feat: add controlled phase gate`. Pull requests should describe the behavior change, list verification commands, call out benchmark impact when relevant, and link any related plan or issue.

## Agent-Specific Instructions

Make surgical changes. Do not reformat or refactor unrelated code. Keep the v1 scope narrow: ideal noiseless statevector simulation, caller-owned export buffers, no RNG in the core, and no algorithms, noise models, GPU, or thread-pool features unless explicitly requested.

Work on the main branch (`master`) by default; only create a feature/branch when the user explicitly asks for it.
