# Implement: Gate Fusion Compiler

Ordered checklist. Each step: implement → compile → test → next.

## 1. Module skeleton
- [ ] `src/compiler.rs`: `Circuit`, `CompileResult`, `new`, `from_gates` (validation), accessors
- [ ] `lib.rs`: `pub mod compiler;` + re-export `Circuit`, `CompileResult`
- [ ] Validation tests (out-of-range for every gate kind incl. Matrix1/Matrix2)

## 2. Fusion math
- [ ] 2×2 `Complex` matrix multiply helper
- [ ] Known-gate recognition table (X/Y/Z/H/S/Sd/T/Td/Rz(φ)) with `EPS = 1e-12`
- [ ] Identity detection (drop) + `Rz` phase normalization `rem_euclid(2π)`
- [ ] `flush(q)`: recognize-or-Matrix1
- [ ] Unit tests: recognition of each known gate, identity drop, unknown → Matrix1, normalization

## 3. Compile pass
- [ ] Single-pass loop: 1q accumulate; 2q flush + R3 cancel-or-store; 3q/Matrix2 flush-all + passthrough; end-of-input flush
- [ ] `pending2` unordered-pair slots with role-preserving key
- [ ] Unit tests: R1 cases, R2 phase chains, R3 cancellations, barrier cases, disjoint-commute case, Matrix1 participation, Matrix2 passthrough, no-fusion identity output, `optimized_gates ≤ original_gates`

## 4. Property tests
- [ ] Seeded LCG generator, 500 circuits, 1-8 qubits, gate pool per design.md
- [ ] State-vector equivalence 1e-9, all sizes
- [ ] `cargo test` green (existing 55 + 62 untouched)

## 5. Benchmark + acceptance
- [ ] `examples/compile_bench.rs`: 3 circuit classes × 4 sizes; gate counts, compile time, execution time
- [ ] Run: `cargo run --release --example compile_bench -- --csv benchmark-results/compile-fusion.csv`
- [ ] Verify AC2 (≥50% / 20-40% / ≥0%), AC3 (never slower), AC4 (<10 ms per 1000 gates)
- [ ] `cargo run --release --example bench -- --sizes 12,16,20 --repeats 5` — no regression vs baseline

## 6. Docs + commit
- [ ] `AGENTS.md` module list + `README.md` architecture/features
- [ ] `cargo fmt` clean
- [ ] Commit `feat: add gate-fusion compiler (Circuit::compile, R1+R2+R3)` + `bench:` CSV commit
- [ ] Trellis: journal session, archive task

## Validation commands
- `cargo test` (all)
- `cargo run --release --example verify_gates` (62 checks)
- `cargo run --release --example compile_bench -- --csv benchmark-results/compile-fusion.csv`
