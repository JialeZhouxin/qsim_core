# Design: Expose compile via FFI + WASM

## Decisions

### D1. C gate encoding — new `QscGate` struct
PRD R1 says "reuse existing ffi gate structs"; **none exist** — ffi.rs currently
exposes only state operations (`QscState` handles), no gate type. So define one
minimal `#[repr(C)]` struct, following the existing conventions (fixed layout,
no lib-owned allocation, caller-owned buffers):

```c
typedef struct QscGate {
    uint8_t kind;      // QSC_GATE_* enum
    uint8_t qubits[3]; // 1..3 qubit indices per kind
    double params[2];  // Rx/Ry/Rz theta; unused elsewhere
    double matrix_re[16]; // Matrix1: first 4 entries; Matrix2: all 16
    double matrix_im[16]; // same
} QscGate;
```

Self-contained (no pointers → no lifetime/aliasing issues at the ABI). Kind
enum mirrors `Gate` variants 1..=19. Matrix split re/im matches the existing
`qsc_apply_matrix1/2` ABI convention (SoA).

### D2. `qsc_compile` — caller-owned buffer both ways
Matches `qsc_copy_state_into` (caller-owned out buffer) rather than lib-owned +
new free fn. The compiler is **non-increasing** (every input gate emits ≤1
output: fused carries emit one gate, slots store one, 3q pass through 1:1), so
a caller buffer of capacity `len` is always sufficient.

```c
QSIM_API int qsc_compile(
    size_t num_qubits,
    const QscGate *gates,
    size_t len,
    QscGate *out_gates,  // capacity >= len; NULL = query mode
    size_t *out_len);    // out: actual compiled count
```

`out_gates == NULL` → query mode (returns needed count in `out_len`) so dynamic
allocators can size exactly. Errors reuse existing `QSC_STATUS_*` +
`qsc_last_error`; unknown kind or qubit-out-of-range → `INVALID_ARGUMENT` via
`Circuit::from_gates` validation.

### D3. WASM — `QsimGate` struct + free `compile` fn
No existing wasm gate representation (wasm.rs exposes `QsimState` only), so
define a JS-friendly one:

```rust
#[wasm_bindgen]
pub struct QsimGate {
    pub kind: String,        // "x","rz","cx",... — human-readable for JS
    pub targets: Vec<u32>,
    pub params: Vec<f64>,    // theta for rotations
    pub matrix_re: Vec<f64>, // Matrix1: 4, Matrix2: 16; else empty
    pub matrix_im: Vec<f64>,
}
```

`#[wasm_bindgen(constructor)]` takes all five fields; `Vec<QsimGate>` in/out of
a free fn `compile(num_qubits, gates) -> Vec<QsimGate>` is natively supported
by wasm-bindgen (Vec of exported structs), no manual pointer juggling.

### D4. Thinness / no logic duplication
Both boundaries contain only a Gate ↔ ABI codec (each ABI inherently needs its
own mapping) and call `Circuit::compile` / `Circuit::from_gates`. Validation is
delegated to `Circuit::from_gates`. Compiler untouched. Phase-exactness is
preserved by construction: encoding is a variant-for-variant identity map,
matrices copied element-wise, no rewriting at either boundary.

### D5. Constraints
- No new deps (Cargo.toml untouched). Rust public API unchanged (only additive).
- Only `src/ffi.rs`, `src/wasm.rs` modified; new files only under `examples/`.
- `pkg/` regenerated locally for the node smoke test (gitignored — not committed).

## Files
- `src/ffi.rs` — +`QscGate`, +`qsc_compile`, +codec, +unit tests
- `src/wasm.rs` — +`QsimGate`, +`compile`, +codec (covered by node smoke)
- `examples/ffi_compile_smoke.c` — AC1 C smoke (QAOA-style 4q)
- `examples/wasm_compile_smoke.mjs` — AC2 node smoke

## Risks
- `Vec<QsimGate>` wasm-bindgen round-trip — supported since 0.2.x; the node
  smoke test is the proof.
- MSVC link for the C smoke — use vcvars64.bat env + `target/release/qsim_core.dll.lib`.
