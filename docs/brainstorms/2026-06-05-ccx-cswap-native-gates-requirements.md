---
date: 2026-06-05
topic: ccx-cswap-native-gates
---

# CCX (Toffoli) 和 CSWAP (Fredkin) 原生实现

## Problem Frame

当前 `qsim_core` 实现了全部 1Q 和 2Q 常见门（X-Z、H、S/T、Rx/Ry/Rz、CX/CY/CZ、SWAP），但缺少最常用的 3Q 门：
**CCX（Toffoli — 受控-受控-X）** 和 **CSWAP（Fredkin — 受控-SWAP）**。它们在量子纠错、量子算术、Grover 搜索、线路综合等场景中广泛出现。

当前用户只能通过 `Matrix2`（传入 8×8 矩阵）或组合多个 1Q/2Q 门来模拟，既不直观也不高效。原生实现可以直接用 3-qubit 迭代器遍历状态向量，大幅减少开销。

## Requirements

**3Q 门核心**
- R1. `Gate` 枚举新增 `CCX { control_a, control_b, target }` 和 `CSWAP { control, a, b }` 变体
- R2. `State` 提供公有 `apply_ccx` 和 `apply_cswap` 方法
- R3. 每个方法包含串行路径（基于 `for_each_*_block` 遍历器）和并行路径（基于 `par_iter_*` Rayon 迭代器）
- R4. 并行门槛：`num_qubits >= 18 && num_high >= PARALLEL_MIN_BLOCKS`（与 CZ/SWAP 一致）

**CCX 语义**
- R5. `apply_ccx(control_a, control_b, target)`：当 control_a AND control_b 均为 1 时，翻转 target（X 门）
- R6. 遍历模式：定位 indices 中 (ctrl_a=1, ctrl_b=1, target=1)，配对 (.target 翻转) → 交换幅值

**CSWAP 语义**
- R7. `apply_cswap(control, a, b)`：当 control=1 时，交换 qubit a 和 qubit b 的状态
- R8. 遍历模式：定位 indices 中 (ctrl=1, a=1, b=0)，配对 (a=0, b=1) → 交换幅值

**接口一致性**
- R9. `apply_gate` 调度器路由新变体到对应方法
- R10. FFI 导出 `qsc_apply_ccx` 和 `qsc_apply_cswap`
- R11. C 头文件声明新函数
- R12. Python 绑定提供 `Gate.ccx()` / `Gate.cswap()` 工厂和路由

**验证**
- R13. 单元测试覆盖：正确性（各 qubit 角色）、非相邻 qubits、参数验证（越界、重复 qubit）、串行/并行路径
- R14. 基准测试显示 CCX/CSWAP 吞吐量在同一量级

## Success Criteria

- 所有测试通过，CCX 和 CSWAP 的数学正确性得到验证（S+Sd 互逆 / T+Td 互逆 式测试）
- 性能合理：CCX 吞吐量应 ≈ CX × 0.5（因遍历 1/4 空间而非 1/2）

## Scope Boundaries

- **不实现**：其他 3Q 门（CCZ、CCY 等）— 模式一致，可参照此实现
- **不重构**：现有 `for_each_*` / `par_iter_*` 基础设施 — 新 3Q 遍历器在现有基础上叠加
- **不实现**：全通 `Matrix3` 变体（任意 3Q 酉矩阵）— `Matrix2` 模式可参照，但单独实施

## Key Decisions

| 决策 | 理由 |
|------|------|
| 原生 3Q 遍历器而非门组合 | 性能最优，与现有 CX/CZ 模式一致 |
| 串行+并行两路 | 20+ qubits 时并行收益显著，与 CZ/SWAP 对齐 |
| 独立 Gate 变体 | 用户可直接构造 `Gate::CCX { ... }`，API 清晰 |
| 两个新遍历器（CCX 配对 + CSWAP 配对） | CCX 和 CSWAP 的位模式不同，各自最简实现不同 |

## Dependencies / Assumptions

- Rayon 已在 `Cargo.toml` 中（来自现有并行化）
- `PARALLEL_MIN_BLOCKS = 8` 常量已定义
- 现有 `validate_distinct_qubits` 需扩展为三参数版本

## Outstanding Questions

### Resolved During Planning

- 无

### Deferred to Planning

- [Affects R3] 3Q 并行迭代器的具体命名和实现结构（对齐现有 `par_iter_both_masks` 模式）
- [Affects R3] CCX 和 CSWAP 否共享同一个底层 3-mask 遍历器，还是各自独立
- [Affects R10,R11] FFI 签名设计（3 个 usize 参数，C ABI 兼容性）
- [Affects R14] 基准测试的精细度（是否需要 per-target-position 测试）
