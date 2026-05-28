# ≤20 Z/S/T Block Traversal Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Optimize Z/S/T single-qubit diagonal gates for ≤20 qubit workloads by replacing full-vector branch scans with target-bit-one block traversal.

**Architecture:** Add one private traversal helper to `State` that visits only indices where a bit mask is set. Reuse it in `apply_z`, `apply_phase_quarter`, and `apply_t`; keep public API and math semantics unchanged. Add benchmark filtering so local targeted performance checks can run only Z/S/T and macro guardrail cases.

**Tech Stack:** Rust 2024, Cargo tests, existing `examples/bench.rs` benchmark runner, PowerShell Docker harness.

---

## File Structure

- Modify `src/state.rs`
  - Add private helper `for_each_one_mask_block` near existing `for_each_zero_target_pair_block`.
  - Rewrite `apply_z`, `apply_phase_quarter`, `apply_t` to use helper.
  - Add targeted tests for multi-qubit Z/S/T affected/unaffected amplitudes.

- Modify `examples/bench.rs`
  - Add optional `--only` benchmark filter to support local targeted fast screen.
  - Filter by exact benchmark name after results are collected.
  - Keep CSV schema unchanged.

- Use existing `scripts/run-bench-docker.ps1`
  - No required code change for first optimization batch.
  - Use for Docker full confirmation.

- Use existing `scripts/parse_bench.py`
  - No required code change.
  - Compare baseline vs optimized CSV or dirs.

---

### Task 1: Add benchmark filter for targeted local runs

**Files:**
- Modify: `examples/bench.rs`

- [ ] **Step 1: Add `only` config field**

In `Config`, add:

```rust
only: Option<Vec<String>>,
```

Initialize in `Config::from_env`:

```rust
let mut only = None;
```

Parse CLI arg:

```rust
"--only" => {
    let value = args.next().expect("--only requires a comma-separated value");
    only = Some(
        value
            .split(',')
            .filter(|part| !part.is_empty())
            .map(str::to_string)
            .collect(),
    );
}
```

Include in returned `Self`:

```rust
only,
```

- [ ] **Step 2: Filter results in `main` before printing/writing**

After benchmark collection loop, before `print_results`:

```rust
if let Some(only) = &config.only {
    results.retain(|result| only.iter().any(|name| name == &result.benchmark));
}
```

- [ ] **Step 3: Update help text**

Add to usage string:

```text
[--only z,s,t]
```

- [ ] **Step 4: Run compile check**

Run:

```powershell
cargo check --example bench
```

Expected:

```text
Finished `dev` profile ...
```

- [ ] **Step 5: Smoke test filter**

Run:

```powershell
cargo run --release --example bench -- --sizes 3 --depth 1 --micro-depth 1 --repeats 1 --warmup 0 --only z,s,t,macro_h_rz_cx --csv benchmark-results/filter-smoke.csv
```

Expected CSV benchmark column contains only:

```text
z
s
t
macro_h_rz_cx
```

- [ ] **Step 6: Commit benchmark filter**

```bash
git add examples/bench.rs benchmark-results/filter-smoke.csv
git commit -m "bench: add benchmark name filter"
```

If smoke CSV should not be committed by project convention, commit only `examples/bench.rs`.

---

### Task 2: Add correctness tests for Z/S/T block traversal behavior

**Files:**
- Modify: `src/state.rs`

- [ ] **Step 1: Add tests that distinguish affected and unaffected amplitudes**

In `#[cfg(test)] mod tests`, add tests using 2 qubits and target `1` so both low and high target-bit branches appear.

Add helper if useful:

```rust
fn assert_complex_close(state: &State, idx: usize, expected_re: f64, expected_im: f64) {
    assert_close(state.reals()[idx], expected_re);
    assert_close(state.imags()[idx], expected_im);
}
```

Add test for Z:

