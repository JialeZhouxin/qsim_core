---
title: feat: 补齐缺失量子门并测试性能
type: feat
status: completed
date: 2026-06-05
---

# feat: 补齐缺失量子门并测试性能

## Overview

当前 `qsim_core` 的 `Gate` 枚举实现了 12 个具名门 + 2 个通用矩阵门，但存在三个明显缺口：

1. **CY（受控-Y）** — 完全缺失，无 `Gate::CY` 变体、无 `apply_cy` 方法、无 FFI 导出
2. **S†/T†（S 逆 / T 逆）** — 无独立的 Gate 变体，S† 底层虽有支持（`apply_phase_quarter(target, true)`）但未暴露
3. **公有 `apply_s` / `apply_t` 方法** — 当前 S 和 T 仅通过 `apply_gate` 调度到私有方法，没有独立的公有方法

本计划补齐这三个缺口，将新门加入测试和基准测试，并运行性能对比实验。

## Problem Frame

量子线路中 CY、S†、T† 是常见门（如量子纠错、Clifford 群操作、量子化学线路），缺失它们意味着：

- Python 绑定层无法直接调用这些门（只能用 `Matrix2` 模拟，带来额外开销）
- 模拟器功能不完整，与 Qiskit/Cirq 等框架的互操作性受限
- 所有 3 个新增门的实现都可以基于现有代码模式直接构建

## Requirements Trace

- R1. `Gate` 枚举新增 `CY`、`Sd`（S†）、`Td`（T†）三个变体
- R2. `State` 提供公有 `apply_cy`、`apply_s`、`apply_sd`、`apply_t`、`apply_td` 方法
- R3. `apply_gate` 调度器能正确路由所有新变体
- R4. FFI 层导出 `qsc_apply_cy`、`qsc_apply_sd`、`qsc_apply_td`
- R5. C 头文件 `include/qsim_core.h` 声明新导出函数
- R6. Python 绑定 `python/qsim_core/core.py` 支持新门
- R7. 单元测试覆盖所有新增门的正确性（包括并行/串行路径）
- R8. 微基准测试覆盖所有新增门的吞吐量
- R9. 运行基准测试并报告增量的性能开销（如果有）

## Scope Boundaries

- **不实现**：多控门（Toffoli/CCX、Fredkin/CSWAP）— 保持可通过现有门组合实现
- **不实现**：`Gate::S` / `Gate::T` 的语义变更 — 保持现有接口向后兼容
- **不重构**：`for_each_*` 或并行迭代器模式 — 所有新门复用现有基础设施

## Context & Research

### Relevant Code and Patterns

| 现有实现 | 文件位置 | 新门可参考的模式 |
|----------|---------|----------------|
| `apply_cx` | `src/state.rs:315-333` | **CY 的模板**：同样在 `control=1` 时操作 target 振幅对 |
| `apply_cz` | `src/state.rs:335-352` | CZ 的 `for_each_both_masks_block` 模式 |
| `apply_y` | `src/state.rs:188-209` | **CY 需要复制的变换逻辑** |
| `apply_phase_quarter` | `src/state.rs:476-510` | 已有 `inverse` 参数，Sd 可直接复用 |
| `apply_t` | `src/state.rs:512-531` | 可提取出带 `inverse` 参数的内部实现 |
| `apply_gate` 调度 | `src/state.rs:90-107` | 每个新变体需添加一个 match arm |
| FFI 单门导出 | `src/ffi.rs:105-162` | 遵循 `qsc_apply_*` → `with_state_mut` 模式 |
| C 头声明 | `include/qsim_core.h:42-66` | 遵循现有单/双参数签名 |
| Python Gate 类 | `python/qsim_core/core.py:144-220` | 新增 `@staticmethod` 工厂和 `apply_gate` 路由 |
| 单元测试 | `src/state.rs:806-1149` | 测试模式：创建态 → 应用门 → 断言幅值 |
| 微基准 | `examples/bench.rs:181-348` | 添加 `bench_1q_gate` / `bench_2q_gate` 条目 |

### Institutional Learnings

- 所有门运算直接内联在 `State` 方法中（无独立矩阵注册表），新门也应继续此模式
- 并行化条件统一通过 `should_parallelize(target)` 控制
- 双量子比特门有串行（`for_each_*_block`）和并行（`par_iter_*`）两条路径，新门需同时实现

