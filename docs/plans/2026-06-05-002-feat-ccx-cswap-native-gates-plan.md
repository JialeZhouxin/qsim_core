---
title: feat: 原生实现 CCX (Toffoli) 和 CSWAP (Fredkin) 门
type: feat
status: completed
date: 2026-06-05
origin: docs/brainstorms/2026-06-05-ccx-cswap-native-gates-requirements.md
---

# feat: 原生实现 CCX (Toffoli) 和 CSWAP (Fredkin) 门

## Overview

为 `qsim_core` 添加最常用的两个 3 量子比特门：
- **CCX (Toffoli)**：两个控制位为 1 时翻转目标位
- **CSWAP (Fredkin)**：控制位为 1 时交换两个目标位

实现方式遵循现有 2Q 门模式：专用 3-bit 遍历器 + 串行/并行双路径。CCX 需要新的 3-mask 配对遍历器；CSWAP 复用现有 SWAP 遍历器 + control 条件检查。

## Problem Frame

当前 `Gate` 枚举只有 1Q 和 2Q 门，3Q 门只能用 `Matrix2`（16 个复数的 4×4 矩阵）模拟，用户需要手动构造 8×8 矩阵或组合多个门。原生实现直接用 3-qubit 块遍历状态向量，与现有 CX/CZ/SWAP 架构一致。

## Requirements Trace

（参见 origin 文档 R1-R14）

- R1. `Gate` 枚举新增 `CCX` / `CSWAP` 变体
- R2. `State` 提供 `apply_ccx` / `apply_cswap` 公有方法
- R3. 串行 + 并行（Rayon）双路径，并行门槛与 CZ/SWAP 一致（`num_qubits >= 18 && num_high >= PARALLEL_MIN_BLOCKS`）
- R4-R8. CCX / CSWAP 语义和遍历模式
- R9-R12. 对外接口（`apply_gate` 调度、FFI、C头、Python）
- R13. 单元测试覆盖正确性
- R14. 基准测试

## Scope Boundaries

- 不实现其他 3Q 门（CCZ、CCY 等）
- 不重构现有 `for_each_*` / `par_iter_*` 基础设施 — 新增遍历器叠加在现有模式上
- 不实现通用 `Matrix3`（任意 3Q 酉矩阵）

## Context & Research

### Relevant Code and Patterns

| 已有模式 | 文件位置 | 新实现可参考 |
|----------|---------|------------|
| CX 的 `for_each_zero_target_pair_block` + control_mask 检查 | `src/state.rs:318-336` | CSWAP 复用 SWAP 迭代 + ctrl 检查 |
| CZ 的 `for_each_both_masks_block` | `src/state.rs:338-355` + `src/state.rs:625-646` | CCX 的 3-mask 遍历器构建基础 |
| SWAP 的 `for_each_low_zero_high_one_pair_block` | `src/state.rs:354-371` + `src/state.rs:648-671` | CSWAP 直接复用此迭代器 |
| `par_iter_both_masks` 并行模式 | `src/state.rs:776-815` | CCX 并行遍历器模板 |
| `par_iter_low_zero_high_one_pairs` 并行模式 | `src/state.rs:819-861` | CSWAP 并行遍历器模板 |
| FFI 双参导出（CX/CZ） | `src/ffi.rs:149-157` | CCX/CSWAP 三参 FFI |
| Python 双参工厂（cx/cz） | `python/qsim_core/core.py:187-205` | 三参工厂方法 |
| 基准测试模板（bench_2q_gate） | `examples/bench.rs:418-452` | 3Q 基准（bench_3q_gate） |

### Key Technical Design: CCX 遍历器

CCX 需要新的 `for_each_three_masks_pair_block` 和 `par_iter_three_masks_pair`。核心逻辑（4 层嵌套循环）：

```
对 masks (ctrl_a, ctrl_b, target) 按值排序为 [low, mid, high]
low_block = low << 1, mid_block = mid << 1, high_block = high << 1

for hb in (0..state_len).step_by(high_block):
  for mb in (0..high).step_by(mid_block):
    for lb in (0..mid).step_by(low_block):
      for offset in 0..low:
        both_one = hb | high | mb | mid | lb | low | offset
        // all 3 bits = 1 (ctrl_a=1, ctrl_b=1, target=1)
        zero_target = both_one ^ target_mask  // target=0, controls still=1
        apply(state, zero_target, both_one)   // swap amplitudes
```

对于 CCX（X 门），在配对上的操作为 **交换幅值**（`state.swap_amplitudes(i, j)`）。

### Key Technical Design: CSWAP 遍历

