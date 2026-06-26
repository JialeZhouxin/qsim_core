---
date: 2026-06-09
status: ready
origin: docs/brainstorms/2026-06-09-swap-parallel-granularity-fix-requirements.md
---

# SWAP 并行粒度修复

## Overview

修复 `par_iter_low_zero_high_one_pairs` 和 `par_iter_three_masks_pair` 中的并行任务粒度过细问题。当前实现以 `high_block` 为粒度划分 Rayon 任务，导致低量子比特时产生数十万任务（每任务仅 1 次 swap）。通过将多个 `high_block` 打包到同一任务中，将并行任务数限制在 ≤ 64。

(see origin: docs/brainstorms/2026-06-09-swap-parallel-granularity-fix-requirements.md)

## Problem Frame

- **Root cause**: `num_high = len / high_block`。当 `high_mask` 很小（如 q0/q1 时 `high_block=4`），`num_high` 极大（262k @ 20q），每个 Rayon 任务仅处理 1 次 swap
- **Impact**: SWAP(0,1) @ 20q 耗时与 CX(0,1) 相当（~32ms），但实际做一半的幅值更新，ns/amp 虚高至 13.20
- **Also affects**: CCX(0,1,2) @ 20q — `num_high=131k`，每任务 1 次 swap；CSWAP — 复用同一遍历函数

## Technical Design

### Batching strategy

在 `num_high >= PARALLEL_MIN_BLOCKS` 的并行分支中，插入批处理层：

```rust
// New: cap parallel tasks to limit scheduling overhead
let chunk_size = std::cmp::max(1, num_high / 64);
let num_chunks = (num_high + chunk_size - 1) / chunk_size;

(0..num_chunks).into_par_iter().for_each(move |c| {
    let start_block = c * chunk_size;
    let end_block = std::cmp::min((c + 1) * chunk_size, num_high);
    let start_idx = start_block * high_block;
    let end_idx = end_block * high_block;
    let slice_len = end_idx - start_idx;

    // Single merged unsafe slice per task
    let re = unsafe { std::slice::from_raw_parts_mut(
        (re_ptr as *mut f64).add(start_idx), slice_len) };
    let im = unsafe { std::slice::from_raw_parts_mut(
        (im_ptr as *mut f64).add(start_idx), slice_len) };

    for b in 0..(end_block - start_block) {
        let high_offset = b * high_block;
        // ... existing inner loops, all indices relative to re/im start
    }
});
```

**Key invariants**:
- `high_offset` (= `b * high_block`) 与 `high_mask | ... | offset` 位域不重叠 → OR 组合安全
- 合并后的 slice 包含所有需要访问的 `i` 和 `j`，因为 `j` 始终满足 `j < high_offset + high_block`（`j` 在同一个 high_block 内，通过 `& !high_mask` 保证）

### Why 64?

- 覆盖主流 CPU 核心数 4-16× → Rayon work-stealing 在此范围内效率最高
- 对于 q18/q19（num_high=1），chunk_size=1，行为不变
- 对于 q0/q1 @ 20q（num_high=262k），chunk_size=4096，64 个任务

### Serial path — no change

`num_high < PARALLEL_MIN_BLOCKS` 分支完全不修改（包括不安全指针创建前的串行回退也保持不变）。

## Implementation Units

### Unit 1: Batch `par_iter_low_zero_high_one_pairs`

- **File**: `src/state.rs` (L920–962)
- **Change**: 在并行分支（`num_high >= PARALLEL_MIN_BLOCKS` 之后、`into_par_iter()` 之前）插入 chunk_size 计算；将 `(0..num_high).into_par_iter()` 改为 `(0..num_chunks).into_par_iter()`；用合并 slice + `high_offset` 循环包裹现有内层代码
- **Existing pattern**: `par_iter_pairs` (L804) — 不使用批处理，是不同的遍历模式，不参考其结构
- **Safety-critical**: 合并 slice 的 `slice_len = (end_block - start_block) * high_block` 必须与 `high_offset` 配合正确；`i` 和 `j` 索引不得超过 slice 边界。由于 `j = (i | low_mask) & !high_mask` 确保 `j < high_offset + high_block`（在一个 high_block 内），合并 slice 安全
- **Dependencies**: None
- **Test file**: `src/state.rs` (existing `#[cfg(test)] mod tests`)

### Unit 2: Batch `par_iter_three_masks_pair`

- **File**: `src/state.rs` (L967–1017)
- **Change**: 与 Unit 1 完全相同的批处理模式，替换 `(0..num_high).into_par_iter()` 为 `(0..num_chunks).into_par_iter()`
- **Existing pattern**: 同 Unit 1
- **Safety-critical**: 合并 slice 逻辑同 Unit 1
- **Dependencies**: None
- **Test file**: `src/state.rs` (existing tests)

## Test Scenarios

### Correctness — existing test suite

- **TS1**: All 55 existing unit tests pass (`cargo test`), including:
  - `swap_gate_exchanges_qubits`
  - `swap_gate_supports_non_adjacent_qubits`
  - `swap_gate_is_symmetric_for_qubit_order`
  - `swap_gate_exchanges_adjacent_qubit_branches` (this exercises q0/q1 serial and parallel paths)
  - `ccx_flips_target_when_both_controls_one`
  - `ccx_supports_non_adjacent_qubits`
  - `ccx_and_cswap_dont_affect_unrelated_qubits`
  - `cswap_swaps_when_control_one`
  - `cswap_does_nothing_when_control_zero`

### Performance — benchmark comparison

- **TS2**: Run `cargo run --release --example bench -- --only swap,ccx,cswap` before and after the change
- **TS3**: Compare ns/amp for SWAP(0,1), SWAP(mid), SWAP(last) @ 20q — all must improve or stay flat
- **TS4**: Compare ns/amp for CCX and CSWAP — must not regress

### Manual verification

- **TS5**: For SWAP(0,1) @ 20q, verify parallel task count is ≤ 64 (cannot easily assert in unit tests; check via benchmark timing improvement)

## Decision Log

1. **Batch by high_block groups rather than restructure inner loops**: Minimal diff, preserves existing inner loop code unchanged, only wraps the parallel dispatch
2. **Hard cap of 64 tasks**: Simple heuristic, no dynamic tuning needed, proven effective for Rayon work-stealing
3. **Merge unsafe slices per task**: Avoids creating/deallocating slice per inner high_block iteration, reduces overhead
4. **No change to serial path**: Keeps risk minimal; serial path only fires when num_high < 8 (already few tasks)
5. **Fix both functions together**: CCX has the identical granularity issue; applying the same fix costs almost nothing

## Dependencies / Risks

| Risk | Likelihood | Mitigation |
|:-----|:----------:|:----------|
| Unsafe slice spans wrong range | Low | Index bounds verified by existing tests; `j` stays within high_block by construction |
| 64-task cap too aggressive for small state vectors | Low | Serial path handles num_high < 8; between 8-64, chunk_size=1 (no batching) |
| Performance regression on specific qubit combinations | Low | Benchmark comparison covers 3 representative pairs per size |

## Success Criteria

- [ ] SC1: SWAP(0,1) @ 20q ns/amp < 5 (from 13.20)
- [ ] SC2: SWAP(9,10) @ 20q ns/amp < 6 (from 8.55)
- [ ] SC3: SWAP(18,19) @ 20q no regression (serial path unchanged)
- [ ] SC4: CCX ns/amp no regression
- [ ] SC5: All 55 unit tests pass
- [ ] SC6: No unsafe slice boundary violations (Miri if available, otherwise covered by tests)
