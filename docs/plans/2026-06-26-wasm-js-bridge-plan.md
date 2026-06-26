---
date: 2026-06-26
status: ready
origin: docs/brainstorms/2026-06-26-wasm-js-bridge-requirements.md
---

# WASM→JS 桥层 — 阶段二

## Overview

新建 `src/wasm.rs`,用 `wasm-bindgen` 把 `State` 的 API 包装成 JS 可调用的 `QsimState` class。`wasm-pack build --target web` 产出 JS 胶水 + TypeScript 类型。核心代码零改动,native 零回归。

(see origin: docs/brainstorms/2026-06-26-wasm-js-bridge-requirements.md)

## Problem Frame

- **Current state**: `qsim_core.wasm` 360 字节,无导出符号,JS 无法调用
- **Goal**: JS 能 `new QsimState(n)` → `apply_*(...)` → `probabilities()` / `state()` / `collapse_qubit(...)`
- **Blocker**: 需 `wasm-bindgen` 导出层 + `wasm-pack` 构建工具

## Technical Design

### Step 1: Cargo.toml — 加 wasm-bindgen 依赖

```toml
[target.'cfg(target_arch = "wasm32")'.dependencies]
wasm-bindgen = "0.2"
```

与阶段一的 rayon target-specific 依赖对称:native 依赖 native-only,wasm 依赖 wasm-only。`crate-type` 已含 `cdylib`,不需改。

### Step 2: lib.rs — 加 wasm 模块

```rust
#[cfg(target_arch = "wasm32")]
pub mod wasm;
```

wasm target 下编译 `src/wasm.rs`,native 下不存在。与 `#[cfg(not(target_arch = "wasm32"))] pub mod ffi;` 对称。

### Step 3: src/wasm.rs — 桥层实现

```rust
use wasm_bindgen::prelude::*;

use crate::{State, CollapseResult, QscError};

/// JS 可调用的量子态包装。内部持有 Rust `State`,JS 侧不感知内部布局。
#[wasm_bindgen]
pub struct QsimState {
    inner: State,
}

/// 测量结果(桥层独立类型,核心 `CollapseResult` 不加 wasm_bindgen 属性)。
#[wasm_bindgen]
pub struct WasmCollapseResult {
    pub outcome: u8,
    pub probability: f64,
}

#[wasm_bindgen]
impl QsimState {
    /// 构造 n 量子比特的 |0...0⟩ 态。
    #[wasm_bindgen(constructor)]
    pub fn new(num_qubits: usize) -> Result<QsimState, JsValue> {
        State::new_zero(num_qubits)
            .map(|s| QsimState { inner: s })
            .map_err(|e| JsValue::from(e.to_string()))
    }

    pub fn num_qubits(&self) -> usize {
        self.inner.num_qubits()
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    // --- 单比特门 ---
    pub fn apply_x(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_x(target).map_err(err_to_js)
    }
    // apply_y / apply_z / apply_h / apply_s / apply_sd / apply_t / apply_td
    //   — 同模式: self.inner.apply_xxx(target).map_err(err_to_js)

    // --- 旋转门 ---
    pub fn apply_rx(&mut self, target: usize, theta: f64) -> Result<(), JsValue> {
        self.inner.apply_rx(target, theta).map_err(err_to_js)
    }
    // apply_ry / apply_rz — 同模式

    // --- 双比特门 ---
    pub fn apply_cx(&mut self, control: usize, target: usize) -> Result<(), JsValue> {
        self.inner.apply_cx(control, target).map_err(err_to_js)
    }
    // apply_cy / apply_cz / apply_swap — 同模式

    // --- 三比特门 ---
    pub fn apply_ccx(&mut self, ca: usize, cb: usize, target: usize) -> Result<(), JsValue> {
        self.inner.apply_ccx(ca, cb, target).map_err(err_to_js)
    }
    pub fn apply_cswap(&mut self, control: usize, a: usize, b: usize) -> Result<(), JsValue> {
        self.inner.apply_cswap(control, a, b).map_err(err_to_js)
    }

    // --- 导出 ---
    /// 概率分布 → Float64Array(长度 2^n)
    ///
    /// `Vec<f64>` 返回值由 wasm-bindgen 自动转 `Float64Array`,无需 js_sys。
    pub fn probabilities(&self) -> Result<Vec<f64>, JsValue> {
        let mut buf = vec![0.0; self.inner.len()];
        self.inner.probabilities_into(&mut buf).map_err(err_to_js)?;
        Ok(buf)
    }

    /// 状态向量实部 → Float64Array(SoA 布局,长度 2^n)
    pub fn state_reals(&self) -> Result<Vec<f64>, JsValue> {
        let mut re = vec![0.0; self.inner.len()];
        let mut im = vec![0.0; self.inner.len()];
        self.inner.copy_state_into(&mut re, &mut im).map_err(err_to_js)?;
        Ok(re)
    }

    /// 状态向量虚部 → Float64Array(SoA 布局,长度 2^n)
    pub fn state_imags(&self) -> Result<Vec<f64>, JsValue> {
        let mut re = vec![0.0; self.inner.len()];
        let mut im = vec![0.0; self.inner.len()];
        self.inner.copy_state_into(&mut re, &mut im).map_err(err_to_js)?;
        Ok(im)
    }

    // --- 测量 ---
    pub fn collapse_qubit(&mut self, qubit: usize, u: f64) -> Result<WasmCollapseResult, JsValue> {
        self.inner.collapse_qubit(qubit, u)
            .map(|r| WasmCollapseResult { outcome: r.outcome, probability: r.probability })
            .map_err(err_to_js)
    }
}

fn err_to_js(e: QscError) -> JsValue {
    JsValue::from(e.to_string())
}
```