CSWAP 复用现有的 `for_each_low_zero_high_one_pair_block` + `par_iter_low_zero_high_one_pairs`，在闭包内增加 `if i & ctrl_mask != 0` 检查。这与 CX 的策略完全一致（CX 在 target pair 闭包内检查 control_mask）。

```
for_each_low_zero_high_one_pair_block(a_mask, b_mask, |state, i, j| {
    if i & ctrl_mask != 0 {  // control=1
        state.swap_amplitudes(i, j);  // swap |a=0,b=1⟩ ↔ |a=1,b=0⟩
    }
});
```

## Implementation Units

### Dependency Graph

```mermaid
flowchart TD
    U1[Unit 1: Gate 枚举 + 验证器] --> U2[Unit 2: 3-mask 遍历器]
    U1 --> U3[Unit 3: apply_ccx/apply_cswap]
    U2 --> U3
    U3 --> U4[Unit 4: apply_gate + FFI + C头 + Python]
    U4 --> U5[Unit 5: 单元测试]
    U5 --> U6[Unit 6: 基准测试]
```

---

- [x] **Unit 1: Gate 枚举 + 三参数验证器**

**Goal:** 新增 `Gate::CCX` 和 `Gate::CSWAP` 变体；添加 `validate_distinct_three_qubits` 验证器

**Requirements:** R1

**Dependencies:** None

**Files:**
- Modify: `src/gate.rs` — 枚举新增两个变体
- Modify: `src/state.rs` — 新增 `validate_distinct_three_qubits` 方法

**Approach:**
- `CCX { control_a: usize, control_b: usize, target: usize }` — 双控制 + 目标
- `CSWAP { control: usize, a: usize, b: usize }` — 单控制 + 两交换位
- 验证器 `validate_distinct_three_qubits(&self, a, b, c)` 依次验证 `validate_qubit` 然后检查 `a != b`, `a != c`, `b != c`

**Patterns to follow:**
- 已有 `CX` / `CZ` / `CY` 变体（`src/gate.rs:59-73`）
- 已有 `validate_distinct_qubits`（`src/state.rs:685-692`）

**Verification:**
- `cargo check` 编译通过

---

- [x] **Unit 2: 3-mask 配对遍历器（串行 + 并行）**

**Goal:** 为 CCX 创建 `for_each_three_masks_pair_block` 和 `par_iter_three_masks_pair`

**Requirements:** R3, R6

**Dependencies:** Unit 1

**Files:**
- Modify: `src/state.rs` — 在现有 `for_each_*` 块（约 625 行附近）后新增两个函数

**Approach:**
- **串行 `for_each_three_masks_pair_block(&mut self, mask_a, mask_b, mask_t, apply)`**：
  - 按值排序 mask_a, mask_b, mask_t → [low, mid, high]
  - 4 层嵌套：`high_base` → `mid_base` → `low_base` → `offset`
  - 产出 `(i, i ^ mask_t)` 其中所有 3 位均为 1
- **并行 `par_iter_three_masks_pair(reals, imags, mask_a, mask_b, mask_t, map_pair)`**：
  - 仿照 `par_iter_both_masks`（`src/state.rs:776-815`）：先排序 3 个 mask
  - 在最外层 `high_base` 上 Rayon 并行化
  - 对 `num_high < PARALLEL_MIN_BLOCKS` 的情况回退串行路径
  - 注意掩码排序后，`mask_t` 在闭包内外已知，通过 `target_mask` 参数传入

**Patterns to follow:**
- `for_each_both_masks_block` 的 3 层循环模式（`src/state.rs:625-646`）
- `par_iter_both_masks` 的分块+Rayon模式（`src/state.rs:776-815`）

**Verification:**
- 函数存在且编译通过
- 串行回退路径正确（通过小 qubit 数覆盖）

---

- [x] **Unit 3: `apply_ccx` 和 `apply_cswap` 方法**

**Goal:** 实现两个公有方法，含串行和并行分支

**Requirements:** R2, R3, R4, R5, R6, R7, R8

**Dependencies:** Unit 2

**Files:**
- Modify: `src/state.rs` — 在 `apply_swap` 后（约 371 行）添加新方法

**Approach:**

**`apply_ccx(&mut self, control_a, control_b, target) → QscResult<()>`：**
1. `validate_distinct_three_qubits(control_a, control_b, target)?`
2. 计算 `mask_a, mask_b, mask_t`
3. 并行路径（当 `num_qubits >= 18 && num_high >= PARALLEL_MIN_BLOCKS`）：
   - 调用 `Self::par_iter_three_masks_pair(reals, imags, mask_a, mask_b, mask_t, |re, im, i, j| { re.swap(i, j); im.swap(i, j); })`
