# Implement: FFI + WASM compile exposure

## Steps
1. Baseline: `cargo test` (expect 92 tests) + `verify_gates` (expect 62 checks).
2. `src/ffi.rs`: `QscGate` + `QSC_GATE_*` enum + `qsc_compile` + codec + unit
   tests (round-trip all 19 kinds; compile reduces QAOA-style 4q; error paths:
   null ptr, unknown kind, qubit OOR, query mode).
3. `cargo test` — ffi tests green.
4. `src/wasm.rs`: `QsimGate` + `compile` + codec.
5. `cargo build --target wasm32-unknown-unknown --release` + `wasm-bindgen
   0.2.126 --target web --out-dir pkg --out-name qsim_core`.
6. `node examples/wasm_compile_smoke.mjs` (AC2): round-trip, count ≤ original,
   apply compiled vs original via `QsimState` → state equality (phase-exact).
7. C smoke (AC1): vcvars64.bat + cl, link `qsim_core.dll.lib`, run exe:
   QAOA-style 4q, count ≤ original, apply original vs compiled via `qsc_apply_*`
   → state equality.
8. Acceptance data: run existing `compile_bench` (1q-dense / qaoa / clifford,
   24q) → CSV in `benchmark-results/` (gitignored, local only).
9. Full suite re-run: `cargo test` + `verify_gates` (AC3).
10. `rustfmt --edition 2024` on ffi.rs/wasm.rs only (never `cargo fmt`).
11. Commit `feat: expose Circuit::compile via C ABI (qsc_compile) + WASM`.

## Validation gates
- AC1: C smoke exit 0, prints gate counts + state-match OK.
- AC2: node smoke exit 0.
- AC3: 92 tests + 62 gate checks.
- AC4: no Cargo.toml change; C example builds with cl.