## Key Technical Decisions

| 决策 | 理由 |
|------|------|
| **CY 复用 CX 的 pair 遍历 + Y 变换** | CY 语义 = "当 control=1 时在 target 上执行 Y"。CX 的 `for_each_zero_target_pair_block` + control_mask 检查正好适用，只需将 swap 替换为 Y 的幅值变换 |
| **Sd 路由到已有 `apply_phase_quarter(target, true)`** | `apply_phase_quarter` 已支持 `inverse=true` 参数实现 S†，无需新写逻辑 |
| **Td 从 `apply_t` 提取共用的 `apply_t_impl(target, inverse)`** | T 和 T† 仅差一个符号，直接提取避免代码重复。保持 `apply_t` 公有接口不变 |
| **新增 `Gate::Sd` / `Gate::Td` 变体（而非仅暴露方法）** | 保证 `Gate` 枚举的完备性，Python 绑定和其他外部调用者可直接构造这些门 |
| **FFI 用 `qsc_apply_sd` / `qsc_apply_td` / `qsc_apply_cy`** | 遵循 `qsc_apply_X` 命名约定，与现有 FFI 接口一致 |

> **关于 CY 的并行化策略**：CY 使用与 CX 相同的 `should_parallelize(target)` 条件和 `par_iter_pairs` 方法。因为 CY 的遍历模式与 CX 完全一致（按 target qubit 的 zero/one 对遍历，按 control mask 条件执行），只是变换操作不同。这避免了为 CY 实现新的并行原语。

> **关于 Td 的 T† 数学**：T = diag(1, (1+i)/√2)，T† = diag(1, (1-i)/√2)。在 `|1⟩` 支路上：T 做 `re'=(re-im)/√2, im'=(re+im)/√2`；T† 做 `re'=(re+im)/√2, im'=(-re+im)/√2`。

## Implementation Units

### Dependency Graph

```mermaid
flowchart TD
    U1[Unit 1: 添加 Gate 变体] --> U2[Unit 2: 实现 apply_cy]
    U1 --> U3[Unit 3: 暴露 apply_s/apply_t + 实现 apply_sd/apply_td]
    U2 --> U4[Unit 4: apply_gate 调度 + FFI + C头 + Python绑定]
    U3 --> U4
    U4 --> U5[Unit 5: 单元测试]
    U5 --> U6[Unit 6: 基准测试]
```

- [ ] **Unit 1: 在 `Gate` 枚举中添加新变体**

**Goal:** 为 `CY`、`Sd`、`Td` 新增枚举变体

**Requirements:** R1

**Dependencies:** None

**Files:**
- Modify: `src/gate.rs` — 在 `Gate` 枚举中新增三个变体

**Approach:**
- `CY { control: usize, target: usize }` — 双参，与 `CX`/`CZ` 一致
- `Sd { target: usize }` — 单参，与 `S`/`T` 一致
- `Td { target: usize }` — 单参，与 `S`/`T` 一致

**Patterns to follow:**
- `CX`/`CZ`/`S`/`T` 的现有变体定义（`src/gate.rs:59-66`、`src/gate.rs:41-46`）

**Verification:**
- 代码编译无错误
- 新变体出现在 `Gate` 的 Debug/PartialEq 派生中

---

- [ ] **Unit 2: 实现 `apply_cy` 方法**

**Goal:** 新增 `State::apply_cy(control, target)`，支持串行和并行路径

**Requirements:** R2

**Dependencies:** Unit 1

**Files:**
- Modify: `src/state.rs` — 在 CX 之后添加 `apply_cy` 方法（约 40 行）

**Approach:**
- 签名：`pub fn apply_cy(&mut self, control: usize, target: usize) -> QscResult<()>`
- 参数校验：`validate_distinct_qubits(control, target)?`
- 与 CX 相同的遍历策略：
  - 并行路径：`should_parallelize(target) → par_iter_pairs`
  - 串行路径：`for_each_zero_target_pair_block(target, ...)`
- 条件：仅当 `i & control_mask != 0` 时执行 Y 变换
- Y 变换逻辑（复用 `apply_y` 的振幅运算）：
  ```
  re[i]' = im[j],   im[i]' = -re[j]
  re[j]' = -im[i],  im[j]' = re[i]
  ```

