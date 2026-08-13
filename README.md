# qsim_core

A lightweight embeddable statevector quantum simulator core written in Rust.
Compiles to three targets: native library (C ABI + Python), and WebAssembly
for in-browser simulation.

## Features

- **Ideal noiseless statevector simulation** — `f64` real/imaginary arrays,
  structure-of-arrays layout, `q0` = LSB in statevector indexing.
- **18 quantum gates** — X, Y, Z, H, S, S†, T, T†, Rx, Ry, Rz, CX, CY, CZ,
  SWAP, CCX, CSWAP, plus arbitrary 1q/2q matrix application.
- **Measurement** — caller-provided `u ∈ [0,1)` for deterministic collapse,
  no RNG in the core.
- **Clifford/stabilizer fast path** — `CliffordSimulator` (AG04 tableau, ≤64 qubits,
  10 Clifford gates, no amplitude storage); `measure`/`probabilities`/`sample`
  with caller-supplied `u`; ~1000× faster than statevector for pure-Clifford
  segments.
- **Gate-fusion compiler** — `Circuit::compile()` merges same-qubit 1q gates,
  diagonal phase chains, and same-pair 2q cancellations (R1/R2/R3), cutting
  full-state traversals ~4.7x on 1q-dense 24-qubit circuits (82% gate reduction).
- **Rayon parallelisation** — automatic multi-threading for ≥18 qubit circuits
  on native; serial fallback for small circuits and WASM.
- **Three deployment targets from one codebase:**
  - **C ABI** (`qsc_*` functions) for C/C++/Zig/Go embedding
  - **Python** via thin `ctypes` wrapper
  - **WASM** via `wasm-bindgen` for browser simulation

## Quick Start

### Native (Rust / C ABI / Python)

```bash
cargo build --release
cargo test                          # 119 unit + 15 oracle tests
cargo run --release --example verify_gates   # 62 gate checks
```

The C ABI library is emitted under `target/release/`. Set `QSIM_CORE_LIB` to
that path when using the Python wrapper from source:

```bash
uv pip install numpy  # only for benchmark baseline
.\.venv\Scripts\python benchmarks\python_baseline.py --repeats 5
```

### WASM (Browser)

```bash
# Prerequisites: rustup target add wasm32-unknown-unknown
cargo build --target wasm32-unknown-unknown --release
wasm-bindgen target/wasm32-unknown-unknown/release/qsim_core.wasm \
  --target web --out-dir pkg --out-name qsim_core
```

This produces `pkg/` containing `qsim_core.js`, `qsim_core_bg.wasm`, and
`qsim_core.d.ts` (TypeScript types).

**Browser usage:**

```html
<script type="module">
import init, { QsimState } from './pkg/qsim_core.js';
await init();

const s = new QsimState(2);   // |00⟩
s.apply_h(0);                 // Hadamard on qubit 0
s.apply_cx(0, 1);             // CNOT(0 → 1), now Bell state
s.probabilities();            // Float64Array [0.5, 0, 0, 0.5]
s.state_reals();              // Float64Array [1/√2, 0, 0, 1/√2]
s.state_imags();              // Float64Array [0, 0, 0, 0]
s.collapse_qubit(0, 0.3);     // { outcome: 0, probability: 0.5 }
</script>
```

**Interactive demo:**

```bash
python -m http.server 8080
# Open http://localhost:8080/demo/index.html
```

The demo provides a GUI for building circuits, visualising probability
distributions and state vectors, and performing measurements — all running
entirely in the browser via WASM.

### WASM API

| Method | Returns | Description |
|--------|---------|-------------|
| `new QsimState(n)` | `QsimState` | Construct n-qubit \|0…0⟩ state |
| `apply_h/x/y/z/s/sd/t/td(target)` | `void` | Single-qubit gates |
| `apply_rx/ry/rz(target, θ)` | `void` | Rotation gates |
| `apply_cx/cy/cz(control, target)` | `void` | Two-qubit gates |
| `apply_swap(a, b)` | `void` | SWAP gate |
| `apply_ccx(ca, cb, target)` | `void` | Toffoli gate |
| `apply_cswap(control, a, b)` | `void` | Fredkin gate |
| `probabilities()` | `Float64Array` | Probability distribution (length 2ⁿ) |
| `state_reals()` | `Float64Array` | State vector real parts (SoA) |
| `state_imags()` | `Float64Array` | State vector imaginary parts (SoA) |
| `collapse_qubit(q, u)` | `WasmCollapseResult` | Measure & collapse, `u ∈ [0,1)` |
| `num_qubits()` / `len()` | `number` | State metadata |

Errors throw JS `Error` with `QscError` message (e.g. `"qubit index is out of range"`).

## Architecture

```
src/
├── state.rs    Core simulator: statevector storage + gate application
├── compiler.rs Gate-fusion compiler (Circuit::compile)
├── gate.rs     Gate enum + Complex type
├── error.rs    QscError / QscResult
├── ffi.rs      C ABI bridge (qsc_* functions) — native only
├── wasm.rs     wasm-bindgen bridge (QsimState) — WASM only
└── lib.rs      Module wiring + conditional compilation
```

**Conditional compilation:** `rayon` is a native-only dependency;
`wasm-bindgen` is a WASM-only dependency. The `ffi` module is excluded on
WASM; the `wasm` module is excluded on native. Both targets build from the
same source with zero `#[cfg]` annotations in core code (`state.rs`,
`gate.rs`, `error.rs`).

```
include/qsim_core.h        C ABI header (25 qsc_* functions)
python/qsim_core/core.py   ctypes wrapper
examples/verify_gates.rs   Gate correctness verification (60 checks)
examples/bench.rs          Performance benchmark runner
tests/wasm_smoke.mjs       Node.js WASM smoke test (Bell state)
demo/index.html            Interactive browser demo
```

## Benchmarks

```bash
cargo run --release --example bench -- --repeats 5 --csv benchmark-results/rust.csv
.\scripts\run-bench-docker.ps1   # Docker harness with CPU/memory limits
```

Defaults run 12/16/20 qubits. Add `--heavy` to include 24 qubits. Reports
`min_ms`, `median_ms`, `max_ms`. Use `median_ms` as primary signal.

## v1 Scope

- Ideal noiseless statevector simulation only
- No noise models, no GPU, no thread-pool configuration
- No algorithms (QFT, Grover, etc.) unless explicitly requested
- No RNG in the core — caller provides measurement randomness

## License

MIT