4. 串行路径：
   - 调用 `self.for_each_three_masks_pair_block(mask_a, mask_b, mask_t, |state, i, j| { state.swap_amplitudes(i, j); })`

**`apply_cswap(&mut self, control, a, b) → QscResult<()>`：**
1. `validate_distinct_three_qubits(control, a, b)?`
2. 计算 `ctrl_mask`, `a_mask`, `b_mask`（排序 a,b 为 low/high）
3. 并行路径：
   - 调用 `Self::par_iter_low_zero_high_one_pairs(reals, imags, low_mask, high_mask, |re, im, i, j| { if i & ctrl_mask != 0 { re.swap(i, j); im.swap(i, j); } })`
4. 串行路径：
   - 调用 `self.for_each_low_zero_high_one_pair_block(a_mask, b_mask, |state, i, j| { if i & ctrl_mask != 0 { state.swap_amplitudes(i, j); } })`

**Patterns to follow:**
- `apply_cx` / `apply_cz` 的完整方法结构（`src/state.rs:318-355`）
- CCX 的 `for_each_three_masks_pair_block` + `.swap_amplitudes()` → CX 模式
- CSWAP 的 `for_each_low_zero_high_one_pair_block` + ctrl 检查 → CX 条件检查模式

**Test scenarios:**
- CCX happy: `|000⟩ → X(0) → X(1) → |110⟩ → CCX(0,1,2)` → 验证 target 翻转，即 `|111⟩`
- CCX edge: `|100⟩` 仅一个 control=1 → 无变化
- CCX edge: control_a > control_b > target 等各种排列
- CCX error: 重复 qubit → 报错
- CSWAP happy: `|100⟩ → CSWAP(0,1,2)` → qubit 1 和 2 交换 → `|100⟩` 无变化（因为 qubit 1 和 2 都是 0）。需设 `| 101⟩` 测试
- CSWAP happy: `|101⟩ → CSWAP(0,1,2)` → qubit 1=0, qubit 2=1 交换 → `|110⟩`
- CSWAP edge: control=0 → 无变化
- CSWAP error: 重复 qubit → 报错

**Verification:**
- 每个测试确切的幅值断言
- 串/并行路径均覆盖（2-3 qubits 测试串行，18+ qubits 核验并行不崩溃）

---

- [x] **Unit 4: `apply_gate` 调度 + FFI + C 头 + Python 绑定**

**Goal:** 将新门接入各外部接口层

**Requirements:** R9, R10, R11, R12

**Dependencies:** Unit 3

**Files:**
- Modify: `src/state.rs` — `apply_gate` match 新增两个 arm
- Modify: `src/ffi.rs` — 新增 `qsc_apply_ccx` / `qsc_apply_cswap`
- Modify: `include/qsim_core.h` — 声明新函数
- Modify: `python/qsim_core/core.py` — 工厂 + 路由

**Approach:**

**`apply_gate` 新增：**
```rust
Gate::CCX { control_a, control_b, target } => self.apply_ccx(*control_a, *control_b, *target),
Gate::CSWAP { control, a, b } => self.apply_cswap(*control, *a, *b),
```

**FFI（三参数模式）：**
```rust
#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_ccx(state: *mut QscState, ctrl_a: usize, ctrl_b: usize, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_ccx(ctrl_a, ctrl_b, target))
}
// qsc_apply_cswap 同理
```

**C 头：**
```c
QSIM_API int qsc_apply_ccx(QscState *state, size_t control_a, size_t control_b, size_t target);
QSIM_API int qsc_apply_cswap(QscState *state, size_t control, size_t a, size_t b);
```

**Python：**
- `Gate.ccx(control_a, control_b, target)` / `Gate.cswap(control, a, b)` 工厂方法
- `State.apply_gate` 中新增 `"ccx"` / `"cswap"` 路由（三参组）

**Patterns to follow:**
- FFI: 现有 `qsc_apply_cx` / `qsc_apply_cz` 模式（`src/ffi.rs:149-157`）
- Python: `Gate.cx()`（`core.py:187-190`）

**Verification:**
- `cargo build` 编译成功
- `cargo test` 无回归

---

- [x] **Unit 5: 单元测试**

**Goal:** 为 CCX 和 CSWAP 添加完整单元测试

**Requirements:** R13

**Dependencies:** Unit 4

**Files:**
- Modify: `src/state.rs` — 在 `mod tests` 中添加新测试（约 80 行）

**Approach:**

