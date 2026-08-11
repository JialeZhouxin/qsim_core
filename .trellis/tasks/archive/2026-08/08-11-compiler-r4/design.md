# Design: R4 — Commutation Pushing

## Algorithm (single pass, carry hops)

State per qubit: `carry[q]: Option<(Gate, M4, fused)>` — unchanged from v1 (fused 1q accumulator, verbatim single gate, matrix).
State per unordered pair: `slot[pair]: Option<Gate>` — the last un-canceled 2q gate (R3).

Invariant: **any stored slot gate is older than the carries of its qubits** (a carry only survives past gates it commuted with). Therefore emission order on flush is always: slots first, then carries.

Gate dispatch:

- **1q gate G on q** — fuse into `carry[q]` (create if empty). Never flushes anything. (v1 flushed pair slots here; the hop semantics make that unnecessary and it blocked R4 cancellations.)
- **2q gate B on (c,t)**:
  1. For q in [c, t]: if `carry[q]` exists and `!commutes(carry[q], B, q)` → flush: emit every slot touching q (each once), then emit `carry[q]`. (Commuting carries hop — they stay pending and are now logically after B.)
  2. R3: if `slot[pair(c,t)] == Some(B)` → clear slot; B is canceled (nothing emitted for B).
  3. Else: emit `slot[pair(c,t)]` if present; store `slot[pair(c,t)] = B`.
- **3q gate / Matrix2** — 3q: flush all slots and carries of its 3 qubits, emit the gate (hard barrier). Matrix2: treated as a 2q gate per step above (hop checks + slot), still never fused into.
- **End** — emit all slots, then all carries.

## Commutation check (single source of truth)

```
commutes(carry_m: &M4, b_gate: &Gate, q: usize) -> bool
```
- Build B's 4×4 matrix (CX/CY/CZ/Swap standard; Matrix2 from its own entries).
- Build G = carry_m on qubit q: if q is the gate's first-listed qubit → G⊗I, else I⊗G (consistent with the gate's own |q0,q1⟩ basis).
- Return `G·B ≈ B·G` elementwise within `EPS = 1e-12`.

No hand-derived rule tables — the matrix check covers any carry product (incl. Matrix1) automatically. Approximate commutation within EPS is conservative (a near-commuting hop perturbs the state by ≤ EPS × amplitude; property tests at 1e-9 catch drift).

Cost: 2 × 64-complex-mult 4×4 products ≈ 1-2µs, ≤2 checks per 2q gate → ~1-2ms per 1000-gate circuit (AC4 headroom 5-10x).

## R3 upgrades vs v1 (visible behavior changes)

| Case (v1 → R4) | v1 | R4 |
|---|---|---|
| `CX(0,1)·Rz(0)·CX(0,1)` | 3 gates | `[Rz(0)]` (Rz hops, CXs cancel) |
| `CX(0,1)·X(0)·CX(0,1)` | 3 gates | 3 gates (X on control does not commute — hop fails, flush) |
| `CX(0,1)·Matrix2(0,1)·CX(0,1)` | 3 gates (M2 barrier) | cancel if M2 == CX-matrix and self-inverse, else 3 gates |
| 1q on q after stored slot | slot flushed at next 2q/3q | slot stays until a non-commuting flush or cancel |

All changes are strictly more fusion or identical — never less. v1 unit tests that assert exact sequences remain valid except tests asserting the OLD blocking behavior; those are updated to the new (correct) expectation.

## QAOA expectation (honest)

- `Rz(q)` hops over CX where q is CONTROL (commutes); is flushed where q is TARGET (does not commute — needs phase-polynomial, v3).
- `Rx(q)` hops over CX where q is TARGET; blocked where q is CONTROL.
- Realistic QAOA (Rz ring + Rx ring): per qubit roughly half the 1q layers fuse → expect ~10-25% total reduction (vs v1 0%). Phase-polynomial rewriting (v3) is the full QAOA unlock.

## Tests

- Unit: hop cases (Rz over CX control, X over CX target, blocked H/Rz-target, both-sides hop cancel), R3 across hops, Matrix2 hop/cancel, 3q barrier, verbatim rule, no-fusion identity.
- Property: extend generator with R4 stress patterns (Rz–CX alternating, X–CX alternating, random walks); 500+ circuits, 1-8 qubits, 1e-9 state equivalence; optimized ≤ original always.
- Bench: extend `examples/compile_bench.rs` QAOA generator with Rx mixing layer (realistic); rerun 12/16/20/24; CSV `benchmark-results/compile-fusion-r4.csv`.

## Docs

- Update `.trellis/spec/backend/gate-fusion-compiler.md` (R4 section: matrix-check commutation, phase-polynomial = v3).
