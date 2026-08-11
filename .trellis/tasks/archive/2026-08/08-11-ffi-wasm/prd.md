# PRD: Expose compile via FFI + WASM

## Problem

Compiler is Rust-internal. README vision (quantum cloud frontend engine)
needs `Circuit::compile` callable from C and from JS/WASM. ffi.rs/wasm.rs
currently expose state simulation only.

## Requirements

**R1. C ABI (`src/ffi.rs`)**
- `qsc_compile(gate array) -> compiled gate array` following the existing
  ffi.rs patterns (check current ownership/free conventions — caller-owned
  buffer or lib-owned + `qsc_free`, match what exists).
- Gate encoding identical to existing ffi gate structs (reuse, no new type).

**R2. WASM (`src/wasm.rs`)**
- Export `compile` via existing wasm-bindgen setup (0.2.126). JS signature:
  gates in → compiled gates out (match existing wasm gate representation).
- Keep it thin: both boundaries call `Circuit::compile` and map Gate structs;
  zero logic duplication.

**R3. Constraints**
- Phase-exact semantics preserved (boundaries never transform semantics).
- Error handling follows `.trellis/spec/backend/error-handling.md`.
- No new deps. Rust API unchanged.

## Acceptance Criteria

- AC1: C smoke test — compile a small circuit (e.g. QAOA-style 4q), assert
  compiled gate count ≤ original and apply via existing C state API matches
  Rust apply (or documented equivalent check).
- AC2: node smoke test — wasm-bindgen build + JS compile round-trip
  (environment already proven: rustup wasm32-unknown-unknown +
  wasm-bindgen-cli 0.2.126 + node).
- AC3: full existing suite green (92 tests + 62 gate checks).
- AC4: no new deps; C example builds with existing toolchain (cc/MSVC).

## Out of Scope

- Compile options (tunables), streaming compile, web workers, JS wrapper
  package, other languages (Python/Java).