| 测试函数 | 测试内容 |
|----------|---------|
| `ccx_flips_target_when_both_controls_one` | `|000⟩→X(0)→X(1)→`110⟩ → CCX(0,1,2) → `|111⟩` |
| `ccx_supports_all_qubit_orderings` | 测试 control_a>target, control_b<control_a 等排列 |
| `ccx_does_nothing_when_only_one_control_one` | 仅一个 control=1 → 无变化 |
| `ccx_does_nothing_when_no_controls_one` | 全 0 → 无变化 |
| `ccx_rejects_duplicate_qubits` | 传递重复 qubit → 报错 |
| `cswap_swaps_when_control_one` | `|101⟩ → CSWAP(0,1,2) → |110⟩` |
| `cswap_supports_non_adjacent_qubits` | 3 qubits + 1 extra qubit，非相邻 |
| `cswap_does_nothing_when_control_zero` | control=0 → 无变化 |
| `cswap_rejects_duplicate_qubits` | 重复 qubit → 报错 |

**Patterns to follow:**
- 现有 CX/SWAP 测试的断言模式（`src/state.rs:852-865`、`src/state.rs:1071-1080`）
- 使用 `assert_complex_close` / `assert_close` 辅助函数

**Verification:**
- `cargo test` 新增测试全部通过

---

- [x] **Unit 6: 基准测试**

**Goal:** 为 CCX 和 CSWAP 添加微基准测试并运行

**Requirements:** R14

**Dependencies:** Unit 4

**Files:**
- Modify: `examples/bench.rs` — 新增 CCX/CSWAP 条目
- Run: 执行基准测试

**Approach:**

**新增基准函数 `bench_3q_gate`**（仿照 `bench_2q_gate` 但 3 个 qubit 参数）：
- 深度循环中遍历 `for ctrl_a in 0..(num_qubits-2)`，`ctrl_b = ctrl_a+1`，`target = ctrl_b+1`（相邻 triplet）
- 幅值更新量：CCX = `state_len / 4`（每次作用 2 个幅值/对 × N/8 对 = N/4），CSWAP 同

**在 `run_micro_benchmarks` 中添加：**
```rust
bench_3q_gate("ccx", num_qubits, depth, repeats, warmup, |state, a, b, t| {
    state.apply_ccx(a, b, t)
}),
bench_3q_gate("cswap", num_qubits, depth, repeats, warmup, |state, ctrl, a, b| {
    state.apply_cswap(ctrl, a, b)
}),
```

**运行命令：**
```bash
cargo run --release --example bench -- --sizes 12,16,20 --only ccx,cswap
```

**Verification:**
- `cargo run --release --example bench` 输出中可见 CCX/CSWAP 数据
- 性能合理：CCX 吞吐量 ≈ CX 的 2/3（遍历 1/4 vs 1/2 空间，但配对交换更简单）

## System-Wide Impact

- **API surface:** `Gate` 枚举新增两个 3-参数变体。`apply_gate` 调度器新增 match arm。其余 match `Gate` 的代码（FFI、examples）均不直接 match 枚举，无影响。
- **FFI 签名变化：** 首次引入三参数函数。C ABI 兼容（3 个 `size_t` 参数无问题）。
- **Python 绑定：** 需要在 `apply_gate` 中新增一个三参数路由组。

## Risks & Dependencies

| Risk | Mitigation |
|------|------------|
| 3-mask 遍历器中 mask 排序或索引计算错误 | 通过单元测试验证各种 qubit 排序，手动推导确认 |
| CSWAP 的 `for_each_low_zero_high_one_pair_block` + ctrl 检查在并行模式下安全 | `par_iter_low_zero_high_one_pairs` 已经用于 SWAP，添加只读的 ctrl 检查不影响安全性 |
| FFI 三参数签名在 Python ctypes 绑定中需正确处理 | 遵循现有 `cx` 双参模式扩展为三参 |

## Documentation / Operational Notes

- 无运行变更
- 基准测试结果可对比 CCX vs CX 的吞吐量比率

## Sources & References

- **Origin document:** `docs/brainstorms/2026-06-05-ccx-cswap-native-gates-requirements.md`
- **参考实现：**
  - `src/state.rs:318-336` — `apply_cx`（CCX 的 control_mask 检查模式）
  - `src/state.rs:354-371` — `apply_swap`（CSWAP 复用其迭代器）
  - `src/state.rs:625-646` — `for_each_both_masks_block`（3-mask 迭代器基础）
  - `src/state.rs:648-671` — `for_each_low_zero_high_one_pair_block`（CSWAP 迭代器）
  - `src/state.rs:776-815` — `par_iter_both_masks`（3-mask 并行模板）
  - `src/state.rs:819-861` — `par_iter_low_zero_high_one_pairs`（CSWAP 并行模板）