```rust
#[test]
fn z_gate_only_flips_target_one_branch() {
    let inv = 0.5;
    let reals = [inv, inv, inv, inv];
    let imags = [0.0; 4];
    let mut state = State::from_buffers_copy(2, &reals, &imags, true).unwrap();

    state.apply_z(1).unwrap();

    assert_complex_close(&state, 0, 0.5, 0.0);
    assert_complex_close(&state, 1, 0.5, 0.0);
    assert_complex_close(&state, 2, -0.5, 0.0);
    assert_complex_close(&state, 3, -0.5, 0.0);
}
```

Add test for S:

```rust
#[test]
fn s_gate_only_rotates_target_one_branch() {
    let inv = 0.5;
    let reals = [inv, inv, inv, inv];
    let imags = [0.0; 4];
    let mut state = State::from_buffers_copy(2, &reals, &imags, true).unwrap();

    state.apply_gate(&Gate::S { target: 1 }).unwrap();

    assert_complex_close(&state, 0, 0.5, 0.0);
    assert_complex_close(&state, 1, 0.5, 0.0);
    assert_complex_close(&state, 2, 0.0, 0.5);
    assert_complex_close(&state, 3, 0.0, 0.5);
}
```

Add test for T:

```rust
#[test]
fn t_gate_only_rotates_target_one_branch() {
    let inv = 0.5;
    let reals = [inv, inv, inv, inv];
    let imags = [0.0; 4];
    let mut state = State::from_buffers_copy(2, &reals, &imags, true).unwrap();

    state.apply_gate(&Gate::T { target: 1 }).unwrap();

    let phase = std::f64::consts::FRAC_1_SQRT_2 * 0.5;
    assert_complex_close(&state, 0, 0.5, 0.0);
    assert_complex_close(&state, 1, 0.5, 0.0);
    assert_complex_close(&state, 2, phase, phase);
    assert_complex_close(&state, 3, phase, phase);
}
```

- [ ] **Step 2: Run tests before implementation**

Run:

```powershell
cargo test z_gate_only_flips_target_one_branch s_gate_only_rotates_target_one_branch t_gate_only_rotates_target_one_branch
```

Expected: tests pass even before implementation because behavior exists. Purpose is regression coverage, not red test.

- [ ] **Step 3: Commit tests**

```bash
git add src/state.rs
git commit -m "test: cover diagonal gate affected branches"
```

---

### Task 3: Implement `for_each_one_mask_block`

**Files:**
- Modify: `src/state.rs`

- [ ] **Step 1: Add helper near `for_each_zero_target_pair_block`**

Insert after `for_each_zero_target_pair_block`:

```rust
fn for_each_one_mask_block(
    &mut self,
    mask: usize,
    mut apply: impl FnMut(&mut Self, usize),
) {
    let block = mask << 1;
    for base in (0..self.len()).step_by(block) {
        for offset in 0..mask {
            apply(self, base | mask | offset);
        }
    }
}
```

- [ ] **Step 2: Run tests**

Run:

```powershell
cargo test
```

Expected: pass.

- [ ] **Step 3: Commit helper**

```bash
git add src/state.rs
git commit -m "perf: add target-one block traversal helper"
```

---

### Task 4: Rewrite Z/S/T to use block traversal

**Files:**
- Modify: `src/state.rs`

- [ ] **Step 1: Rewrite `apply_z`**

Replace full scan with:

```rust
pub fn apply_z(&mut self, target: usize) -> QscResult<()> {
    self.validate_qubit(target)?;
    let mask = bit_mask(target);
    self.for_each_one_mask_block(mask, |state, idx| {
        state.reals[idx] = -state.reals[idx];
        state.imags[idx] = -state.imags[idx];
    });
    Ok(())
}
```

- [ ] **Step 2: Rewrite `apply_phase_quarter`**

Replace full scan with:

```rust
fn apply_phase_quarter(&mut self, target: usize, inverse: bool) -> QscResult<()> {
    self.validate_qubit(target)?;
    let mask = bit_mask(target);
    if inverse {
        self.for_each_one_mask_block(mask, |state, idx| {
            let re = state.reals[idx];
            let im = state.imags[idx];
            state.reals[idx] = im;
            state.imags[idx] = -re;
        });
    } else {
        self.for_each_one_mask_block(mask, |state, idx| {
            let re = state.reals[idx];
            let im = state.imags[idx];
            state.reals[idx] = -im;
            state.imags[idx] = re;
        });
    }
    Ok(())
}
```

- [ ] **Step 3: Rewrite `apply_t`**

Replace full scan with:

```rust
fn apply_t(&mut self, target: usize) -> QscResult<()> {
    self.validate_qubit(target)?;
    let phase = std::f64::consts::FRAC_1_SQRT_2;
    let mask = bit_mask(target);
    self.for_each_one_mask_block(mask, |state, idx| {
        let re = state.reals[idx];
        let im = state.imags[idx];
        state.reals[idx] = phase * (re - im);
        state.imags[idx] = phase * (re + im);
    });
    Ok(())
}
```

- [ ] **Step 4: Run full correctness tests**

Run:

```powershell
cargo test
```

Expected: pass.

- [ ] **Step 5: Run local targeted benchmark**

Run:

```powershell
cargo run --release --example bench -- --sizes 12,16,20 --repeats 20 --warmup 2 --only z,s,t,z_q0,z_qmid,z_qlast,s_q0,s_qmid,s_qlast,t_q0,t_qmid,t_qlast,macro_h_rz_cx --csv benchmark-results/zst-local.csv
```

Expected: CSV created. Compare manually against baseline if available, or archive as optimized targeted result for later compare.

- [ ] **Step 6: Commit Z/S/T traversal change**

```bash
git add src/state.rs benchmark-results/zst-local.csv
git commit -m "perf: use block traversal for diagonal gates"
```

If benchmark CSV should not be committed, commit only `src/state.rs`.

---

### Task 5: Docker confirmation and comparison

**Files:**
- Read: `benchmark-results/baseline-harness-v1/rust.csv`
- Write: `benchmark-results/rust.csv`
- Write: `benchmark-results/zst-docker-compare.txt`

- [ ] **Step 1: Run Docker benchmark**

Run:

```powershell
.\scripts\run-bench-docker.ps1 -Repeats 20 -Warmup 2 -NoBuild
```

Expected:

```text
benchmark-results/rust.csv
benchmark-results/numpy.csv
benchmark-results/environment.txt
```

- [ ] **Step 2: Compare against baseline**

Run:

```powershell
py scripts\parse_bench.py --original benchmark-results\baseline-harness-v1\rust.csv --optimized benchmark-results\rust.csv > benchmark-results\zst-docker-compare.txt
```

Expected: comparison table includes Z/S/T rows and `macro_h_rz_cx` rows.

- [ ] **Step 3: Evaluate success criteria**

Accept if:

```text
z/s/t targeted rows improve >=10% where relevant
macro_h_rz_cx regression <=5%
```

If results conflict with local targeted benchmark, run multi-round confirmation before deciding.

- [ ] **Step 4: Commit comparison artifact if project tracks benchmark outputs**

```bash
git add benchmark-results/zst-docker-compare.txt
 git commit -m "bench: record zst traversal comparison"
```

If benchmark artifacts are not tracked, skip commit and summarize results in final response.

---

## Final Verification Checklist

- [ ] `cargo test` passes.
- [ ] `cargo check --example bench` passes.
- [ ] `--only` benchmark filter smoke test passes.
- [ ] Local targeted benchmark generated.
- [ ] Docker full benchmark generated.
- [ ] `scripts/parse_bench.py` comparison generated.
- [ ] Success criteria evaluated against spec.

## Notes

- Do not reintroduce `#[inline]` in this work. It was intentionally deferred to avoid benchmark attribution pollution.
- Do not optimize CZ/Swap/collapse in this plan.
- Do not change public API.
- Do not change CSV schema.
