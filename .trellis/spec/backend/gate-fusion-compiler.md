# Gate-Fusion Compiler — Project-Specific Conventions

Conventions and lessons for `src/compiler.rs` (learned during v1 implementation, 2026-08).

## Hard Constraints

1. **Phase-exactness**: compiled circuits must reproduce the original state vector (not just fidelity). The simulator's `apply_rz(θ) = diag(e^{−iθ/2}, e^{iθ/2})` carries a symmetric phase, so a `diag(1, e^{iφ})` product CANNOT be emitted as `Rz(φ)` exactly. **Diagonal products must be emitted as `Matrix1`**, never `Rz`. Recognition table is limited to global-phase-free gates: X/Y/Z/H/S/Sd/T/Td + identity-drop.
2. **Single-gate verbatim rule**: a pending slot fused from exactly one gate is re-emitted as its original gate. Without this, `Rz` inputs would silently turn into `Matrix1` even with zero fusion, breaking "no-fusion circuit compiles identically".
3. **R3 strict adjacency**: any 1q gate on either qubit of a pending 2q pair blocks cancellation. Commuting 1q gates between paired 2q gates need per-rule commutation tables — that is R4, deferred to v2.

## Scope Facts

- R1+R2+R3 deliver ~82% gate reduction / ~4.7x speedup on 1q-dense circuits at 24 qubits (see `benchmark-results/compile-fusion.csv`).
- **QAOA-style circuits get 0% from R1-R3**: every 1q gate is pinned between two 2q gates on its own qubit. R4 (commutation push) is the QAOA unlock — do not promise QAOA gains for v1 rules.
- Clifford-style circuits: 0% reduction, never slower (compiler is harmless).
- `compile` is O(n) and must stay <10ms per 1000 gates (measured ~1.7ms).

## Forbidden Patterns

- Emitting `Rz(φ)` for arbitrary diagonal products (phase loss — breaks property tests).
- Fusing through a 2q gate (barrier semantics are the correctness contract).
- Generating `Matrix2` from fusion (measured 4.5x slower than CX at 24q — always negative optimization).


## R4 — Commutation Pushing (v2, 2026-08)

### What changed
- A fused 1q carry hops over any 2q gate it commutes with (`[G, B] = 0`), so 1q gates collect across 2q layers; R3 cancellation now applies across hopped gates (`CX·Rz(0)·CX` → `[Rz(0)]`).
- `commutes()` is an exact 4×4 matrix check — NO hand-derived rule tables (single source of truth, covers Matrix1 carries automatically).
- `Matrix2` joined the slot/hop machinery (v1 hard barrier); 3q gates remain hard barriers.

### Hard-earned lessons
1. **Slot emission must be FIFO (chronological)**: stored 2q slots sharing qubits do not commute; emitting them in pair-index or per-qubit scan order reorders non-commuting gates (caught by property tests).
2. **Storing a new 2q gate must flush every stored slot touching either of its qubits**, not just its own pair: `CX(0,1)·CX(0,2)·CX(0,1)` must NOT cancel (CX(1,2) between would not commute — actually CX(0,2) does commute with CX(0,1), but overlapping-pair gates in general do not; conservative flush is correct). 2q-2q commutation awareness = future work.
3. **QAOA honest number: ~2% reduction from pure commutation**. Ring CX order puts every qubit in a non-commuting (target) position each layer, so 1q carries are flushed every layer. Phase-polynomial rewriting (`CX·(I⊗Rz(θ)) = (Rz(θ)⊗Rz(−θ))·CX`) is v3 — the real QAOA unlock. Do not promise QAOA gains for hop-only rules.
4. **AC3 noise floor**: identical gate sequences measure ±2-3% run-to-run on dev laptops; acceptance margin is 5%.

### Measured (24q, `benchmark-results/compile-fusion-r4.csv`)
- 1q-dense: 83.2% gate reduction, ~3.8-5.0x speedup (v1: 82.1% / 4.7x)
- QAOA: 2.1%; Clifford: 0.0% (never slower)
- compile: ~5.7ms per 1000 gates (budget 10ms)