**关键设计点**:
- `QsimState.inner` 是私有字段,JS 侧只看到方法,不看到 `State` 内部布局
- `probabilities()` / `state_reals()` / `state_imags()` 内部分配 `Vec<f64>`,调核心 `_into` 方法,返回 `Vec<f64>`。wasm-bindgen 自动转 `Float64Array` — **无需 `js_sys` 依赖**
- `state()` 拆成 `state_reals()` + `state_imags()`:避免用 `js_sys::Array` 打包两个 typed array。JS 侧 `const re = s.state_reals(); const im = s.state_imags()` — 两次调用,零依赖。这是对 grill Q5 决策的修正:Q5 基于"`Float64Array` 在 prelude 里"的错误前提,实际不在
- 所有 `apply_*` 是 `.map_err(err_to_js)` 一行,模式统一
- `err_to_js` 提取为独立函数,避免每处写 `.map_err(|e| JsValue::from(e.to_string()))`
- `#[wasm_bindgen(constructor)]` 让 JS 侧 `new QsimState(n)` 直接调 `QsimState::new`
- `use crate::{State, CollapseResult, QscError}` — 走 lib.rs 的 `pub use` 重导出,不直接访问私有 `mod state` / `mod error`

**`js_sys` 依赖回避**:`wasm-bindgen` 官方文档确认 `Vec<f64>` / `Box<[f64]>` 返回值自动转 `Float64Array`(TypedArray)。`probabilities` / `state_reals` / `state_imags` 都返回 `Vec<f64>`,不需要 `js_sys::Float64Array`。`state()` 拆成两个方法避免 `js_sys::Array`。整个桥层只用 `wasm_bindgen` 一个依赖。

### Step 4: 构建与验证

1. `cargo install wasm-pack`(若未安装)
2. `cargo test` → 55/55(native 回归)
3. `cargo run --release --example verify_gates` → 60/60(native 回归)
4. `wasm-pack build --target web --release` → 产出 `pkg/`(SC1)
5. Node.js 烟雾测试(SC2-SC5)

### Step 5: Node.js 烟雾测试

新建 `tests/wasm_smoke.mjs`(不纳入 Rust 测试,独立运行):

```javascript
import init, { QsimState } from '../pkg/qsim_core.js';
import assert from 'assert';

await init();  // 加载 wasm

// SC2: 浮点容差
const s = new QsimState(2);
s.apply_h(0);
s.apply_cx(0, 1);
const probs = s.probabilities();
const expected = [0.5, 0, 0, 0.5];
for (let i = 0; i < 4; i++) {
    assert.ok(Math.abs(probs[i] - expected[i]) < 1e-12, `probs[${i}] = ${probs[i]}, expected ${expected[i]}`);
}

// SC3: 浮点容差
const re = s.state_reals();
const im = s.state_imags();
const sqrt2_inv = Math.SQRT1_2;
const expected_re = [sqrt2_inv, 0, 0, sqrt2_inv];
const expected_im = [0, 0, 0, 0];
for (let i = 0; i < 4; i++) {
    assert.ok(Math.abs(re[i] - expected_re[i]) < 1e-12, `re[${i}] = ${re[i]}`);
    assert.ok(Math.abs(im[i] - expected_im[i]) < 1e-12, `im[${i}] = ${im[i]}`);
}

// SC4: 测量塌缩
const result = s.collapse_qubit(0, 0.3);  // u < 0.5 → outcome 0
assert.equal(result.outcome, 0);
assert.ok(result.probability > 0 && result.probability <= 1);

// SC5: 错误传递
assert.throws(() => s.apply_h(10), /qubit index is out of range/);

console.log('All smoke tests passed.');
```

