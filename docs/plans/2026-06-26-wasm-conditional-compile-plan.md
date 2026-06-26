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
- **Scope of rayon usage**: `src/state.rs` 顶层 `use rayon::prelude::*` + 5 个 `par_iter_*` 函数(内部各含串行回退)+ `apply_matrix2` 的 1 处内联 `bases.into_par_iter()`。共 6 个 rayon 接触点
- **Existing fallback**: 每个 `par_iter_*` helper 内部已有 `num_blocks < PARALLEL_MIN_BLOCKS` 串行回退;每个门的 `else` 分支也有完整串行路径。小电路(<18 量子比特)测试已覆盖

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

### Step 3: state.rs — 在 6 个 rayon 接触点内部隔离并行块

**核心思路**: rayon 只在 6 处被触碰(5 个 `par_iter_*` helper + `apply_matrix2` 内联)。每个 helper *内部已有串行循环*(`num_blocks < PARALLEL_MIN_BLOCKS` 分支)。只需给并行块加 `#[cfg]`,让串行循环成为 wasm 下的唯一路径 + native 下的 fallthrough。**27 个调用点零改动**。

`use rayon::prelude::*`(L3)加 `#[cfg(not(target_arch = "wasm32"))]`。

**5 个 `par_iter_*` helper 的统一改法**(以 `par_iter_pairs` 为例):

```rust
fn par_iter_pairs(...) {
    let mask = 1 << target;
    let block = mask << 1;
    let len = reals.len();
    let num_blocks = len / block;

    #[cfg(not(target_arch = "wasm32"))]
    if num_blocks >= PARALLEL_MIN_BLOCKS {
        let re_ptr = reals.as_mut_ptr() as usize;
        let im_ptr = imags.as_mut_ptr() as usize;
        (0..num_blocks).into_par_iter().for_each(move |b| {
            // ... 现有并行体不变 ...
        });
        return;
    }

    // 串行循环 — 现有代码,wasm 下唯一路径,native 下 fallthrough
    for base in (0..len).step_by(block) {
        let (re, im) = (&mut reals[base..base + block], &mut imags[base..base + block]);
        for offset in 0..mask {
            map_pair(re, im, offset, offset | mask);
        }
    }
}
```

**`apply_matrix2` 内联 `bases.into_par_iter()`(L502)**: 同样模式 — `#[cfg]` 包裹并行 `if` 块 + `return Ok(())`,串行 `for base in 0..len` 循环(L538-566)作为 fallthrough 保留。

**不动的符号**:
- `should_parallelize` — 纯 bool 逻辑,无 rayon。wasm 下是死逻辑(返回 true 但 helper 忽略它走串行),编译无害,零运行时成本
- `PARALLEL_MIN_BLOCKS` — 纯 usize 常量。仍被 helper 内部串行回退条件引用,保留
- 22 处 `if should_parallelize { par } else { serial }` 调用点 — 零改动。它们调 `should_parallelize` → `par_iter_*`,两个符号在两个目标上都存在,函数内部决定走并行还是串行,调用方不感知

**关键不变量**:
- 串行循环代码一字不改,只是从 else/fallthrough 变成 wasm 下唯一路径
- native 编译时 cfg 条件为 true,并行块原样参与,行为零变化
- wasm 编译时 cfg 条件为 false,只剩串行循环
- 串行逻辑在每个 helper 中只出现一次(plan 原方案的"模式 A"会在 else 和底部重复串行代码,lazy 版避免)

### Step 4: 验证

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

### Unit 3: state.rs — 6 个 rayon 接触点内部隔离
- **File**: `src/state.rs`
- **Change**: `use rayon` 加 cfg;5 个 `par_iter_*` helper 内部给并行块加 `#[cfg]` + `return`,串行循环作为 fallthrough;`apply_matrix2` 内联 `bases.into_par_iter()` 同样处理
- **不动**: `should_parallelize`、`PARALLEL_MIN_BLOCKS`、27 个调用点
- **Risk**: 低 — 每处只在 helper 内部加一个 cfg 块,串行代码原样保留
- **Dependencies**: Unit 1(rayon 不再全局可用)

### Unit 4: 验证
- **Commands**: `cargo build --target wasm32`, `cargo test`, `verify_gates`, `cargo build --release`
- **Dependencies**: Units 1-3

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
3. **helper 内部隔离**: rayon 只在 6 处被触碰(5 helper + 1 内联)。给并行块加 cfg + return,串行循环作为 fallthrough,27 个调用点零改动。比"cfg 底层符号 + 编译器驱动审计 27 处"少 ~30 个改动点
4. **ffi 整模块排除**: 一行 cfg 消除 catch_unwind + thread-local 在 wasm 下的所有潜在问题
5. **阶段分离**: 阶段一(编译验证)与阶段二(wasm-bindgen 桥)解耦,避免基于未验证假设超前规划
6. **保留 `should_parallelize` / `PARALLEL_MIN_BLOCKS`**: 纯 bool/usize,无 rayon。wasm 下是死逻辑但编译无害,零运行时成本。未来若加第二并行后端(如 wasm-bindgen-rayon)再提升为 cfg 分发

## Dependencies / Risks

| Risk | Likelihood | Mitigation |
|:-----|:----------:|:----------|
| 某些 std 用法在 wasm32 下不支持 | Low | 核心是纯数组运算,无 IO/thread;编译器会报错 |
| cfg 标注位置错误导致 native 回归 | Low | 55 测试 + 60 验证覆盖所有门;改动仅 9 处,diff 审查成本低 |
| `Send + Sync` bound 在 wasm 下编译失败 | Low | 闭包只捕获 f64/usize,marker trait 在 wasm32 可用 |

## Success Criteria

- [ ] SC1: `cargo build --target wasm32-unknown-unknown --lib` 成功
- [ ] SC2: `cargo test` 55/55 通过
- [ ] SC3: `cargo run --release --example verify_gates` 60/60 通过
- [ ] SC4: `cargo build --release` 行为不变,dll 正常产出
- [ ] SC5: wasm 产物中无 rayon 符号
