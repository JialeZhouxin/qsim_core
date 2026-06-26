---
date: 2026-06-26
status: ready
origin: docs/brainstorms/2026-06-26-wasm-conditional-compile-requirements.md
---

# WASM 条件编译 — 浏览器模拟核心支持

## Overview

让 qsim_core 计算核心能编译到 `wasm32-unknown-unknown`,作为浏览器端量子电路模拟核心的基础。通过条件编译(`#[cfg(not(target_arch = "wasm32"))]`)隔离 rayon 并行路径,使 wasm 目标只编译串行路径,native 行为完全不变。

(see origin: docs/brainstorms/2026-06-26-wasm-conditional-compile-requirements.md)

## Problem Frame

- **Root cause**: `rayon = "1"` 依赖 OS 线程池,`wasm32-unknown-unknown` 无 `spawn` 真线程能力,链接失败
- **Scope of rayon usage**: `src/state.rs` 顶层 `use rayon::prelude::*` + 5 个 `par_iter_*` 函数 + `should_parallelize` + `PARALLEL_MIN_BLOCKS` 常量 + 22 处 `if should_parallelize { par } else { serial }` 调用点 + 5 处 `if num_qubits >= 18 && ... { par } else { serial }` 调用点
- **Existing fallback**: 每个门的串行路径(`for_each_*_block` 系列)完整存在,小电路(<18 量子比特)测试已覆盖

## Technical Design

### Step 1: Cargo.toml — target-specific 依赖

```toml
# 删除顶层 [dependencies] 中的 rayon
# 改为:
[target.'cfg(not(target_arch = "wasm32"))'.dependencies]
rayon = "1"
```

`crate-type = ["rlib", "cdylib", "staticlib"]` 不变。wasm 目标下 cargo 自动跳过 rayon,native 不变。

### Step 2: lib.rs — ffi 模块条件编译

```rust
// 改:
//   pub mod ffi;
// 为:
#[cfg(not(target_arch = "wasm32"))]
pub mod ffi;
```

wasm 下整个 `ffi.rs` 不参与编译。消除 `catch_unwind` + `panic=abort` + thread-local `LAST_ERROR` 在 wasm 下的潜在问题。

### Step 3: state.rs — 隔离底层并行符号

对以下符号加 `#[cfg(not(target_arch = "wasm32"))]`:

1. **L3** `use rayon::prelude::*;`
2. **L6** `const PARALLEL_MIN_BLOCKS: usize = 8;`
3. **L796** `fn should_parallelize(...)`
4. **L804** `fn par_iter_pairs(...)`
5. **L841** `fn par_iter_one_mask(...)`
6. **L877** `fn par_iter_both_masks(...)`
7. **L920** `fn par_iter_low_zero_high_one_pairs(...)`
8. **L967** `fn par_iter_three_masks_pair(...)`

注意:`PARALLEL_MIN_BLOCKS` 也被 `par_iter_*` 内部的 `if num_blocks < PARALLEL_MIN_BLOCKS` 串行回退引用。但那些回退在 `par_iter_*` 函数内部,函数本身已被 cfg 掉,所以常量可以安全地整体 cfg。串行门路径(`for_each_*_block`)不引用此常量。

### Step 4: state.rs — 编译器驱动的调用点修改

Step 3 完成后运行 `cargo build --target wasm32-unknown-unknown --lib`。编译器会对所有引用 `should_parallelize` / `par_iter_*` / `PARALLEL_MIN_BLOCKS` 的调用点报 "cannot find function" 错误。这些错误就是精确的待改清单。

每处错误的修法统一:

**模式 A — `if should_parallelize` 调用点(22 处)**:
```rust
// 改前:
if self.should_parallelize(target) {
    Self::par_iter_pairs(...);
} else {
    self.for_each_zero_target_pair_block(...);
}

// 改后(用 cfg 控制并行分支):
#[cfg(not(target_arch = "wasm32"))]
if self.should_parallelize(target) {
    Self::par_iter_pairs(...);
} else {
    self.for_each_zero_target_pair_block(...);
    return Ok(());
}
self.for_each_zero_target_pair_block(...);
```

或等价的更简洁写法(若编译器允许):
```rust
#[cfg(not(target_arch = "wasm32"))]
{
    if self.should_parallelize(target) {
        Self::par_iter_pairs(...);
        return Ok(());
    }
}
self.for_each_zero_target_pair_block(...);
```

**模式 B — `if num_qubits >= 18 && ...` 调用点(5 处,含 apply_matrix2 的 `bases.into_par_iter`)**:
```rust
// 改前:
if self.num_qubits >= 18 && num_high >= PARALLEL_MIN_BLOCKS {
    // ... into_par_iter ...
} else {
    // 串行
}

// 改后:
#[cfg(not(target_arch = "wasm32"))]
if self.num_qubits >= 18 && num_high >= PARALLEL_MIN_BLOCKS {
    // ... into_par_iter ...
    return Ok(());
}
// 串行
```

