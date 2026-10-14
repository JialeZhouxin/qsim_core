# WASM bridge (wasm-bindgen 0.2.126) pitfalls

Reusable lessons for any `src/wasm.rs` work (compile exposure, 08-11-ffi-wasm).

## 1. Exported struct `pub` fields must be `Copy`

`#[wasm_bindgen]` derives field accessors for public fields; non-`Copy` fields
(`String`, `Vec`) fail to compile:

```
error[E0277]: the trait bound `Vec<u32>: std::marker::Copy` is not satisfied
```

Fix: private fields + `#[wasm_bindgen(getter)]` accessors. Constructor args are
unrestricted.

## 2. Getters returning an empty `Vec` crash at runtime

`__wbindgen_malloc(0)` returns null → `Error: null pointer passed to rust` on
any getter that returns an empty `Vec`. Fix: return `Option<Vec<T>>`
(`None` when empty → JS gets `null`, use `?? []` on the JS side).
Upgrade path: bump wasm-bindgen once upstream fixes empty-Vec returns.

## 3. `Vec<ExportedStruct>` params are consumed (ownership transfer)

Passing `Vec<QsimGate>` into a Rust fn moves ownership; Rust frees the input
objects at the end of the call. The JS array must NOT be touched afterward —
accessing its getters throws "null pointer passed to rust" (dangling pointer).
JS callers must apply/read input gates BEFORE passing them to `compile`.

## 4. `&[f64]` params accept JS TypedArrays directly

No manual conversion needed for `apply_matrix1(target, re, im)`-style APIs.
