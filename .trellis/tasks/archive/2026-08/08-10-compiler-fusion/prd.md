# PRD: Gate Fusion Compiler Module

## Problem

qsim_core at 20-24 qubits is memory-bandwidth-bound (measured ~16 GB/s ≈ 85% of DDR4 peak; 24q X gate ≈ 33 ms per full-state pass). Each gate application is one full statevector traversal. Reducing the number of traversals reduces runtime linearly.

A compiler step that fuses adjacent/commuting gates (e.g. `Rz(θ1)·Rz(θ2)` → `Rz(θ1+θ2)`, `H·H` → identity) cuts traversal count on typical circuits without changing `State` at all.

## Requirements

**R1. Offline compile API (Rust-only, v1)**
- New module `src/compiler.rs`, exported from `lib.rs`.
- `Circuit { num_qubits, gates }` with:
  - `new(num_qubits) -> Circuit`
  - `from_gates(num_qubits, gates) -> QscResult<Circuit>` — validates qubit indices (trust boundary), reuses `QscError`
  - `num_qubits()`, `num_gates()`, `gates()`
  - `compile(&self) -> CompileResult` — immutable, infallible (pure matrix math)
- `CompileResult { circuit, original_gates, optimized_gates }`

**R2. Fusion rules — scope R1 + R2 + R3**
- R1: same-qubit 1q-1q fusion via 2×2 matrix product (includes `H·H` cancel, `Rz(θ1)·Rz(θ2)` merge)
- R2: diagonal phase chains (Z/S/Sd/T/Td/Rz) merge; phase normalized to `[0, 2π)`
- R3: same-qubit-pair 2q cancellation (`CX·CX`, `CZ·CZ`, `SWAP·SWAP`)
- NOT R4 (pushing 1q gates through 2q gates) — v2 candidate

**R3. Commutation-aware window**
- Gates on disjoint qubits commute (tensor-product structure) — the only commutation axiom used.
- A 2q gate is a barrier for its two qubits' 1q pending state.
- R3 applies only when the two 2q gates are adjacent after R1/R2 processing (any 1q gate on either involved qubit between them blocks cancellation).

**R4. Product policy**
- Recognize known gates from the product matrix: X, Y, Z, H, S, Sd, T, Td, Rz(φ); emit specialized gate.
- Otherwise emit `Matrix1` (measured +12% per-gate cost, but replaces ≥1 full traversal — net win).
- Identity product (within tolerance) → drop the gate entirely.
- `Matrix1` inputs participate in fusion; `Matrix2` inputs pass through untouched (never fused, never generated).

**R5. Constraints**
- `State`, `gate.rs`, `ffi.rs`, `wasm.rs`, python wrapper: zero changes.
- No new dependencies.
- No runtime verification in compile (correctness via tests only).

## Acceptance Criteria

- AC1 (correctness): unit tests per rule + boundary cases; property tests: ≥500 seeded random circuits (1-8 qubits, mixed 1q/2q/3q/Matrix1/Matrix2), original vs compiled applied to `State`, state vectors equal within 1e-9; existing 55 unit + 62 gate checks still pass; circuit with no fusion opportunity compiles to the identical gate sequence.
- AC2 (gate-count reduction, by circuit class):
  - 1q-dense interleaved random: ≥50% fewer gates
  - QAOA-style (Rz–CX alternating): 20–40% fewer
  - Clifford-style alternating CX: ≥0% (never worse)
- AC3 (24q execution): compiled circuit wall time ≤ original for every circuit class (never slower).
- AC4 (compile cost): `compile` on 1000-gate circuit < 10 ms (24q gate pass ≈ 33 ms, so compile must be far cheaper than one traversal).
- AC5: benchmark data recorded under `benchmark-results/` (repo convention, `bench:` commits).

## Out of Scope (v2 candidates)

- R4 commutation pushing, FFI/WASM exposure, huge pages, `PARALLEL_MIN_BLOCKS` tuning, circuit slicing.
