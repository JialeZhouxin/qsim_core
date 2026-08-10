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
