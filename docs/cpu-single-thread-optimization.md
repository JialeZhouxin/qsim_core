# CPU 单线程量子态矢量模拟器优化路径

> 目标：在纯 CPU、单线程约束下，最大化 `qsim_core` 状态矢量模拟器的性能。
> 基准：当前实现使用 SoA (Structure-of-Arrays) 存储 `f64` 实部/虚部数组，通过索引遍历执行门操作。

---

## 1. 当前性能特征分析

### 1.1 代码结构

```
State: { num_qubits, reals: Vec<f64>, imags: Vec<f64> }  // SoA 布局
门操作模式: for_each_zero_target_pair_block(target, |state, i, j| { ... })
```

### 1.2 关键性能瓶颈

| 问题 | 影响 | 位置 |
|------|------|------|
| 索引计算开销 | 每次迭代计算 `base \| offset`, `i \| mask` | `for_each_zero_target_pair_block` |
| 内存访问模式 | `reals`/`imags` 分离访问，非连续 | `apply_h`, `apply_matrix1` |
| 分支预测失败 | `if idx & mask != 0` 在 `apply_z`, `apply_cz` | 条件遍历 |
| 函数调用开销 | `Complex::mul`/`add` 每次创建新对象 | `apply_matrix1`, `apply_matrix2` |
| 缓存未命中 | 大状态矢量（20 qubit = 16MB）超出 L3 | 大规模模拟 |

---

## 2. 优化层级与路径

### Level 1: 算法级优化（最大收益）

#### 2.1.1 门融合 (Gate Fusion)

**原理**：将相邻的单量子比特门合并为单个矩阵乘法，减少状态矢量遍历次数。

```
当前: apply_h(q0) → apply_rz(q0, θ) → apply_rx(q0, φ)
      = 3 次完整状态遍历
优化: 预计算 M = Rx(φ) · Rz(θ) · H
      = 1 次完整状态遍历
收益: 3x 减少内存带宽
```

**实现要点**：
- 维护一个按 qubit 索引的待处理门队列
- 当队列中门矩阵乘积维度超过阈值（如 2-qubit）时，flush 执行
- 2-qubit 门天然阻断同 qubit 的融合

**参考**：Qiskit `GateFusion`, QuEST `compactUnitary`

#### 2.1.2 特殊门专用路径 (Specialized Kernels)

当前 `apply_matrix1` 是通用 2x2 矩阵，但大多数门有稀疏结构：

| 门 | 矩阵特征 | 优化 |
|---|---|---|
| X | 置换矩阵 | `swap` 无需乘法 |
| Z | 对角相位 | 仅需 `re *= -1`, `im *= -1` |
| S/T | 纯相位旋转 | 避免完整复数乘法 |
| H | 实对称 | 利用 `a+b`, `a-b` 减少运算 |
| Rx/Ry/Rz | 含三角函数 | 预计算 `cos`, `sin`，避免门内重复计算 |

**当前已实现部分特殊路径**，但 `apply_matrix1` 通用路径仍有优化空间：
- 内联 `Complex` 操作，消除函数调用和临时对象
- 手动展开复数乘法为 4 个 `f64` 运算

#### 2.1.3 遍历模式优化

**当前问题**：`for_each_zero_target_pair_block` 使用闭包回调，增加间接调用开销。

**优化方向**：
```rust
// 当前：闭包回调
self.for_each_zero_target_pair_block(target, |state, i, j| { ... });

// 优化：内联循环，消除闭包
let mask = 1usize << target;
let block = mask << 1;
for base in (0..len).step_by(block) {
    for offset in 0..mask {
        let i = base | offset;
        let j = i | mask;
        // 直接内联门逻辑
    }
}
```

**更高阶优化**：针对特定 target 位置使用不同遍历策略
- `target = 0`：连续内存访问，可用 SIMD
- `target = n-1`（最高位）：大步长访问，缓存不友好
- 可考虑 qubit 重排序（qubit reordering）优化访问模式

---

### Level 2: SIMD 向量化（高收益，需平台适配）

#### 2.2.1 SSE/AVX/AVX-512 复数运算

**原理**：`f64x2` 可存储 `(re, im)` 复数对，AVX 一次处理 4 个复数。

**适用场景**：
- `apply_z`：对 `|1>` 分支批量取反
- `apply_h`：批量计算 `(a+b)/√2`, `(a-b)/√2`
- `apply_matrix1`：批量 2x2 矩阵-向量乘法

**Rust 实现路径**：
```rust
// 方案 A: 使用 std::simd (nightly 或 rust 1.72+ stable)
use std::simd::*;

// 方案 B: 使用 packed_simd 或 simdeez 库
// 方案 C: 手写 intrinsics（最可控，最繁琐）
```

