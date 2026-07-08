# qsim_mvp — qsim_core → mvp_qcp 兼容适配层计划

> 决策日期：2025-07-08
> 干系项目：qsim_core (本地模拟核心)、mvp_qcp (量子计算云平台前端)

## 目标

在 **不改变 qsim_core 核心架构** 的前提下，通过一个薄适配层 crate (`qsim_mvp`) 将 Rust statevector 模拟器编译为 WASM，替换 mvp_qcp 前端 Web Worker 中纯 TypeScript 的模拟引擎。

- **不做**: 替换后端 Qibo、GPU、噪声、RNG、线程池
- **做**: 补 5 个缺门、批处理 WASM 入口、mvp_qcp 输出格式对齐

---

## 技术决策（9 项已对齐）

| # | 问题 | 结论 |
|---|---|---|
| 1 | 新项目与 qsim_core 的关系 | Cargo path 依赖 `qsim_core = { path = "../simulator" }`，不 fork |
| 2 | 产物形态 | 纯 Rust WASM crate + wasm-bindgen，mvp_qcp 直接 import |
| 3 | 缺门策略 | core 补 5 个（sx/sy/i/ch/ccz）；适配层用 Matrix1/Matrix2 或展开处理其余 6 个（u/p/cp/rxx/ryy/rzz/rzx/m） |
| 4 | 批处理 API 形状 | `pub fn simulate(json: &str) -> Result<String, JsValue>` — JSON 字符串管道 |
| 5 | 新项目位置 | `E:\02_Projects\Quantum_Computing\Simulator_Project\qsim_mvp\` |
| 6 | mvp_qcp 前端改动 | 删除 simulation-core.ts + simulation-controlled.ts；重写 worker 调 WASM；去掉 Worker；保留 scheduler/use-workbench-simulation/complexity-guard |
| 7 | WASM 量子位上限 | **14 qubits** — 256KB 内存安全，纯串行可接受 |
| 8 | 构建产物发布 | wasm-pack → 手动打 tag → GitHub Release 上传 .tgz；mvp_qcp 手动下载 |
| 9 | CI 自动化 | 阶段 0 手动触发；稳定后切 GitHub Actions 全自动 |

---

## 执行计划

### 阶段 1: qsim_core 核心补门（改动量：小）

**文件**: `simulator/src/state.rs` + `simulator/src/gate.rs` + `simulator/src/wasm.rs` + `include/qsim_core.h`

新增 5 个门：

| Gate | 类型 | 矩阵表示 | 实现方式 |
|---|---|---|---|
| `sx` (√X) | 单比特 | `[[0.5+0.5i, 0.5-0.5i], [0.5-0.5i, 0.5+0.5i]]` | 固定矩阵单量子位门 |
| `sy` (√Y) | 单比特 | `[[1/√2, -1/√2], [1/√2, 1/√2]]` | 固定矩阵单量子位门 |
| `i` (Identity) | 单比特 | `[[1, 0], [0, 1]]` | 空操作或固定矩阵 |
| `ch` (Controlled-H) | 双比特受控 | 受控 Hadamard | 复用 apply_controlled_single_qubit_matrix + H 矩阵 |
| `ccz` (Controlled-Controlled-Z) | 三比特 | CCZ 6×6 分解 | 类似 Toffoli 模式：H(t) + CCX(ca,cb,t) + H(t) 展开 |

变更清单：
1. `gate.rs`: 枚举增加 `Sx`, `Sy`, `I`, `CH`, `CCZ` 变体
2. `state.rs`: 增加 `apply_sx()`, `apply_sy()`, `apply_i()`, `apply_ch()`, `apply_ccz()`
3. `wasm.rs`: 增加对应 `#[wasm_bindgen]` 方法
4. `lib.rs`: 导出新门枚举变体
5. `include/qsim_core.h`: 声明新 C ABI 函数
6. `python/qsim_core/core.py`: 增加对应 Gate 工厂方法

**验证**: `cargo test` 全部通过；`cargo run --example verify_gates` 新门恒等式检查通过。

---

### 阶段 2: 新建 `qsim_mvp` 适配层 crate（改动量：中）

**路径**: `E:\02_Projects\Quantum_Computing\Simulator_Project\qsim_mvp\`

#### 2.1 Cargo.toml

```toml
[package]
name = "qsim_mvp"
version = "0.1.0"
edition = "2024"
description = "WASM adapter layer for qsim_core → mvp_qcp compatibility"

[lib]
crate-type = ["cdylib"]

