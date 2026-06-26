---
date: 2026-06-26
topic: wasm-js-bridge
---

# WASM→JS 桥层 — 阶段二

## Problem Frame

阶段一让 qsim_core 编译到 `wasm32-unknown-unknown`,但产出的 `.wasm` 是黑箱(360 字节,无导出符号,JS 无法调用任何函数)。阶段二要让 JS 能调用模拟器核心 API:构造态、应用门、导出概率分布和状态向量(实部+虚部)。

**起点**:`qsim_core.wasm` 存在且编译干净,`State`/`Gate` 已 `pub`,但无 `wasm_bindgen` 导出层。

**目标场景**:量子计算云平台前端,小电路在用户浏览器模拟。阶段二只到"JS 能调用 API",不含 UI/拖拽/可视化。

## Requirements

**JS 可调用 API**

- R1. JS 侧能 `new QsimState(n)` 构造 n 量子比特的 |0...0⟩ 态
- R2. JS 侧能调用全部 18 个标准门:`apply_x/y/z/h/s/sd/t/td/rx/ry/rz` + `apply_cx/cy/cz/swap` + `apply_ccx/cswap`
- R3. JS 侧能 `probabilities()` 拿到 `Float64Array`(长度 2^n,概率分布)
- R4. JS 侧能 `state_reals()` + `state_imags()` 各拿到 `Float64Array`(SoA 布局,长度 2^n)。拆成两方法免 `js_sys::Array` 依赖
- R5. JS 侧能 `collapse_qubit(qubit, u)` 测量塌缩,拿到 `{outcome, probability}`
- R6. 错误通过 `Result<T, JsValue>` 传递,JS 侧 `try/catch` 拿到 `Error`,message 是 `QscError::Display` 文本

**不导出**

- R7. 不导出 `apply_matrix1/2`(签名复杂,复数数组传递是独立决策)
- R8. 不导出 `apply_gate`(Gate 枚举在 JS 侧无对应物)
- R9. 不导出 `from_buffers_copy`(构造用 `new_zero` 足够)
- R10. 不导出 `reals/imags/is_empty`(被 `state_reals()`/`state_imags()`/`probabilities()` 替代)

**兼容性**

- R11. native 编译零回归:`cargo test` 55/55 + `verify_gates` 60/60
- R12. `wasm_bindgen` 依赖只在 wasm target 下引入,native 不受影响
- R13. 核心代码(`state.rs`/`gate.rs`/`error.rs`)零改动

## Success Criteria

- SC1. `wasm-pack build --target web --release` 成功,产出 `pkg/` 目录(`.wasm` + `.js` + `.d.ts`)
- SC2. Node.js 烟雾测试跑通:`new QsimState(2)` → `apply_h(0)` → `apply_cx(0,1)` → `probabilities()` = `[0.5, 0, 0, 0.5]`
- SC3. 烟雾测试验证 `state_reals()` + `state_imags()` 返回 `Float64Array`,实部 `[1/√2, 0, 0, 1/√2]`(浮点容差 1e-12)
- SC4. 烟雾测试验证 `collapse_qubit` 返回 `{outcome: number, probability: number}`
- SC5. 烟雾测试验证错误传递:`apply_h(10)` on 2-qubit state throws `Error("qubit index is out of range")`
- SC6. native `cargo test` 55/55 + `verify_gates` 60/60 全过

## Scope Boundaries

- **仅修改**: `Cargo.toml`(加 wasm-bindgen 依赖)、`src/lib.rs`(加 wasm 模块声明)、新增 `src/wasm.rs`
- **不修改**: `src/state.rs`、`src/gate.rs`、`src/error.rs`、`src/ffi.rs`、`include/qsim_core.h`、`python/`
- **不引入**: `js-sys`、`web-sys`、`console-error-panic-hook`、`wasm-bindgen-test`。`Vec<f64>` 返回值由 wasm-bindgen 自动转 `Float64Array`,无需 `js_sys`
- **不实现**: 浏览器 demo 页面、Web Worker、TypeScript 类型手写(由 `wasm-bindgen` 自动生成)、前端 UI

## Key Decisions

- [wasm-bindgen]: 用 `wasm-bindgen` + `wasm-pack` 而非裸 cdylib 手动实例化。`State` 的 buffer-based API(`probabilities_into`/`copy_state_into`)在裸 cdylib 下要手动管理 wasm 内存指针,`wasm-bindgen` 自动处理 `Vec<f64>` → `Float64Array` 映射
- [新建 wasm.rs]: 桥层独立于核心。`QsimState { inner: State }` 包装,核心代码零改动。与 `ffi.rs`(native C ABI 桥层)对称
- [SoA 返回 → 拆两方法]: `state_reals()` + `state_imags()` 各返回 `Vec<f64>`(wasm-bindgen 自动转 `Float64Array`)。免 `js_sys::Array`。修正 grill Q5 — 其基于"`Float64Array` 在 `wasm_bindgen::prelude`"的错误前提,实际 prelude 只 re-export `JsValue`/`JsCast`/`JsError`/`Closure`
- [Result<_, JsValue>]: 错误通过 `wasm_bindgen` 原生支持的 `Result<T, JsValue>` 传递。回避 `panic=abort` 在 wasm 下的问题,无需 `console-error-panic-hook`
- [桥层 WasmCollapseResult]: 测量结果用桥层独立 struct,核心 `CollapseResult` 不加 `#[wasm_bindgen]` 属性
- [--target web]: 最通用的 ES module 输出。浏览器原生 + 任何 bundler 都能用。不假设特定前端框架
- [Node.js 烟雾测试]: 用 Node.js + `assert` 验证 JS↔wasm 全链路,不引入 `wasm-bindgen-test` 框架。贝尔态 = 量子 hello world,覆盖构造+门+概率+状态向量

## Dependencies / Assumptions

- `wasm-pack` 需安装(`cargo install wasm-pack`)
- `wasm-bindgen` 版本 0.2+(生态标准)
- Node.js 可用(烟雾测试运行环境)
- `#[wasm_bindgen]` 的 `Vec<f64>` → `Float64Array` 映射:官方文档确认 `Box<[f64]>` / `Vec<f64>` 返回值自动转 TypedArray。无需 `js_sys`
- `QsimState` 方法返回 `Result<(), JsValue>` 时,JS 侧 throw 的 `Error.message` = `QscError::to_string()` 输出

## Next Steps

-> 写实现计划文档(docs/plans/)
-> 实施代码改动
-> 验证 SC1-SC6
