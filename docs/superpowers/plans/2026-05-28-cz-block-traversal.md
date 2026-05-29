# CZ Block Traversal Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Optimize `apply_cz` by visiting only amplitudes where both control and target bits are 1.

**Architecture:** Add one private `State` traversal helper for two masks both set. Use it only in `apply_cz`; do not touch CX, Swap, Matrix2, or public API. Verify with adjacent, reversed, and non-adjacent qubit tests, then benchmark only CZ plus macro guardrail locally and full Docker benchmark for confirmation.

**Tech Stack:** Rust 2024, Cargo tests, existing `examples/bench.rs` benchmark runner, existing Docker benchmark harness.

---

## Scope

In scope:

- `src/state.rs`
  - Add tests for CZ affected branches.
  - Add private helper `for_each_both_masks_block`.
  - Rewrite `apply_cz` to use helper.

Out of scope:

- `apply_swap`
- `apply_cx`
- `apply_matrix2`
- benchmark CSV schema
- `CONTEXT.md`
- ADR
- new spec document

## Success Criteria

Accept when:

- `cargo test` passes.
- Local targeted CZ benchmark shows 16/20 qubit CZ rows improve by at least 20%.
- Docker full benchmark does not show confirmed `macro_h_rz_cx` regression above 5%.

12-qubit benchmark rows are reference only.

---

### Task 1: Add CZ correctness tests

**Files:**
- Modify: `src/state.rs`

- [ ] **Step 1: Add adjacent CZ test**

Add to `#[cfg(test)] mod tests`:

```rust
#[test]
fn cz_gate_only_flips_both_one_branch() {
    let inv = 0.5;
    let reals = [inv, inv, inv, inv];
    let imags = [0.0; 4];
    let mut state = State::from_buffers_copy(2, &reals, &imags, true).unwrap();

    state.apply_cz(0, 1).unwrap();

    assert_complex_close(&state, 0, 0.5, 0.0);
    assert_complex_close(&state, 1, 0.5, 0.0);
    assert_complex_close(&state, 2, 0.5, 0.0);
    assert_complex_close(&state, 3, -0.5, 0.0);
}
```

- [ ] **Step 2: Add reversed qubit CZ test**

```rust
#[test]
fn cz_gate_is_symmetric_for_control_and_target_order() {
    let inv = 0.5;
    let reals = [inv, inv, inv, inv];
    let imags = [0.0; 4];
    let mut state = State::from_buffers_copy(2, &reals, &imags, true).unwrap();

    state.apply_cz(1, 0).unwrap();

    assert_complex_close(&state, 0, 0.5, 0.0);
    assert_complex_close(&state, 1, 0.5, 0.0);
    assert_complex_close(&state, 2, 0.5, 0.0);
    assert_complex_close(&state, 3, -0.5, 0.0);
}
```

- [ ] **Step 3: Add non-adjacent CZ test**

For 3 qubits, `cz(0, 2)` should flip indices `5` and `7` only:

```rust
#[test]
fn cz_gate_supports_non_adjacent_qubits() {
    let amp = std::f64::consts::FRAC_1_SQRT_2 / 2.0;
    let reals = [amp; 8];
    let imags = [0.0; 8];
    let mut state = State::from_buffers_copy(3, &reals, &imags, true).unwrap();

    state.apply_cz(0, 2).unwrap();

    for idx in 0..8 {
        let expected = if idx == 5 || idx == 7 { -amp } else { amp };
        assert_complex_close(&state, idx, expected, 0.0);
    }
}
```

- [ ] **Step 4: Run tests**

Run:

```powershell
cargo test cz_gate
```

Expected: pass before optimization, because existing behavior is correct.

- [ ] **Step 5: Commit tests**

```bash
git add src/state.rs
git commit -m "test: cover cz affected branches"
```

---

### Task 2: Add two-mask block traversal helper

**Files:**
- Modify: `src/state.rs`

- [ ] **Step 1: Add helper near traversal helpers**

Add after `for_each_one_mask_block`:

```rust
fn for_each_both_masks_block(
    &mut self,
    mask_a: usize,
    mask_b: usize,
    mut apply: impl FnMut(&mut Self, usize),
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
                apply(self, high_base | high_mask | mid_base | low_mask | offset);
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
git commit -m "perf: add both-masks block traversal helper"
```

---

### Task 3: Rewrite `apply_cz`

**Files:**
- Modify: `src/state.rs`

- [ ] **Step 1: Replace full scan in `apply_cz`**

Use:

```rust
pub fn apply_cz(&mut self, control: usize, target: usize) -> QscResult<()> {
    self.validate_distinct_qubits(control, target)?;
    let control_mask = bit_mask(control);
    let target_mask = bit_mask(target);
    self.for_each_both_masks_block(control_mask, target_mask, |state, idx| {
        state.reals[idx] = -state.reals[idx];
        state.imags[idx] = -state.imags[idx];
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

- [ ] **Step 3: Run local targeted CZ benchmark**

Run:

```powershell
cargo run --release --example bench -- --sizes 12,16,20 --repeats 20 --warmup 2 --only cz,cz_q0_qmid,cz_qmid_qlast,cz_q0_qlast,macro_h_rz_cx --csv benchmark-results/cz-local.csv
```

Expected: CSV created. 16/20 CZ rows should improve at least 20% against baseline/previous run.

- [ ] **Step 4: Commit CZ optimization**

```bash
git add src/state.rs
git commit -m "perf: use block traversal for cz"
```

---

### Task 4: Docker confirmation

**Files:**
- Write: `benchmark-results/rust.csv`
- Write: `benchmark-results/numpy.csv`
- Write: `benchmark-results/environment.txt`
- Write: `benchmark-results/cz-docker-compare.txt`

- [ ] **Step 1: Run Docker full benchmark**

Run:

```powershell
.\scripts\run-bench-docker.ps1 -Repeats 20 -Warmup 2 -NoBuild
```

Expected: `benchmark-results/rust.csv` exists.

- [ ] **Step 2: Compare against baseline**

Run:

```powershell
py scripts\parse_bench.py --original benchmark-results\baseline-harness-v1\rust.csv --optimized benchmark-results\rust.csv > benchmark-results\cz-docker-compare.txt
```

Expected: CZ rows and `macro_h_rz_cx` rows are present.

- [ ] **Step 3: Evaluate criteria**

Accept if:

```text
CZ 16/20 targeted rows improve >=20%
macro_h_rz_cx confirmed regression <=5%
```

If macro 12q regresses but 16/20 do not, treat 12q as noise unless multi-round confirms broad regression.

---

## Notes

- Do not touch `apply_swap`, `apply_cx`, or `apply_matrix2`.
- Do not change benchmark `amplitude_updates`; it represents effective updated amplitudes, not visited indices.
- Do not create `CONTEXT.md` or ADR for this small reversible optimization.