[dependencies]
qsim_core = { path = "../simulator", default-features = false }
wasm-bindgen = "0.2"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

#### 2.2 源文件结构

```
qsim_mvp/
  src/
    lib.rs         # WASM 入口 + simulate() 函数
    model.rs       # CircuitModel/CircuitOp 反序列化结构体 (serde)
    dispatch.rs    # gate 名 → qsim_core 门调用分发逻辑
    format.rs      # 结果转 SimulationAnalysis JSON
```

#### 2.3 `simulate(json: &str) -> String` 流程

```
JSON 输入 (CircuitModel)
  → serde_json::from_str()
  → 验证 num_qubits ≤ 14
  → State::new_zero(num_qubits)
  → 按 layer 排序 operations
  → for each op:
      ├── sx/sy/i/ch/ccz  → 直接调用 core apply_*()
      ├── x/y/z/h/s/sd/t/td/rx/ry/rz/cx/cy/cz/swap/ccx/cswap → 直接调用 core apply_*()
      ├── p  → 映射到 apply_rz(target, theta)
      ├── u  → 构造 Matrix1 {real, imag} → apply_matrix1()
      ├── cp → 展开为 rz+cx+rz+cx+rz
      ├── rxx/ryy/rzz/rzx → 构造 Matrix2 {real, imag} → apply_matrix2()
      └── m  → 批处理 collapse（按概率分布采样）
  → 提取 probabilities / blochVectors / statevector
  → 格式化为 {"probabilities": {"00": 0.5, ...}, "blochVectors": [...], "statevector": {"00": {"real": ..., "imag": ...}, ...}}
  → serde_json::to_string()
```

#### 2.4 适配层门映射表

| mvp_qcp gate | 目标 qsim_core 调用 |
|---|---|
| `i` | `state.apply_i(target)` (新增) |
| `x` | `state.apply_x(target)` |
| `y` | `state.apply_y(target)` |
| `z` | `state.apply_z(target)` |
| `h` | `state.apply_h(target)` |
| `sx` | `state.apply_sx(target)` (新增) |
| `sy` | `state.apply_sy(target)` (新增) |
| `s` | `state.apply_s(target)` |
| `sdg` | `state.apply_sd(target)` |
| `t` | `state.apply_t(target)` |
| `tdg` | `state.apply_td(target)` |
| `rx` | `state.apply_rx(target, theta)` |
| `ry` | `state.apply_ry(target, theta)` |
| `rz` | `state.apply_rz(target, theta)` |
| `p` | `state.apply_rz(target, lambda)` (别名) |
| `u` | `state.apply_matrix1(target, &matrix)` → 构造 U3 矩阵 |
| `cx` | `state.apply_cx(control, target)` |
| `cy` | `state.apply_cy(control, target)` |
| `cz` | `state.apply_cz(control, target)` |
| `ch` | `state.apply_ch(control, target)` (新增) |
| `cp` | 展开：`rz(λ/2) + cx + rz(-λ/2) + cx + rz(λ/2)` |
| `swap` | `state.apply_swap(a, b)` |
| `cswap` | `state.apply_cswap(control, a, b)` |
| `ccx` | `state.apply_ccx(ca, cb, target)` |
| `ccz` | `state.apply_ccz(ca, cb, target)` (新增) |
| `rxx` | `state.apply_matrix2(q0, q1, &matrix)` → 构造 RXX 矩阵 |
| `ryy` | `state.apply_matrix2(q0, q1, &matrix)` → 构造 RYY 矩阵 |
| `rzz` | `state.apply_matrix2(q0, q1, &matrix)` → 构造 RZZ 矩阵 |
| `rzx` | `state.apply_matrix2(q0, q1, &matrix)` → 构造 RZX 矩阵 |
| `m` | 遍历所有 qubit，按概率分布 `collapse_qubit()`，收集结果 bitstring |

#### 2.5 输出格式（与 mvp_qcp `SimulationAnalysis` 对齐）

```json
{
  "probabilities": { "00": 0.5, "01": 0.5, "10": 0.0, "11": 0.0 },
  "blochVectors": [
    { "x": 1.0, "y": 0.0, "z": 0.0 },
    { "x": 0.0, "y": 0.0, "z": 1.0 }
  ],
  "statevector": {
    "00": { "real": 0.7071067811865476, "imag": 0.0 },
    "01": { "real": 0.7071067811865476, "imag": 0.0 },
    "10": { "real": 0.0, "imag": 0.0 },
    "11": { "real": 0.0, "imag": 0.0 }
  }
}
```