**模式 C — apply_matrix2 的 `bases.into_par_iter()`(L502)**:
此处不通过 `par_iter_*` helper,是独立的 `bases.into_par_iter()`。同样用 `#[cfg]` 包裹 true 分支,else 串行分支(L538-566)保留。`PARALLEL_MIN_BLOCKS` 引用需一并处理(条件中用到)。

**关键不变量**:
- 串行 else 分支的代码一字不改
- native 编译时 cfg 条件为 true,所有并行代码原样参与,行为零变化
- wasm 编译时 cfg 条件为 false,只剩串行代码

### Step 5: 验证

1. `rustup target add wasm32-unknown-unknown`(若未安装)
2. `cargo build --target wasm32-unknown-unknown --lib` → 成功(SC1)
3. `cargo test` → 55/55(SC2)
4. `cargo run --release --example verify_gates` → 60/60(SC3)
5. `cargo build --release` → `qsim_core.dll` 正常产出(SC4)

## Implementation Units

### Unit 1: Cargo.toml 依赖迁移
- **File**: `Cargo.toml`
- **Change**: rayon 从 `[dependencies]` 移到 `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]`
- **Risk**: 无 — target-specific 依赖是 Cargo 标准机制
- **Dependencies**: None

### Unit 2: lib.rs ffi 模块 cfg
- **File**: `src/lib.rs`
- **Change**: `pub mod ffi;` → `#[cfg(not(target_arch = "wasm32"))] pub mod ffi;`
- **Risk**: 无 — native 下 ffi 照常编译
- **Dependencies**: None

### Unit 3: state.rs 底层符号 cfg
- **File**: `src/state.rs`
- **Change**: 8 个符号(use rayon / PARALLEL_MIN_BLOCKS / should_parallelize / 5 个 par_iter_*)加 `#[cfg(not(target_arch = "wasm32"))]`
- **Risk**: 低 — 这些符号在 wasm 下本就不该存在
- **Dependencies**: Unit 1(rayon 不再全局可用)

### Unit 4: state.rs 调用点修复
- **File**: `src/state.rs`
- **Change**: 按 `cargo build --target wasm32` 报错清单,逐处给并行分支加 cfg,保留串行 else
- **Risk**: 中 — 改动点 ~27 个,但每处模式统一;编译器报错保证不遗漏
- **Dependencies**: Unit 3(底层符号 cfg 后才会报错)

### Unit 5: 验证
- **Commands**: `cargo build --target wasm32`, `cargo test`, `verify_gates`, `cargo build --release`
- **Dependencies**: Units 1-4

## Test Scenarios

### Correctness — native 回归

- **TS1**: `cargo test` → 55 单元测试全过(覆盖所有门的串行+并行路径)
- **TS2**: `cargo run --release --example verify_gates` → 60 项门数学验证全过(酉性、群关系、代数恒等式)

### Compilation — wasm 目标

- **TS3**: `cargo build --target wasm32-unknown-unknown --lib` → 退出码 0,产出 `.wasm`
- **TS4**: wasm 产物中无 rayon 相关符号(条件编译隔离)

### Native 不变

- **TS5**: `cargo build --release` → `target/release/qsim_core.dll` 正常产出
- **TS6**: Python 绑定加载 dll + 跑基础操作正常(若环境可用)

## Decision Log

1. **条件编译而非分仓**: 单仓 `#[cfg]` 保证计算逻辑一份,两目标共享测试。分仓引入跨仓同步成本,收益为零
2. **target cfg 而非 feature gate**: 编译器自动判断目标,不会因人为遗漏 `--no-default-features` 导致 native silently 退化
3. **编译器驱动审计**: cfg 掉底层符号后用报错清单做调用点修改,比手动 grep 可靠
4. **ffi 整模块排除**: 一行 cfg 消除 catch_unwind + thread-local 在 wasm 下的所有潜在问题
5. **阶段分离**: 阶段一(编译验证)与阶段二(wasm-bindgen 桥)解耦,避免基于未验证假设超前规划

## Dependencies / Risks

| Risk | Likelihood | Mitigation |
|:-----|:----------:|:----------|
| 某些 std 用法在 wasm32 下不支持 | Low | 核心是纯数组运算,无 IO/thread;编译器会报错 |
| cfg 标注位置错误导致 native 回归 | Low | 55 测试 + 60 验证覆盖所有门;diff 审查 |
| PARALLEL_MIN_BLOCKS 被串行路径引用 | Low | 串行 for_each_*_block 不引用此常量(已验证) |
| wasm32-unknown-unknown rust-std 未安装 | Low | `rustup target add` 一键安装 |

## Success Criteria

- [ ] SC1: `cargo build --target wasm32-unknown-unknown --lib` 成功
- [ ] SC2: `cargo test` 55/55 通过
- [ ] SC3: `cargo run --release --example verify_gates` 60/60 通过
- [ ] SC4: `cargo build --release` 行为不变,dll 正常产出
- [ ] SC5: wasm 产物中无 rayon 符号
