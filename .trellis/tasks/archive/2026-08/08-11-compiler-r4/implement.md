# Implement: R4 Commutation Pushing

## 1. Commutation check
- [ ] `gate_matrix2(&Gate) -> Option<[Complex;16]>` for CX/CY/CZ/Swap/Matrix2 (match state.rs conventions)
- [ ] `commutes(carry_m: &M4, b: &Gate, q: usize) -> bool` — 4×4 product check, EPS 1e-12
- [ ] Unit tests: known true/false pairs (Rz·CX-control ✓, Rz·CX-target ✗, X·CX-target ✓, X·CX-control ✗, H·CX ✗, Z·CZ ✓, Rz·SWAP ✗, identity·anything ✓)

## 2. Hop semantics in Compiler
- [ ] `carry` slots: 1q arrivals never flush (remove v1 `flush_pairs` call on 1q)
- [ ] 2q dispatch: hop-or-flush carries (slots touching q emitted first), R3 cancel-or-store
- [ ] Matrix2 joins 2q machinery (slot + hop); 3q stays barrier
- [ ] End: emit slots then carries
- [ ] Update v1 unit tests where behavior intentionally changed (commuting-gate R3 blocking tests)

## 3. New unit tests (R4 cases)
- [ ] `CX·Rz(0)·CX` → `[Rz(0)]`
- [ ] `CX·X(0)·CX` → 3 gates (X control blocked)
- [ ] `CX·Rz(1)·CX` → 3 gates (Rz target blocked)
- [ ] `CX·X(1)·CX` → `[X(1)]` (X target hops, cancel)
- [ ] both-sides hop: `CX·Rz(0)·X(1)·CX` → `[Rz(0), X(1)]`
- [ ] Matrix2 hop + cancel cases
- [ ] 3q barrier unchanged
- [ ] single-gate verbatim still holds

## 4. Property tests
- [ ] Extend generator: R4 stress patterns (Rz–CX alternating rings, X–CX alternating, random 1q/2q mixes)
- [ ] 500+ circuits, 1e-9 equivalence, `optimized ≤ original`

## 5. Bench + acceptance
- [ ] `compile_bench.rs`: QAOA generator gains Rx mixing layer (realistic); keep 1q-dense + clifford
- [ ] Run 12/16/20/24; CSV `benchmark-results/compile-fusion-r4.csv`
- [ ] AC2/AC3/AC4 checks (1q-dense ≥50% no-regress, qaoa ≥10%, never slower, <10ms/1000)

## 6. Docs + commit
- [ ] Spec update (`.trellis/spec/backend/gate-fusion-compiler.md` R4 section)
- [ ] `cargo fmt` (only touched files), full `cargo test`, `verify_gates`
- [ ] Commit `feat: compiler R4 — commute-hop 1q gates through 2q gates`
- [ ] Trellis journal + archive

## Validation commands
- `cargo test`
- `cargo run --release --example verify_gates`
- `cargo run --release --example compile_bench -- --csv benchmark-results/compile-fusion-r4.csv`
