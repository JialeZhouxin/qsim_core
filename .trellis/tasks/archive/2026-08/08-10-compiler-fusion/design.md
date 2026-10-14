# Design: Gate Fusion Compiler

## Module layout

`src/compiler.rs` (new). Reuses `Gate`, `Complex` from `gate.rs`, `QscResult`/`QscError` from `error.rs`. Exports via `lib.rs`: `pub use compiler::{Circuit, CompileResult};`

```
Circuit { num_qubits: usize, gates: Vec<Gate> }
CompileResult { circuit: Circuit, original_gates: usize, optimized_gates: usize }
```

## Fusion core: one rule, two mechanisms

**R1/R2 collapse into one mechanism**: every 1q gate is a 2×2 matrix. Pending multiplication + recognition covers both "general 1q fusion" and "phase-chain merging" (a diagonal product is recognized as `Rz(φ)`).

**R3 is a separate, strict-adjacency mechanism** (see window below).

## Compile algorithm — single linear pass, O(n)

State: per-qubit pending `Option<[Complex; 4]>` (the accumulated 2×2 unitary), plus per-unordered-pair `pending2: Option<Gate>` for R3.

For each gate in input order:

- **1q gate** (`X/Y/Z/H/S/Sd/T/Td/Rx/Ry/Rz/Matrix1` on q):
  - multiply into `pending[q]` (if none, store the gate's matrix)
- **2q gate** (`CX/CY/CZ/Swap` on (c,t)):
  - flush `pending[c]`, flush `pending[t]` (emit fused gates in order)
  - R3 check: if `pending2[(c,t)] == Some(same gate)` → drop both (cancellation), clear slot
  - else: flush `pending2[(c,t)]` (emit it), store this gate as new `pending2[(c,t)]`
  - `pending2` is keyed by unordered pair; `CX(c,t)` and `CX(t,c)` are different gates (control/target roles) — key must preserve roles: key = (c,t) normalized but gate equality includes roles. For CZ/Swap roles are symmetric; store keyed by sorted pair and compare full gate equality.
- **3q gate** (`CCX/CSWAP`) or **Matrix2**:
  - flush all pending state for every qubit involved (3q: all three; Matrix2: both), flush `pending2` slots touching them, then emit the gate unchanged (Matrix2 never fused).
- **End of input**: flush all remaining pending.

Flush(q) semantics: take `pending[q]`, multiply-accumulate done; recognize product:
1. identity within tolerance `EPS = 1e-12` (all off-diagonal |m| ≤ EPS and |diag − 1| ≤ EPS) → drop
2. known gate recognition (below) → emit specialized gate
3. else → emit `Matrix1 { target: q, matrix }`

Known-gate recognition (element-wise tolerance 1e-12):
- X/Y/Z/H/S/Sd/T/Td: fixed matrices
- diagonal with |diag entries| ≈ 1 → `Rz(φ)` where φ = arg(diag[1]) − arg(diag[0]), normalized: `φ = φ.rem_euclid(2π)` (so φ ∈ [0, 2π))
- (global phase folded into φ; if off-diagonal nonzero but product is e.g. H with global phase, emit Matrix1 — no global-phase extraction in v1, keep simple)

## Window semantics

- **Disjoint-qubit commutation**: 1q gates on different qubits never interact — each qubit's pending is independent, so `X(0)·H(1)·X(0)` fuses the two `X(0)` correctly. This is the only commutation axiom (tensor product structure, no per-rule verification).
- **2q barrier**: a 2q gate flushes its two qubits' pending — `X(0)·CX(0,1)·X(0)` does NOT fuse (correct).
- **R3 strict adjacency**: any 1q gate on c or t flushes `pending2[(c,t)]` (i.e., blocks cancellation). Commuting 1q gates between paired 2q gates (e.g. `Z(c)·CX·CX`) do NOT cancel in v1 — that's R4 territory (per-rule commutation verification), deferred to v2. 1q gates on OTHER qubits between two `CX(c,t)` do not touch the pair slot → cancellation still applies (disjoint commutation).

## Validation

`from_gates`: every gate's qubit indices must be `< num_qubits` (Matrix1/2 included). Errors use existing `QscError` messages (`qubit index is out of range` style, matching state.rs wording).

## Floating-point policy

- Fusion is exact matrix multiplication in f64; recognition uses `EPS = 1e-12` element tolerance.
- Property tests compare state vectors with relative tolerance 1e-9 (looser than recognition EPS on purpose — recognition must be conservative).
- `Rz(θ)` gates: two f64 `theta` values are fused arithmetically; no quantization.

## Tests

- **Unit** (in `compiler.rs` `#[cfg(test)]`): each rule case — `H·H` cancel, `Rz` chain merge + normalization (`Rz(0.5π)·Rz(1.5π)` → `Rz(0)`), `S·S`→`Z`, `T·T`→`Sd`-adjacent? (no: `T·T = S`, `Sd·Sd = T`...), `CX·CX` cancel, `CZ·CZ` cancel, `Swap·Swap` cancel, barrier cases (`X(0)·CX(0,1)·X(0)` no fuse), disjoint-commute case (`X(0)·H(1)·X(0)` fuses to `H(1)`), Matrix1 participation, Matrix2 passthrough, identity-drop, unknown-product→Matrix1, validation errors, no-fusion-circuit identity output.
- **Property** (same module): seeded LCG generator (no new deps), 500 circuits, 1-8 qubits, gate pool {X,Y,Z,H,S,Sd,T,Td,Rx,Ry,Rz,CX,CY,CZ,SWAP,CCX,CSWAP,Matrix1}; apply original vs compiled via `State::apply_gate`; compare re/im vectors (1e-9). Also assert `optimized_gates ≤ original_gates` always.

## Benchmark (acceptance)

New `examples/compile_bench.rs` (does not touch existing `bench.rs`):
- 3 circuit classes at 12/16/20/24 qubits: (a) 1q-dense random interleaved (b) QAOA-style Rz–CX alternating (c) Clifford-style alternating CX
- Metrics: gate count before/after, compile time (µs), execution time original vs compiled (depth-limited at 24q to keep runtime sane)
- CSV → `benchmark-results/compile-fusion.csv`
- Acceptance thresholds from prd.md AC2-AC4

## Docs updates

- `AGENTS.md` Project Structure: add `compiler.rs` line
- `README.md` Architecture tree: add `compiler.rs`; Features: add one bullet (gate-fusion compiler)