---

### 阶段 3: mvp_qcp 前端改动（改动量：中）

**仓库**: `E:\02_Projects\quantuncloudplatform\mvp_qcp\`

#### 3.1 WASM 产物集成

1. 将 qsim_mvp 的 `pkg/` 内容放入 `frontend/src/wasm/`
2. 或在 `package.json` 加 script 从 GitHub Release 下载

#### 3.2 文件变更

| 文件 | 操作 | 说明 |
|---|---|---|
| `simulation-core.ts` | **删除** | 521 行纯 TS 门实现，全部由 WASM 替代 |
| `simulation-controlled.ts` | **删除** | 126 行受控门原语 |
| `simulation-worker.ts` | **删除** | 不再需要 Worker |
| `simulation-client.ts` | **删除** | 不再需要 Worker 管理 |
| `scheduler.ts` | **保留+微调** | 去掉 Worker 管理，取消机制改为 Promise 竞态 |
| `use-workbench-simulation.ts` | **保留+微调** | 调用路径从 worker.run() 改为 wasm.simulate() |
| `complexity-guard.ts` | **保留+调整** | `MAX_QUBITS` 从 10 改为 14 |
| `constants.ts` | 修改 | `LOCAL_SIM_MAX_QUBITS = 14` |
| `vite.config.ts` | 修改 | 添加 WASM import 支持 |

#### 3.3 删除后的新调用链路

```
use-workbench-simulation.ts
  → scheduler.ts (保留: debounce 200ms + LRU 32 + 超时 1s)
    → qsim_mvp.simulate(circuitJson)
  → probability-filter.ts (保留)
  → complexity-guard.ts (保留，上限 14)
```

#### 3.4 scheduler.ts 调整要点

- 去掉 `SimulationWorkerClient`、`createSimulationWorker`、`worker.terminate()`
- 取消机制从 `AbortController + worker.terminate()` 改为简单的版本号比较 + Promise 竞态
- `runner` 改为直接调用 WASM `simulate()` 函数
- 保留：debounce、LRU 缓存、超时、stale 检测

---

### 阶段 4: 构建与发布流程

#### 4.1 qsim_mvp 构建

```bash
cd E:\02_Projects\Quantum_Computing\Simulator_Project\qsim_mvp
wasm-pack build --target web --release
# 产物在 pkg/ 目录
```

#### 4.2 发布流程 (阶段 0: 手动)

1. 开发者修改源码 → `wasm-pack build --release` → 本地验证
2. `git tag v0.1.0` → `git push --tags`
3. GitHub Actions 自动：`wasm-pack build` → 打包 `pkg/` → 上传 Release asset (`qsim_mvp-v0.1.0.tgz`)
4. mvp_qcp 开发者下载 `.tgz` → 解压到 `frontend/src/wasm/`

#### 4.3 版本管理

- qsim_mvp 版本号与 qsim_core 独立
- qsim_mvp 的 `Cargo.toml` 中 `qsim_core = { path = "..." }` pin 到本地路径
- mvp_qcp 前端 `import { simulate } from "./wasm/qsim_mvp.js"` 由开发者手动更新

---

## 兼容性风险矩阵

| # | 风险项 | 缓解措施 |
|---|---|---|
| 1 | WASM 无 Rayon 并行，14 qubit 以上性能下降 | 上限写死在 14；若需更高，后续可加 web workers 分块 |
| 2 | `rxx/ryy/rzz/rzx` 矩阵构造错误 | 用 verify_gates 的矩阵恒等式验证 |
| 3 | mvp_qcp 的 `CircuitModel` 结构与我输入的 JSON 不一致 | 以 `frontend/src/features/circuit/model/types.ts` 为准，serde 重命名 field |
| 4 | 布洛赫向量计算差异（浮点精度） | 单元测试覆盖 tolerance 1e-10 |
| 5 | qsim_core core 改动引入回归 | 跑现有 `cargo test` + `verify_gates` |

---

## 后续迭代（阶段 5+，不在当前范围）

1. GitHub Actions 全自动 CI（push → build → test → release）
2. mvp_qcp CI 自动拉取最新 WASM Release
3. 采样模式（`circuit(nshots=N)`）的多样本采样
4. 将 qsim_mvp 发布到私有 npm registry
5. 前端量子位上限动态检测（基于可用内存而非硬编码）
6. 与 mvp_qcp 后端的 `statevector_exact` 模式对齐输出格式