**Patterns to follow:**
- `apply_cx` 的条件对遍历模式（`src/state.rs:315-333`）
- `apply_y` 的 Y 变换逻辑（`src/state.rs:188-209`）

**Test scenarios:**
- Happy path: `|00⟩ → apply_x(0) → |10⟩ → apply_cy(0,1) → 验证 target 翻转并加 i 相位`（与现有 Y 单 qubit 变换一致）
- Edge: control > target 时语义不变
- Edge: 非相邻 qubits
- Error: control == target 时应返回 `QscError`（`validate_distinct_qubits` 保证）

**Verification:**
- `cargo test` 中新增 CY 测试通过
- 串行和并行路径均覆盖测试（通过不同 qubit 数触发）

---

- [ ] **Unit 3: 暴露公有 `apply_s` / `apply_t` + 实现 `apply_sd` / `apply_td`**

**Goal:** 将现有私有方法提升为公有，新增逆门方法

**Requirements:** R2

**Dependencies:** None

**Files:**
- Modify: `src/state.rs` — 修改 `apply_phase_quarter` 和 `apply_t` 的可见性/结构

**Approach:**

**`apply_s`（提升为公有）：**
- 现有 `apply_phase_quarter` 是私有方法且名字不直观
- 新增 `pub fn apply_s(&mut self, target: usize) -> QscResult<()>` 包装对 `apply_phase_quarter(target, false)` 的调用
- `apply_phase_quarter` 保持私有

**`apply_sd`（新增）：**
- `pub fn apply_sd(&mut self, target: usize) -> QscResult<()>` 包装对 `apply_phase_quarter(target, true)` 的调用

**`apply_t`（提升为公有）：**
- 将现有 `fn apply_t(&mut self, target: usize)` 改为 `pub`
- 提取内部实现为 `fn apply_t_impl(&mut self, target: usize, inverse: bool)` 避免 T/Td 逻辑重复

**`apply_td`（新增）：**
- `pub fn apply_td(&mut self, target: usize) -> QscResult<()>` 调用 `apply_t_impl(target, true)`

**`apply_t_impl` 内部逻辑：**
- `inverse = false`（T）：`re = phase * (re - im); im = phase * (re + im)`（现有代码）
- `inverse = true`（T†）：`re = phase * (re + im); im = phase * (-re + im)` ← 仅符号变化
- `phase = 1/√2`

**Patterns to follow:**
- `apply_z` 的公有签名模式（`src/state.rs:212-227`）
- `apply_phase_quarter` 的 `inverse` 参数设计（`src/state.rs:476-510`）

**Test scenarios:**
- Happy path: S 门 — `apply_x(0)` → `apply_s(0)` → 验证 `|1⟩` 幅值为 `(0.0, 1.0)`
- Happy path: S† — `apply_x(0)` → `apply_sd(0)` → 验证 `|1⟩` 幅值为 `(0.0, -1.0)`
- Happy path: T 门 — `apply_x(0)` → `apply_t(0)` → 验证 `|1⟩` 幅值为 `(1/√2, 1/√2)`
- Happy path: T† — `apply_x(0)` → `apply_td(0)` → 验证 `|1⟩` 幅值为 `(1/√2, -1/√2)`
- Edge: 多 qubit 环境中 S†/T† 只旋转 target qubit 的 `|1⟩` 分支
- 验证 `apply_s` / `apply_t` 与现有 `apply_gate(&Gate::S{...})` / `apply_gate(&Gate::T{...})` 行为一致

**Verification:**
- 新公有方法可通过 `state.apply_s(target)` 直接调用（无需过 `apply_gate`）
- T 与 T† 的串/并行路径均通过测试

---

- [ ] **Unit 4: `apply_gate` 调度 + FFI + C 头 + Python 绑定**

**Goal:** 将新门接入各外部接口层

**Requirements:** R3, R4, R5, R6

**Dependencies:** Unit 2, Unit 3

**Files:**
- Modify: `src/state.rs` — `apply_gate` match 添加新 arm
- Modify: `src/ffi.rs` — 新增 `qsc_apply_cy`、`qsc_apply_sd`、`qsc_apply_td`
- Modify: `include/qsim_core.h` — 声明三个新函数
- Modify: `python/qsim_core/core.py` — 添加 `Gate.cy()` / `Gate.sd()` / `Gate.td()` 静态方法，更新路由

