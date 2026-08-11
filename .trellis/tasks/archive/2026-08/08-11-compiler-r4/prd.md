# PRD: R4 — Commutation-Aware 1q Gate Pushing (v2 of compiler)

## Problem

v1 compiler (R1+R2+R3) fuses only gates that are equivalent-adjacent after disjoint-qubit commutation. A 2q gate is a hard barrier for its two qubits, so circuits like QAOA (1q gates pinned between 2q gates on the same qubit) get 0% reduction. R4 lets a 1q gate **hop over a 2q gate it commutes with**, so the 1q gates on each qubit collect and fuse across 2q layers.

## Requirements

**R1. Hop semantics (pure commutation, no rewrites)**
- A pending fused 1q gate on qubit q hops over a 2q gate B touching q iff `[G, B] = 0` (G⊗I or I⊗G vs B's 4×4 matrix, element tolerance 1e-12).
- No gate REWRITES: `Rz` on a CX target does NOT hop (it does not commute) — pushing it through via phase-polynomial identities (`CX·(I⊗Rz(θ)) = (Rz(θ)⊗Rz(−θ))·CX`) is **out of scope (v3)**.
- Hopped 1q gates keep fusing with later same-qubit 1q gates.

**R2. 2q gate handling (R3 upgrade)**
- On 2q gate B(c,t): hop-or-flush carries of c,t (non-commuting carry → flush: emit pair slots touching that qubit first, then the carry).
- R3 cancellation now applies across hopped carries: `CX(0,1)·Rz(0)·CX(0,1)` → `[Rz(0)]` (v1 emitted 3 gates).
- Matrix2 joins the slot/hop machinery (v1 hard barrier) — it is stored in pair slots and checked for commutation like any 2q gate; it is still never fused into.

**R3. Commutation via matrix check, not rule tables**
- `commutes(G, B)` = exact 4×4 check `[G⊗I, B] ≈ 0` (or I⊗G when G acts on the other qubit). No hand-derived per-gate rules — the matrix check is the single source of truth and automatically covers Matrix1 carries.
- Cost budget: O(4×4 matmul ×2) per check, ≤2 checks per 2q gate — must stay <10ms/1000 gates (AC4).

**R4. Constraints**
- 3q gates (CCX/CSWAP) remain hard barriers (no hop checks).
- Single-gate verbatim rule, phase-exactness, Matrix1 fallback: unchanged from v1.
- API unchanged: `Circuit::compile()` signature identical. No new deps.

## Acceptance Criteria

- AC1: all v1 tests still pass (semantic changes are only *more* fusion: commuting gates no longer block R3; visible sequences for non-commuting cases unchanged); new unit tests per hop/cancel case; 500+ seeded property circuits (extend pool with R4 stress patterns) state-equivalent within 1e-9; existing 78 tests + 62 gate checks green.
- AC2 (gate-count reduction, 24q):
  - 1q-dense random: ≥50% (v1: 82% — must not regress)
  - QAOA-style (Rz ring + Rx ring, realistic): ≥10% (v1: 0%)
  - Clifford-style: ≥0% (never worse)
- AC3: compiled execution never slower than original (24q).
- AC4: compile <10ms per 1000 gates.
- AC5: results to `benchmark-results/compile-fusion-r4.csv` (local, gitignored per repo convention).

## Out of Scope (v3 candidates)

- Phase-polynomial rewrites (`Rz` through CX target with control correction) — the real QAOA unlock.
- 3q gate hop checks, multi-hop scheduling beyond single carry, parallel compile.
