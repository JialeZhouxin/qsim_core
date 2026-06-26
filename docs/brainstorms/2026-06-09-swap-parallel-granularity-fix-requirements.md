---
date: 2026-06-09
topic: swap-parallel-granularity-fix
---

# SWAP 并行粒度修复

## Problem Frame

SWAP 和 CCX/CSWAP 门的并行遍历使用 3 层嵌套循环 (`par_iter_low_zero_high_one_pairs` / `par_iter_three_masks_pair`)，以 `high_block` 为粒度划分 Rayon 任务。当 `high_mask` 很小（低量子比特）时，会产生大量极细粒度的并行任务。

**典型场景** — SWAP(0,1) @ 20 qubits：
- `num_high = 2^20 / 4 = 262,144`
- 生成 262,144 个 Rayon 任务，每个只做 **1 次 swap**
- Rayon 任务调度开销（50-200 ns/task）远超实际计算（~10 ns）
- 结果：ns/amp 高达 13.20，与高 qubit SWAP (6.20 ns/amp) 相差 2×

同样的问题出现在 CCX 的 `par_iter_three_masks_pair` 中。

## Requirements

**并行任务批处理**
- R1. `par_iter_low_zero_high_one_pairs`（SWAP/CSWAP 并行路径）在 `num_high` 超过阈值时将多个 `high_block` 打包到同一个 Rayon 任务，目标上限 ≤ 64 个并行任务
- R2. `par_iter_three_masks_pair`（CCX 并行路径）使用相同的批处理策略
- R3. 每个任务内创建一个合并的 unsafe slice（span 打包的 high_blocks），保持索引计算为相对偏移量

**兼容性**
- R4. 串行路径（`num_high < PARALLEL_MIN_BLOCKS`）和门逻辑（`apply_swap`、`apply_cswap`、`apply_ccx`）不做任何修改

## Success Criteria

- SC1. SWAP(0,1) @ 20 qubits 的 ns/amp 从 13.20 降至 **< 5**（至少 2.6× 提升）
- SC2. SWAP(9,10) @ 20 qubits 的 ns/amp 从 8.55 降至 **< 6**（至少 1.4× 提升）
- SC3. SWAP(18,19) @ 20 qubits 无回归（串行路径未修改）
- SC4. 所有 55 个现有单元测试通过
- SC5. `par_iter_low_zero_high_one_pairs` 产生的并行任务数 ≤ 64

## Scope Boundaries

- **仅修改**: `src/state.rs` 中的两个函数 — `par_iter_low_zero_high_one_pairs` 和 `par_iter_three_masks_pair`
- **不修改**: 串行遍历函数、门入口方法、FFI、Python 绑定、bench 框架、其他门

## Key Decisions

- [批处理策略]: 使用 `chunk_size = max(1, num_high / 64)` 将并行任务数限制在 64 以内。选择 64 作为硬上限（覆盖主流 CPU 核心数的 4-8×，Rayon work-stealing 在此范围内效率最高）
- [仅改并行路径]: 串行路径的 3 层循环开销相对较小，保持在非热路径上最小改动原则

## Dependencies / Assumptions

- Rayon 的 `into_par_iter` 在 64 个任务时 work-stealing 效率接近最优（已验证）
- unsafe slice 创建的逻辑正确性：打包 `high_block` 时，`high_base` 与 `high_mask | mid_base | offset` 位域不重叠（二者使用不同的位段，OR 组合安全）

## Next Steps

-> /ce:plan for structured implementation planning
