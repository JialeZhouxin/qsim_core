# Swap Block Traversal Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Optimize `apply_swap` by visiting each swap pair exactly once instead of scanning every amplitude with a branch.

**Architecture:** Add one private `State` pair traversal helper that normalizes two masks into low/high order, visits indices where `low=0, high=1`, and yields the paired `low=1, high=0` index. Use it only in `apply_swap`; do not touch CX, CZ, Matrix2, or public API. Verify with distinguishable unnormalized buffers so permutation errors are visible.

**Tech Stack:** Rust 2024, Cargo tests, existing `examples/bench.rs` benchmark runner, existing Docker benchmark harness.

---

## Scope

In scope:

- `src/state.rs`
  - Add tests for Swap pair permutations.
  - Add private helper `for_each_low_zero_high_one_pair_block`.
  - Rewrite `apply_swap` to use helper.

Out of scope:

- `apply_cx`
- `apply_cz`
- `apply_matrix2`
- gate fusion
- benchmark CSV schema
- `CONTEXT.md`
- ADR

## Success Criteria

Accept when:

- `cargo test` passes.
- Local targeted benchmark shows aggregate `swap` 16/20 qubit rows improve by at least 20%.
- Pair-level Swap rows mostly improve by at least 20%.
- One 16q small-scale pair exception is acceptable.
- 20q must not show systematic pair-level regression.
- Docker full benchmark does not show confirmed `macro_h_rz_cx` regression above 5%.

12-qubit benchmark rows are reference only.

---

### Task 1: Add Swap permutation tests

**Files:**
- Modify: `src/state.rs`

- [ ] **Step 1: Add adjacent Swap test**

Add to `#[cfg(test)] mod tests`:

```rust
#[test]
fn swap_gate_exchanges_adjacent_qubit_branches() {
    let reals = [0.0, 1.0, 2.0, 3.0];
    let imags = [0.0; 4];
    let mut state = State::from_buffers_copy(2, &reals, &imags, false).unwrap();

    state.apply_swap(0, 1).unwrap();

    assert_eq!(state.reals(), &[0.0, 2.0, 1.0, 3.0]);
    assert_eq!(state.imags(), &[0.0; 4]);
}
```

- [ ] **Step 2: Add reversed Swap test**

```rust
#[test]
fn swap_gate_is_symmetric_for_qubit_order() {
    let reals = [0.0, 1.0, 2.0, 3.0];
    let imags = [0.0; 4];
    let mut state = State::from_buffers_copy(2, &reals, &imags, false).unwrap();

    state.apply_swap(1, 0).unwrap();

    assert_eq!(state.reals(), &[0.0, 2.0, 1.0, 3.0]);
    assert_eq!(state.imags(), &[0.0; 4]);
}
```

- [ ] **Step 3: Add non-adjacent Swap test**

```rust
#[test]
fn swap_gate_supports_non_adjacent_qubits() {
    let reals = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0];
    let imags = [0.0; 8];
    let mut state = State::from_buffers_copy(3, &reals, &imags, false).unwrap();

    state.apply_swap(0, 2).unwrap();

    assert_eq!(state.reals(), &[0.0, 4.0, 2.0, 6.0, 1.0, 5.0, 3.0, 7.0]);
    assert_eq!(state.imags(), &[0.0; 8]);
}
```

- [ ] **Step 4: Run tests**

Run:

```powershell
cargo test swap_gate
```

Expected: pass before optimization, because existing behavior is correct.

- [ ] **Step 5: Commit tests**

```bash
git add src/state.rs
git commit -m "test: cover swap pair permutations"
```

---

### Task 2: Add Swap pair block traversal helper

**Files:**
- Modify: `src/state.rs`

- [ ] **Step 1: Add helper near traversal helpers**

Add after `for_each_both_masks_block`:

```rust
fn for_each_low_zero_high_one_pair_block(
    &mut self,
    mask_a: usize,
    mask_b: usize,
    mut apply: impl FnMut(&mut Self, usize, usize),
) {
    let (low_mask, high_mask) = if mask_a < mask_b {
        (mask_a, mask_b)
    } else {
        (mask_b, mask_a)
    };
    let low_block = low_mask << 1;
    let high_block = high_mask << 1;

    for high_base in (0..self.len()).step_by(high_block) {
        for mid_base in (0..high_mask).step_by(low_block) {
            for offset in 0..low_mask {
                let i = high_base | high_mask | mid_base | offset;
                let j = (i | low_mask) & !high_mask;
                apply(self, i, j);
            }
        }
    }
}
```

- [ ] **Step 2: Run full tests**

Run:

```powershell
cargo test
```

Expected: pass. Helper may warn unused until Task 3.

- [ ] **Step 3: Commit helper**

```bash
git add src/state.rs
git commit -m "perf: add swap pair block traversal helper"
```

---

### Task 3: Rewrite `apply_swap`

**Files:**
- Modify: `src/state.rs`

- [ ] **Step 1: Replace full scan in `apply_swap`**

Use:

```rust
pub fn apply_swap(&mut self, a: usize, b: usize) -> QscResult<()> {
    self.validate_distinct_qubits(a, b)?;
    let a_mask = bit_mask(a);
    let b_mask = bit_mask(b);
    self.for_each_low_zero_high_one_pair_block(a_mask, b_mask, |state, i, j| {
        state.swap_amplitudes(i, j);
    });
    Ok(())
}
```

- [ ] **Step 2: Run full tests**

Run:

```powershell
cargo test
```

Expected: pass.

- [ ] **Step 3: Run local targeted Swap benchmark**

Run:

```powershell
cargo run --release --example bench -- --sizes 12,16,20 --repeats 20 --warmup 2 --only swap,swap_0_1,swap_mid_mid+1,swap_last-1_last,macro_h_rz_cx --csv benchmark-results/swap-local.csv
```

Expected: CSV created. 16/20 aggregate Swap rows should improve at least 20%; pair-level rows should mostly improve at least 20%.

- [ ] **Step 4: Commit Swap optimization**

```bash
git add src/state.rs
git commit -m "perf: use block traversal for swap"
```

---

### Task 4: Docker confirmation

**Files:**
- Write: `benchmark-results/rust.csv`
- Write: `benchmark-results/numpy.csv`
- Write: `benchmark-results/environment.txt`
- Write: `benchmark-results/swap-docker-compare.txt`

- [ ] **Step 1: Run Docker full benchmark**

Run:

```powershell
.\scripts\run-bench-docker.ps1 -Repeats 20 -Warmup 2 -NoBuild
```

Expected: `benchmark-results/rust.csv` exists.

- [ ] **Step 2: Compare against baseline**

Run:

```powershell
py scripts\parse_bench.py --original benchmark-results\baseline-harness-v1\rust.csv --optimized benchmark-results\rust.csv > benchmark-results\swap-docker-compare.txt
```

Expected: Swap rows and `macro_h_rz_cx` rows are present.

- [ ] **Step 3: Evaluate criteria**

Accept if:

```text
aggregate swap 16/20 >=20% improvement
pair-level Swap mostly >=20% improvement
20q no systematic pair-level regression
macro_h_rz_cx confirmed regression <=5%
```

If results are noisy or contradictory, run local multi-round targeted Swap benchmark before deciding.

---

### Task 5: Document result

**Files:**
- Modify: `docs/optimization-roadmap.md`

- [ ] **Step 1: Record benchmark result**

Add a short implementation record under candidate 7 or roadmap section:

```text
Swap block traversal implemented with low=0/high=1 pair traversal. Local/Docker benchmark summary: ...
```

- [ ] **Step 2: Commit docs**

```bash
git add docs/optimization-roadmap.md
git commit -m "docs: record swap traversal benchmark result"
```

---

## Notes

- Do not touch `apply_cx`, `apply_cz`, or `apply_matrix2`.
- Do not change benchmark `amplitude_updates`; it represents effective swap pair amplitude work, not visited indices.
- Use `validate=false` in permutation tests so amplitudes can be distinguishable and unnormalized.