**AVX-512 特殊收益**：
- 512-bit 寄存器一次处理 8 个 `f64`
- 复数乘法可用 `vfmsubadd` 指令优化
- 但需考虑频率下降（AVX-512 throttle）

#### 2.2.2 SoA → AoSoA (Array-of-Structure-of-Arrays)

**问题**：当前 SoA 布局下，同时访问 `reals[i]` 和 `imags[i]` 需要两个独立加载指令。

**优化**：将数据组织为 `(re0, im0, re1, im1, ...)` 交错块：
```
当前 SoA:  [r0, r1, r2, r3, ...] [i0, i1, i2, i3, ...]
优化 AoSoA: [r0, i0, r1, i1, r2, i2, r3, i3, ...]  // 每 256/512 bit 一个块
```

**收益**：单个 SIMD 加载指令获取复数对，减少 50% 加载指令。

**代价**：需要重写所有门操作的数据访问模式。

#### 2.2.3 自动向量化友好代码

即使不使用显式 SIMD，也可通过编译器自动向量化：

```rust
// 向量化友好模式
for i in (0..len).step_by(2) {
    let re0 = reals[i];
    let im0 = imags[i];
    let re1 = reals[i + 1];
    let im1 = imags[i + 1];
    // 无分支、无函数调用、连续访问
}
```

**检查向量化**：`RUSTFLAGS="-C opt-level=3 -C target-cpu=native" cargo build` 后使用 `objdump -d` 查看是否生成 `vmovupd`, `vfmadd` 等指令。

---

### Level 3: 内存层次优化（中等收益）

#### 2.3.1 缓存分块 (Cache Blocking / Tiling)

**问题**：20 qubit 状态矢量 = 16MB (2 × 2²⁰ × 8 bytes)，超过典型 L3 缓存。

**方案**：将大状态矢量分块处理，使每块 fits in L1/L2：

```rust
const BLOCK_SIZE: usize = 4096; // 适配 L1 cache

for block_start in (0..len).step_by(BLOCK_SIZE) {
    let block_end = (block_start + BLOCK_SIZE).min(len);
    // 在 block 内执行门操作
    // 确保 block 内数据被多次复用
}
```

**适用场景**：
- 多门序列作用于相同或邻近 qubit
- 2-qubit 门需要访问 4 个索引位置

#### 2.3.2 预取 (Software Prefetching)

```rust
// 在循环中显式预取下一个 block 的数据
#[cfg(target_arch = "x86_64")]
unsafe fn prefetch<T>(ptr: *const T) {
    std::arch::x86_64::_mm_prefetch(
        ptr as *const i8,
        std::arch::x86_64::_MM_HINT_T0
    );
}
```

**注意**：现代 CPU 硬件预取通常足够，软件预取可能适得其反。需 benchmark 验证。

#### 2.3.3  Huge Pages

**原理**：减少 TLB miss，对 >16MB 状态矢量有明显收益。

**Rust 实现**：
```rust
// 使用 mmap 分配 huge pages (Linux)
// Windows: VirtualAlloc 配合 MEM_LARGE_PAGES
```

---

### Level 4: 编译器与链接优化（低风险，确定收益）

#### 2.4.1 Profile-Guided Optimization (PGO)

```bash
# 1. 编译 instrumented 版本
cargo build --release --target=x86_64-unknown-linux-gnu

# 2. 运行 benchmark 生成 profile
./target/release/examples/bench --repeats 20

# 3. 用 profile 重新编译
# Rust 目前需 LLVM 工具链支持
```

**预期收益**：5-15% 性能提升，尤其对分支密集代码。

#### 2.4.2 Link-Time Optimization (LTO)

当前 `Cargo.toml` 已配置：
```toml
[profile.release]
codegen-units = 1  # 全程序单 codegen unit
lto = "thin"       # 可改为 "fat" 获得更强优化
```

**建议**：尝试 `lto = true`（fat LTO），可能增加编译时间但提升运行时性能。

#### 2.4.3 编译目标调优

```toml
[profile.release]
panic = "abort"     # 已配置，消除 unwind 开销
opt-level = 3       # 默认
# 增加：
codegen-units = 1
lto = "fat"
```

**运行时调优**：
```bash
# 针对特定 CPU 架构编译
RUSTFLAGS="-C target-cpu=native" cargo build --release

# 或使用具体微架构
RUSTFLAGS="-C target-cpu=skylake-avx512" cargo build --release
```

---

### Level 5: 数值与算法微调（小收益，累积可观）

#### 2.5.1 循环展开 (Loop Unrolling)