**Approach:**

**`apply_gate` 调度器（`src/state.rs:90-107`）新增：**
```rust
Gate::CY { control, target } => self.apply_cy(*control, *target),
Gate::Sd { target } => self.apply_sd(*target),
Gate::Td { target } => self.apply_td(*target),
```

**FFI 导出（`src/ffi.rs`，在 `qsc_apply_cz` 后添加）：**
```rust
#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_cy(state: *mut QscState, control: usize, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_cy(control, target))
}
// qsc_apply_sd / qsc_apply_td 类似，单参数，跟在 qsc_apply_t 后
```

**C 头文件（`include/qsim_core.h`）：**
```c
QSIM_API int qsc_apply_cy(QscState *state, size_t control, size_t target);
QSIM_API int qsc_apply_sd(QscState *state, size_t target);
QSIM_API int qsc_apply_td(QscState *state, size_t target);
```

**Python 绑定（`python/qsim_core/core.py`）：**
- `Gate` 类新增 `@staticmethod` 工厂方法 `cy(control, target)`、`sd(target)`、`td(target)`
- `State.apply_gate` 中添加路由：`"cy"` 加入双参组（与 `cx`/`cz`/`swap` 同组），`"sd"`/`"td"` 加入单参组（与 `s`/`t` 同组）

**Patterns to follow:**
- FFI: `qsc_apply_cx`/`qsc_apply_cz` 的双参数模式（`src/ffi.rs:149-157`）
- C 头: 现有双参函数声明（`include/qsim_core.h:51-53`）
- Python: `Gate.cx()` / `Gate.s()` / `Gate.t()` 的静态工厂模式（`core.py:187-197`）

**Verification:**
- `cargo build` 编译成功
- Python `State.apply_gate(Gate.cy(0, 1))` 可调用无异常

---

- [ ] **Unit 5: 单元测试**

**Goal:** 为 CY、S†、T† 以及新增的公有 `apply_s`/`apply_t` 添加单元测试

**Requirements:** R7

**Dependencies:** Unit 4

**Files:**
- Modify: `src/state.rs` — 在 `mod tests` 中添加新测试（约 80 行）

**Approach:**
添加以下测试函数（遵循现有测试模式，`src/state.rs:806-1149`）：

| 测试函数 | 测试内容 |
|----------|---------|
| `cy_gate_flips_target_when_control_one` | `|00⟩→X(0)→|10⟩ → CY(0,1) → 验证 target 翻转 + 相位 |
| `cy_gate_supports_control_above_target` | control > target 时语义不变 |
| `cy_gate_supports_non_adjacent_qubits` | 3 qubits，control=0, target=2 |
| `cy_gate_does_nothing_when_control_zero` | control=0 时幅值不变 |
| `s_gate_public_method` | 验证 `apply_s(target)` 与 `apply_gate(&Gate::S{target})` 结果一致 |
| `t_gate_public_method` | 同上，验证 `apply_t(target)` 一致性 |
| `sd_gate_applies_inverse_phase` | `apply_x(0)` → `apply_sd(0)` → `|1⟩` 幅值 `(0, -1)` |
| `td_gate_applies_inverse_phase` | `apply_x(0)` → `apply_td(0)` → `|1⟩` 幅值 `(1/√2, -1/√2)` |
| `sd_gate_applies_only_to_target_one_branch` | 多 qubit 验证 S† 只影响目标 qubit 的 `\|1⟩` 分支 |
| `identical_qubits_rejected_for_cy` | `apply_cy(0, 0)` 应报错 |

**Patterns to follow:**
- 现有 S/T/CX/CZ 测试的断言模式（`src/state.rs:986-1002`、`src/state.rs:852-865`）
- 使用 `assert_complex_close` / `assert_close` 辅助函数

**Verification:**
- `cargo test` 所有 10 个新测试通过
- 覆盖串行和并行路径（通过测试 2 qubit 和 4+ qubit 场景）

---

- [ ] **Unit 6: 基准测试**

**Goal:** 将新门加入微基准测试，运行并报告性能

**Requirements:** R8, R9

**Dependencies:** Unit 4

**Files:**
- Modify: `examples/bench.rs` — 在 `run_micro_benchmarks` 中添加新条目
- Run: 执行基准测试

**Approach:**

**在 `run_micro_benchmarks`（`examples/bench.rs:181-348`）中添加：**

```rust
// 在现有 1q gates 后添加：
bench_1q_gate("s", num_qubits, depth, repeats, warmup, |state, target| {
    state.apply_s(target)
}),
bench_1q_gate("sd", num_qubits, depth, repeats, warmup, |state, target| {
    state.apply_sd(target)
}),
bench_1q_gate("td", num_qubits, depth, repeats, warmup, |state, target| {
    state.apply_td(target)
}),

