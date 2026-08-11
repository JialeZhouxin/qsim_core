# PRD: Compiler v3 — Phase-Polynomial Rewriting + 2q Commutation

## Problem

R4 measured QAOA at only 2.1% (24q): the CX ring order puts every qubit in a
non-commuting (target) position each layer, so pure commutation hops cannot
collect 1q gates across layers. The real QAOA unlock is **phase-polynomial
rewriting**: a CX chain with diagonal gates (Rz) is equivalent to a circuit
where each CX qubit carries a phase on its parity class — `CX·(I⊗Rz(θ)) =
(Rz(θ)⊗Rz(−θ))·CX` lets 1q phases commute through CX *targets* by splitting
onto the control. Phases on the same parity merge into one gate. 2q-2q
commutation awareness additionally lets overlapping-pair slots survive
commuting neighbors (more CX·CX cancellation).

## Requirements

**R1. `src/compiler/commute.rs` — commutation algebra module (deep)**
- Move/own ALL commutation checks: `commutes_1q_2q` (existing 4×4 logic from
  R4), new `commutes_2q_2q` (16×16 check). Single source of truth, no rule
  tables, EPS 1e-12.
- Slot flush upgrade: a stored 2q slot touching c/t is flushed on new 2q
  arrival UNLESS it commutes with the new gate (checked via `commutes_2q_2q`).

**R2. `src/compiler/phase.rs` — phase-polynomial pass (deep, independent)**
- Input: gate list; scope v3.1: **CX + Rz (arbitrary θ) + identity**. Other
  gates are hard barriers for the pass.
- Semantics: for each maximal CX-chain segment, track each qubit's parity
  (XOR of CX controls on the path); each Rz(q, θ) contributes phase θ to
  parity(q); merge phases on identical parity into one Rz; re-emit gates in
  original order with merged phases. Optional (design-time): emit merged
  diagonal as single Matrix1 on lowest-index qubit of the parity class.
- Phase-exactness contract: products of phases are diagonal — emit as
  `Matrix1`, NEVER `Rz` (spec: symmetric-phase constraint).
- Pass must not grow gate count; identity Rz(0) dropped.

**R3. Integration (deep module: `Circuit::compile()` unchanged)**
- Pipeline order decided in design.md with evidence (e.g. fusion → phase →
  fusion vs phase → fusion); must keep compile <10ms/1000 gates.
- `compile()` signature identical. No new deps.

**R4. Constraints**
- 3q gates = hard barriers (unchanged). No new rule tables. Verbatim rule
  and single-gate identity-drop unchanged. FFI/WASM/alloc out of scope.

## Acceptance Criteria

- AC1: all existing tests green (92 + 62 gate checks); new unit tests per
  phase-poly identity (`CX·Rz(t)·CX` → `Rz(c)·Rz(t)` split case, parity
  merge, 2q-2q slot survival, commute.rs unit tests); property stress:
  layered CX-ring + Rz-ring patterns (n∈{3,5,8}, 40 iters) state-equivalent
  within 1e-9, gate count never grows.
- AC2 (24q gate-count reduction, `benchmark-results/compile-fusion-v3.csv`):
  - 1q-dense: ≥50% (no regression from 83.2%)
  - QAOA: ≥15% (R4 honest baseline 2.1%; phase poly should merge per-parity
    phases across all 8 layers — if measured reality falls short, document
    why and adjust the threshold with evidence, never fudge)
  - Clifford: ≥0% (never worse)
- AC3: compiled execution never slower than original (24q, ±5% noise margin).
- AC4: compile <10ms per 1000 gates.
- AC5: `compile_bench.rs` QAOA generator unchanged (honest benchmark).

## Out of Scope

- Rx-side phase poly (needs basis rotation), 3q gates, FFI/WASM, huge pages,
  parallel compile.
