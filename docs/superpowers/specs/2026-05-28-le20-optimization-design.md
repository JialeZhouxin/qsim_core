# ≤20 Qubits Optimization Design

Date: 2026-05-28

## Context

`qsim_core` is a single-threaded CPU statevector simulator using SoA storage:

```rust
reals: Vec<f64>
imags: Vec<f64>
```

Target scope is performance optimization for simulations up to 20 qubits. Current benchmark work already added Rust coverage for Z/S/T/CZ/Swap/collapse and Docker-based environment capture. Existing Docker Desktop results show high noise, so optimization decisions need staged benchmark validation.

Core judgment: for statevector simulation, large gains come mostly from reducing unnecessary statevector memory traversal and wasted visits, not only from faster per-amplitude arithmetic. For this scope, use low-risk perf-first work: make small kernel changes with targeted benchmark evidence, avoid mixing unrelated micro-optimizations.

## Goals

- Optimize ≤20 qubit workloads.
- First optimization batch: Z/S/T single-qubit diagonal gates only.
- Use benchmark evidence before accepting performance claims.
- Keep public API unchanged.
- Keep math behavior unchanged.

## Success Criteria

An optimization is accepted when:

- Optimized gate targeted benchmark improves by at least 10% in median time, and
- `macro_h_rz_cx` does not regress by more than 5%.

Notes:

- `macro_h_rz_cx` does not currently include Z/S/T, so it is mainly a guardrail, not primary signal for this batch.
- If 12-qubit results regress but 16/20-qubit results clearly improve, prefer the ≤20 target and decide manually with benchmark evidence.
- If Docker single-run results conflict with local results, run multi-round directories before deciding.

## Benchmark Strategy

Use two stages.

### Stage A: Local targeted fast screen

Add or use benchmark filtering so the Rust runner can execute only relevant cases:

```text
--only z,s,t,z_q0,z_qmid,z_qlast,s_q0,s_qmid,s_qlast,t_q0,t_qmid,t_qlast,macro_h_rz_cx
```

Example intended command:

```powershell
cargo run --release --example bench -- --sizes 12,16,20 --repeats 20 --warmup 2 --only z,s,t,z_q0,z_qmid,z_qlast,s_q0,s_qmid,s_qlast,t_q0,t_qmid,t_qlast,macro_h_rz_cx
```

Purpose: quick signal for Z/S/T traversal optimization.

### Stage B: Docker full confirmation

Run full benchmark in recorded environment:

```powershell
.\scripts\run-bench-docker.ps1 -Repeats 20 -Warmup 2 -NoBuild
py scripts\parse_bench.py --original benchmark-results\baseline-harness-v1\rust.csv --optimized benchmark-results\rust.csv
```

Purpose: guard against broad regressions and preserve reproducibility.

If Docker output is noisy or contradictory, run multiple Docker rounds into directories and compare directory-vs-directory with `scripts/parse_bench.py`.

## First Batch Design: Z/S/T Block Traversal

Current Z/S/T implementation scans all `N` amplitudes and branches on the target bit, but only `N/2` amplitudes are affected.

Current pattern:

```rust
for idx in 0..self.len() {
    if idx & mask != 0 {
        // update amplitude
    }
}
```

Introduce a shared traversal helper:

```rust
fn for_each_one_mask_block(
    &mut self,
    mask: usize,
    mut apply: impl FnMut(&mut Self, usize),
)
```

Traversal:

```text
block = mask << 1
for base in (0..len).step_by(block):
  for offset in 0..mask:
    idx = base | mask | offset
```

Apply it to:

- `apply_z`
- `apply_phase_quarter` (S gate path)
- `apply_t`

Expected effects:

- Visit only indices where target bit is 1.
- Remove branch from hot loop.
- Reduce wasted index checks.
- Preserve API and math semantics.

## Risk Management

Risks:

- Incorrect block indexing could update wrong amplitudes.
- Benchmark noise could cause false conclusions.
- `macro_h_rz_cx` is not sensitive to Z/S/T improvements, so macro only detects unrelated regressions.

Mitigation:

- Run `cargo test` before benchmark claims.
- Use existing Z/S/T unit tests.
- Use targeted benchmark first, then Docker confirmation.
- Do not mix this change with `#[inline]`, matrix optimizations, CZ/Swap changes, or gate fusion.

Rollback rules:

- If `cargo test` fails: revert immediately.
- If targeted benchmark improvement is below 10% or unstable: do not accept without multi-round confirmation.
- If Docker full benchmark shows `macro_h_rz_cx` regression over 5% and multi-round confirmation supports it: revert.

## Deferred Work

After the first batch:

1. CZ block traversal
   - Visits only control=1 and target=1 indices (`N/4`).
   - Higher index complexity than Z/S/T.

2. Swap block traversal
   - Pair-based update over `N/4` relevant states.
   - Higher correctness risk.

3. Collapse-specific benchmark and traversal optimization
   - First separate pure collapse cost from state setup/H gate cost.
   - Then reduce full-vector scans.

4. Gate fusion / phase fusion
   - Potentially largest gain by reducing full statevector traversal count.
   - Requires executor/circuit-level design; do not mix with kernel changes.

5. `#[inline]` and matrix1/matrix2 micro-optimizations
   - Keep separate from traversal work.
   - Evaluate independently because previous Docker signal was noisy.

## Approval

User approved this design interactively on 2026-05-28.