运行:`node tests/wasm_smoke.mjs`

## Implementation Units

### Unit 1: Cargo.toml 加 wasm-bindgen 依赖
- **File**: `Cargo.toml`
- **Change**: 加 `[target.'cfg(target_arch = "wasm32")'.dependencies] wasm-bindgen = "0.2"`
- **Risk**: 无 — target-specific,native 不拉取
- **Dependencies**: None

### Unit 2: lib.rs 加 wasm 模块声明
- **File**: `src/lib.rs`
- **Change**: 加 `#[cfg(target_arch = "wasm32")] pub mod wasm;`
- **Risk**: 无 — native 下模块不存在
- **Dependencies**: Unit 1

### Unit 3: src/wasm.rs 桥层实现
- **File**: `src/wasm.rs`(新建)
- **Change**: `QsimState` + `WasmCollapseResult` + 18 门导出 + probabilities + state_reals + state_imags + collapse_qubit。只依赖 `wasm_bindgen`,不依赖 `js_sys`
- **Risk**: 低 — 桥层纯包装,核心零改动;`wasm_bindgen` 类型映射是标准用法
- **Dependencies**: Unit 2

### Unit 4: 构建与 native 回归验证
- **Commands**: `cargo test`, `verify_gates`, `wasm-pack build --target web --release`
- **Dependencies**: Units 1-3

### Unit 5: Node.js 烟雾测试
- **File**: `tests/wasm_smoke.mjs`(新建)
- **Commands**: `node tests/wasm_smoke.mjs`
- **Dependencies**: Unit 4(`pkg/` 产出)

## Test Scenarios

### Correctness — native 回归

- **TS1**: `cargo test` → 55/55
- **TS2**: `cargo run --release --example verify_gates` → 60/60

### Build — wasm-pack

- **TS3**: `wasm-pack build --target web --release` → `pkg/` 目录产出,含 `.wasm` + `.js` + `.d.ts`

### Smoke — Node.js

- **TS4**: 贝尔态概率 `[0.5, 0, 0, 0.5]`
- **TS5**: 状态向量 `[1/√2, 0, 0, 1/√2]` + 零虚部(浮点容差 1e-12)
- **TS6**: `collapse_qubit` 返回 `{outcome, probability}`
- **TS7**: `apply_h(10)` throws `Error("qubit index is out of range")`

## Decision Log

1. **wasm-bindgen 而非裸 cdylib**: `State` 的 buffer-based API 在裸 cdylib 下要手动管理 wasm 内存,`wasm-bindgen` 自动处理 `Vec<f64>` → `Float64Array`
2. **新建 wasm.rs**: 桥层独立,核心零改动,与 `ffi.rs` 对称
3. **SoA 返回 → 拆两方法**: 原计划 `state()` 返回 `[re, im]` 需 `js_sys::Array`。改为 `state_reals()` + `state_imags()` 各返回 `Vec<f64>`(wasm-bindgen 自动转 `Float64Array`)。免 `js_sys` 依赖。修正 grill Q5 — 其基于"`Float64Array` 在 prelude"的错误前提
4. **Result<_, JsValue>**: 标准错误传递,回避 `panic=abort` 问题,无需 panic hook
5. **桥层 WasmCollapseResult**: 核心类型不加 wasm_bindgen 属性
6. **--target web**: 最通用 ES module 输出
7. **Node.js 烟雾测试**: 不引入 `wasm-bindgen-test`,一个 `test.mjs` 足够验证全链路

## Dependencies / Risks

| Risk | Likelihood | Mitigation |
|:-----|:----------:|:----------|
| `wasm-pack` 安装失败 | Low | `cargo install wasm-pack` 标准安装 |
| `Vec<f64>` 返回类型映射问题 | Low | wasm-bindgen 官方文档确认 `Vec<f64>` → `Float64Array`,标准用法 |
| `state_reals`/`state_imags` 两次调用效率 | Low | 两次 `copy_state_into` memcpy,2^n f64;可接受。若需优化将来加 `state()` 返回 `js_sys::Array` |

## Success Criteria

- [ ] SC1: `wasm-pack build --target web --release` 成功,产出 `pkg/`
- [ ] SC2: 贝尔态概率 `[0.5, 0, 0, 0.5]`(浮点容差 1e-12)
- [ ] SC3: 状态向量 `[1/√2, 0, 0, 1/√2]` + 零虚部(浮点容差 1e-12)
- [ ] SC4: `collapse_qubit` 返回 `{outcome, probability}`
- [ ] SC5: `apply_h(10)` throws 正确错误消息
- [ ] SC6: native `cargo test` 55/55 + `verify_gates` 60/60