// 在现有 2q gates 后添加：
bench_2q_gate(
    "cy",
    num_qubits,
    depth, repeats, warmup,
    two_mask_amplitude_updates_per_gate(num_qubits),  // = len/4，与 CZ/SWAP 一致
    |state, control, target| state.apply_cy(control, target),
),
```

**同时也添加到 per-target 和 per-pair 测试段落**（`examples/bench.rs:252-345`），以便测量不同 qubit 位置的性能差异。

**运行命令：**
```bash
cargo run --release --example bench -- --sizes 12,16,20 --only s,sd,t,td,cy
```

**对比基准：**
- CY vs CX vs CZ（同属双量子比特受控门）
- S vs Sd（对称操作，吞吐量应接近）
- T vs Td（对称操作，吞吐量应接近）
- 新公有 `apply_s` / `apply_t` vs 原始 `apply_gate(&Gate::S{...})`（应相等）

**Verification:**
- 所有新门在基准测试中输出吞吐量数据
- 结果中 S≈Sd、T≈Td 的吞吐量相近（相差 <5%）确认逆门无额外开销
- CY 的吞吐量与 CX/CZ 在同一量级

## System-Wide Impact

- **API surface parity:** `Gate` 枚举新增 3 个变体，所有下游 `match` 必须处理。检查现有代码中是否有未使用通配符的 `match gate` 语句。
  - `src/state.rs:90-107`（`apply_gate` 调度器）— ✅ 本计划更新
  - 其余地方是否用 `Gate`？检查 `src/ffi.rs` — 不直接 match Gate，无影响；`examples/` — 构造 Gate 实例但不 match。
- **Error propagation:** 所有新方法调用现有验证器（`validate_distinct_qubits`），错误路径与现有门一致。
- **Unchanged invariants:** `State` 的内部数据结构（`reals`/`imags` Vec）、SoA 布局、并行化策略不变。

## Risks & Dependencies

| Risk | Mitigation |
|------|------------|
| T† 的数学公式笔误导致相位错误 | 通过单元测试在 1 qubit 和 2 qubit 态上验证幅值 |
| FFI 签名与 C 头不匹配 | 严格遵循现有 `qsc_apply_cx`/`qsc_apply_t` 模式，编译期检查 |
| Python 绑定中遗漏新门路由 | `State.apply_gate` 中按 name 分组路由，确认新 name 加入正确分组 |
| 并行路径在边界条件下出错 | 测试用例覆盖 2 qubit（无并行）、4+ qubit（有并行）场景 |

## Documentation / Operational Notes

- 无运行变更（纯新增代码）
- 基准测试结果可记录到 `benchmark-results/` 目录以追踪性能基线

## Sources & References

- **现有代码模式：**
  - `src/gate.rs` — `Gate` 枚举定义
  - `src/state.rs:90-107` — `apply_gate` 调度器
  - `src/state.rs:188-209` — `apply_y` 的 Y 变换逻辑
  - `src/state.rs:315-333` — `apply_cx` 的条件对遍历模式
  - `src/state.rs:335-352` — `apply_cz` 的双 mask 模式（供 CY 参考）
  - `src/state.rs:476-510` — `apply_phase_quarter` S/S† 实现
  - `src/state.rs:512-531` — `apply_t` T 门实现
  - `src/ffi.rs:105-162` — FFI 导出模式
  - `include/qsim_core.h:42-66` — C 头声明
  - `python/qsim_core/core.py:144-307` — Python 绑定
  - `examples/bench.rs:181-348` — 微基准测试模式