```rust
// 手动展开内层循环
for base in (0..len).step_by(block) {
    let mut offset = 0;
    while offset + 4 <= mask {
        // 处理 4 对元素
        let i0 = base | offset;
        let i1 = base | (offset + 1);
        let i2 = base | (offset + 2);
        let i3 = base | (offset + 3);
        // ...
        offset += 4;
    }
    // 处理剩余元素
}
```

#### 2.5.2 强度削减 (Strength Reduction)

```rust
// 当前：每次迭代计算 i | mask
let i = base | offset;
let j = i | mask;

// 优化：j = i + mask (当 mask 是 2^k 且 offset < mask 时)
let i = base | offset;
let j = i + mask;  // 可能更快，取决于架构
```

#### 2.5.3 分支消除

```rust
// 当前 apply_z: if idx & mask != 0 { ... }
// 优化：使用位运算或查找表消除分支
let sign = ((idx & mask) != 0) as f64 * -2.0 + 1.0; // 0→1, 1→-1
reals[idx] *= sign;
```

**注意**：此优化可能反而更慢，需 benchmark。现代 CPU 分支预测对规律模式很有效。

---

## 3. 具体优化实施建议（按优先级排序）

### Phase 1: 低 hanging fruit（1-2 天）

1. **内联 `Complex` 操作**
   - 将 `apply_matrix1`/`apply_matrix2` 中的 `Complex::mul`/`add` 手动展开
   - 消除临时 `Complex` 对象分配

2. **优化 `for_each_zero_target_pair_block`**
   - 将闭包回调改为宏或内联函数
   - 消除闭包捕获和间接调用开销

3. **编译器调优**
   - 尝试 `lto = "fat"`
   - 使用 `RUSTFLAGS="-C target-cpu=native"`

### Phase 2: 算法优化（3-5 天）

4. **实现门融合 (Gate Fusion)**
   - 在 `State` 外增加 `Circuit` 层
   - 按 qubit 分组缓存门，flush 时执行融合矩阵

5. **特殊门进一步优化**
   - `apply_z`：SIMD 批量取反
   - `apply_h`：SIMD 批量 `(a+b)/√2`

### Phase 3: SIMD 向量化（5-10 天）

6. **评估 SIMD 方案**
   - 测试 `std::simd` (portable_simd)
   - 或 `packed_simd_2` crate
   - 手写 AVX2 intrinsics 作为 fallback

7. **数据布局实验**
   - 保持 SoA 但优化访问模式
   - 或尝试 AoSoA 对 SIMD 友好

### Phase 4: 高级优化（视需求）

8. **缓存分块**
   - 对 >20 qubit 场景实现 tiling

9. **PGO**
   - 建立 PGO 编译流程

10. **Huge Pages**
    - 对大规模模拟分配 huge pages

---

## 4. 参考资源

### 量子模拟器实现参考

| 项目 | 语言 | 特点 |
|------|------|------|
| [QuEST](https://github.com/QuEST-Kit/QuEST) | C | 业界标准，OpenMP/MPI/GPU，高度优化 |
| [Qiskit Aer](https://github.com/Qiskit/qiskit-aer) | C++ | 门融合、AVX、Thrust |
| [ProjectQ](https://github.com/ProjectQ-Framework/ProjectQ) | C++ | 编译器式优化，门融合 |
| [qsim](https://github.com/quantumlib/qsim) | C++ | Google 出品，SSE/AVX，门融合 |
| [Quantum++](https://github.com/softwareQinc/qpp) | C++ | 现代 C++，表达式模板 |

### 关键论文

1. **"Massively Parallel Quantum Computer Simulator, Eleven Years Later"** (2023)
   - 最新量子模拟器优化综述

2. **"qsim: A C++ library for quantum circuit simulation"** (Google, 2020)
   - 门融合、AVX 优化细节

3. **"Quantum Circuit Optimization via Hilbert Space Exploration"**
   - 编译器级优化技术

### Rust SIMD 资源

- [`std::simd`](https://doc.rust-lang.org/std/simd/index.html) - Portable SIMD (stable since Rust 1.72)
- [`packed_simd_2`](https://crates.io/crates/packed_simd_2) - 更成熟的 SIMD 库
- [`simdeez`](https://crates.io/crates/simdeez) - 运行时 SIMD 选择

---

## 5. 验证与 Benchmark 策略

每项优化必须验证：

```bash
# 基准测试
cargo run --release --example bench -- --repeats 20 --csv benchmark-results/optimized.csv

# 对比原始实现
cargo run --release --example bench -- --repeats 20 --csv benchmark-results/baseline.csv

# 关键指标
# 1. median_ms (主要)
# 2. ns_per_amplitude (归一化指标)
# 3. amp/sec (吞吐量)
```

**必须保持**：
- 所有现有单元测试通过
- 数值精度不变（`f64` 误差 < 1e-12）
