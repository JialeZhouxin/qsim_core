---
date: 2026-06-26
topic: wasm-conditional-compile
---

# WASM 条件编译 — 浏览器模拟核心支持

## Problem Frame

qsim_core 的计算内核是纯 Rust 数组运算,平台无关。但唯一的依赖 `rayon = "1"` 基于操作系统线程池,无法编译到 `wasm32-unknown-unknown`(浏览器无 `spawn` 真线程能力)。这阻塞了模拟器作为浏览器端量子电路模拟核心的使用。

**典型场景** — 量子计算云平台的图形化拖拽界面,小电路(<18 量子比特)让用户自己的浏览器模拟,不经过服务器。

**当前障碍**:
- `src/state.rs` 有 27 处 `into_par_iter` / `par_iter` 调用,贯穿所有门的应用路径
- 5 个并行 helper 函数(`par_iter_pairs` / `par_iter_one_mask` / `par_iter_both_masks` / `par_iter_low_zero_high_one_pairs` / `par_iter_three_masks_pair`)直接依赖 rayon
- `use rayon::prelude::*` 在文件顶层,整个编译单元都引入 rayon 符号
- 无串行回退开关 — 并行是硬编码在门逻辑里的

**已有基础**:
- 每个门已经是 `if should_parallelize { par路径 } else { 串行路径 }` 双路径结构
- 串行路径(`for_each_*_block` 系列 5 个函数)完整存在,且被小电路(<18 量子比特)测试覆盖
- `ffi.rs` 是独立 C ABI 层,与计算核心解耦
- 无 `cfg(target_*)` 平台条件代码,无 `std::thread` 直接调用,无 `web-sys`/`js-sys` 绑定

## Requirements

**阶段一:核心条件编译 + 编译验证**

- R1. `src/state.rs` 中 5 个 `par_iter_*` 函数定义、`should_parallelize` 函数、`use rayon::prelude::*`、`PARALLEL_MIN_BLOCKS` 常量在 `wasm32` 目标下不编译
- R2. 所有门的并行调用点(22 处 `if should_parallelize` + 5 处 `if num_qubits >= 18`)在 `wasm32` 下走串行 else 分支
- R3. `ffi.rs` 整模块在 `wasm32` 下不编译(`lib.rs` 中 `mod ffi` 加 cfg)
- R4. `Cargo.toml` 中 `rayon` 改为 target-specific 依赖(`[target.'cfg(not(target_arch = "wasm32"))'.dependencies]`),crate-type 不变
- R5. `cargo build --target wasm32-unknown-unknown --lib` 成功,产出 `.wasm`
- R6. native 构建零回归:`cargo test`(55 单元测试)+ `cargo run --release --example verify_gates`(60 项验证)全过

**兼容性**

- R7. native target(`x86_64-pc-windows-msvc` 等)编译路径、行为、性能完全不变
- R8. C ABI(`qsc_*` 函数)、Python 绑定在 native 下行为不变

## Success Criteria

- SC1. `cargo build --target wasm32-unknown-unknown --lib` 退出码 0,产出 `.wasm` 文件
- SC2. `cargo test` 55/55 通过
- SC3. `cargo run --release --example verify_gates` 60/60 通过
- SC4. native `cargo build --release` 行为不变,`qsim_core.dll` 正常产出
- SC5. wasm 产物中无 rayon 符号(条件编译隔离验证)

## Scope Boundaries

- **仅修改**: `Cargo.toml`、`src/lib.rs`、`src/state.rs`
- **不修改**: `src/gate.rs`、`src/error.rs`、`include/qsim_core.h`、`python/`、`examples/`、`benchmarks/`、`scripts/`
- **不引入**: `wasm-bindgen`、`wasm-pack`、`web-sys`、`js-sys` 或任何 JS 桥层依赖(阶段二)
- **不实现**: Web Worker 集成、TypeScript 类型、前端 API 设计(阶段二)

## Key Decisions

- [单仓条件编译]: 用 `#[cfg(not(target_arch = "wasm32"))]` 而非 Cargo feature gate 或物理分仓。保证计算逻辑只有一份,两个编译目标共享同一份门定义和测试
- [编译器驱动审计]: cfg 掉底层符号(par_iter + should_parallelize + use rayon + 常量)后,用 `cargo build --target wasm32` 的报错列表作为调用点修改清单,而非手动 grep 标注。编译器保证不遗漏
- [ffi 整模块排除]: `lib.rs` 的 `mod ffi` 加 cfg,wasm 下整个 C ABI 层不参与编译。消除 `catch_unwind` + `panic=abort` + thread-local 在 wasm 下的潜在问题
- [阶段分离]: 阶段一(核心编译验证)与阶段二(wasm-bindgen 桥 + 前端集成)解耦。阶段二等阶段一验证通过后单独规划

## Dependencies / Assumptions

- 串行路径(`for_each_*_block`)的正确性已被现有 55 单元测试覆盖(小电路 <18 量子比特走串行)
- `wasm32-unknown-unknown` 目标的 rust-std 可通过 `rustup target add` 获取
- 浏览器小电路(≤20 量子比特)单线程性能足够:2^20 × 16 字节 ≈ 16MB 内存,单线程门应用在交互场景可接受

## Next Steps

-> 写实现计划文档(docs/plans/)
-> 实施代码改动
-> 验证 SC1-SC5
