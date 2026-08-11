# 量子态向量模拟 CPU 优化参考手册

> 一份面向 `qsim_core` 及其他单线程纯 CPU 态向量模拟器的优化技术综述。
> 目标读者：需要理解"从哪些方向压榨性能"的开发者。
> 与 `optimization-roadmap.md` 的区别：本文件是知识参考，而非当前代码的具体 TODO 列表。

---

## 目录

1. [问题模型：态向量模拟的计算特征](#1-问题模型态向量模拟的计算特征)
2. [内存层次优化](#2-内存层次优化)
3. [计算优化](#3-计算优化)
4. [算法级优化](#4-算法级优化)
5. [编译期优化](#5-编译期优化)
6. [测量与塌缩优化](#6-测量与塌缩优化)
7. [性能分析方法论](#7-性能分析方法论)
8. [参考文献与项目对标](#8-参考文献与项目对标)

---

## 1. 问题模型：态向量模拟的计算特征

### 1.1 核心运算

对于一个 n 量子比特的系统，态向量是 `2^n` 个复振幅的数组。每次应用一个门操作，本质上是一个**稀疏矩阵 × 稠密向量**的乘法。

| 门类型 | 矩阵维度 | 非零元素 | 更新模式 | 影响振幅数 |
|--------|---------|---------|---------|-----------|
| 单比特 | 2×2 | 4 | 成对更新 | 每对 2 个，共 N/2 对 |
| 双比特 | 4×4 | 16 | 四元组更新 | 每组 4 个，共 N/4 组 |
| 对角单比特 (Z,S,T) | 2×2 | 2 | 逐元素缩放 | N/2 个 |
| 对角双比特 (CZ) | 4×4 | 4 | 逐元素缩放 | N/4 个 |

其中 `N = 2^n`。

### 1.2 访存模式特征

- **步长访问（stride access）**：应用门到 qubit `k` 时，需要访问间隔为 `2^k` 的振幅对/组
- **低计算密度**：每个加载的浮点数只做 O(1) 次运算，受限于内存带宽而非 ALU
- **顺序但非连续**：对低比特的门，访问几乎是连续的（步长 1）；对高比特的门，步长很大
- **可预测的遍历模式**：可以通过嵌套循环完全消除条件分支

### 1.3 性能瓶颈分级

| 瓶颈 | 典型场景 | 标识方法 |
|------|---------|---------|
| **内存带宽** | 单比特门，低 qubit | `perf stat -e cache-misses,branch-misses` |
| **延迟（依赖链）** | Rx/Ry/Rz 中的 `cos`/`sin` | 看 CPI 和停顿周期 |
| **分支预测失败** | 条件式遍历的实现 | `perf stat -e branch-misses` |
| **函数调用开销** | Complex::mul/add 未内联 | 看 hot loop 的 asm |

---

## 2. 内存层次优化

### 2.1 布局选择：SoA vs AoS

```text
AoS (Array of Structures):    [re, im, re, im, re, im, ...]
SoA (Structure of Arrays):    [re, re, re, ...]  +  [im, im, im, ...]
```

**当前项目采用 SoA**（`reals: Vec<f64>`, `imags: Vec<f64>`），这是正确的选择，原因：

| 特性 | SoA | AoS |
|------|-----|-----|
| 同时读实部虚部 | 需两个 cache line | 一个 cache line |
| SIMD 打包 | 实部虚部可分别打包 | 需 shuffle |
| 只读实部（概率） | 只加载一半数据 | 浪费一半带宽 |
| 只更新实部 | 写好 | 污染虚部 cache line |

### 2.2 内存对齐

理想状态：`reals` 和 `imags` 的起始地址均为 **64 字节对齐**（cache line 边界）。

```rust
// ⚠️ 当前使用默认 Vec::with_capacity，对齐依赖全局分配器
// 改进方向：使用 std::alloc::Layout 自定义分配
use std::alloc::{alloc, Layout};

fn aligned_vec_f64(len: usize) -> Vec<f64> {
    let layout = Layout::from_size_align(len * 8, 64).unwrap();
    let ptr = unsafe { alloc(layout) } as *mut f64;
    unsafe { Vec::from_raw_parts(ptr, len, len) }
}
```

对齐的好处：
- `_mm256_load_pd` 而非 `_mm256_loadu_pd`（~5-10% 收益）
- 避免跨 cache line 的加载（减少 L1 缓存 miss）
- 某些微架构上写入不分裂 cache line

### 2.3 缓存阻塞 / 块遍历（Cache Blocking / Loop Tiling）

**这是单比特门当前已经使用的核心技术**（`for_each_zero_target_pair_block`）。

核心思想：将 `[0, N)` 的扫描分解为 `Block = 2 * mask` 大小的块，每个块内顺序遍历前半段，配对其后半段，**消除条件分支**并**最大化顺序访问比例**。

```rust
// 当前实现 (src/state.rs)
fn for_each_zero_target_pair_block(
    &mut self, target: usize,
    mut apply: impl FnMut(&mut Self, usize, usize),
) {
    let mask = bit_mask(target);
    let block = mask << 1;          // 2 * 2^k
    for base in (0..self.len()).step_by(block) {
        for offset in 0..mask {     // 顺序访问块前半段
            let i = base | offset;
            apply(self, i, i | mask);
        }
    }
}
```

这种模式的好处：
- L1 缓存：`block` 大小 ≤ 64 字节时，一次 cache line 加载覆盖整块
- 无分支：编译器可以直接向量化
- 预取友好：顺序 prefetch 可以提前加载下一个块

### 2.4 预取（Software Prefetch）

对于高比特的门（大 stride），顺序预取能显著缓解 TLB miss：

```rust
// 在循环中提前加载下一个块
for base in (0..self.len()).step_by(block) {
    // 预取下一个块的首地址
    unsafe {
        core::arch::x86_64::_mm_prefetch(
            reals.as_ptr().add(base + block) as *const i8,
            core::arch::x86_64::_MM_HINT_T0,
        );
    }
    // 处理当前块...
}
```

适用场景：n ≥ 20（N ≥ 1M）时，高比特门（target ≥ 10）受益明显。

### 2.5 页面大小优化（Huge Pages）

对大态向量（n ≥ 24，即 256 MiB 以上），TLB miss 成为主要瓶颈：

| 页面大小 | 覆盖 1 GiB 态向量所需 TLB 条目 |
|---------|-------------------------------|
| 4 KiB | 262,144 |
| 2 MiB | 512 |
| 1 GiB | 1 |

**在 Linux 上使用透明大页（THP）：**

```bash
echo always > /sys/kernel/mm/transparent_hugepage/enabled
```

或通过 `mmap` + `MAP_HUGETLB` 手动分配。当前 `Vec` 使用全局分配器，可以考虑切换到支持大页的分配器。

---

## 3. 计算优化

### 3.1 SIMD 向量化

#### 3.1.1 自动向量化

LLVM 可以自动向量化简单的循环——前提是无分支、连续访问、无依赖。

**当前代码的向量化条件检查：**

| 方法 | 可自动向量化？ | 原因 |
|------|--------------|------|
| `apply_z` (当前: 全遍历 + if) | ❌ | 内部条件分支 |
| `apply_z` (改进后: 块遍历) | ✅ | 连续访问，无分支 |
| `for_each_zero_target_pair_block` | ⚠️ 部分可 | 内部 closure 调用阻止向量化 |
| `apply_collapse` (概率求和) | ✅ | 归约模式可向量化 |

#### 3.1.2 手工 SIMD（可选项，目前不需要）

如果自动向量化不够，可以手动使用 `core::arch::x86_64` intrinsic：

```rust
// 例：使用 AVX2 同时处理 4 对 re/im
// 当前状态：需要先做 #[inline] + 块遍历，再看编译器生成什么
// 如果 LLVM 已经生成了 vfmadd 指令，手工 SIMD 是重复劳动
```

**建议策略：** 先用 `perf` / `cargo asm` 确认 LLVM 是否已向量化。未向量化时，优先用 `#[inline]` + 循环重组帮助编译器，最后才用手工 SIMD。

#### 3.1.3 FMA 融合（Fused Multiply-Add）

复杂乘法 `(a+bi)(c+di) → (ac-bd) + i(ad+bc)` 包含 4 次乘法和 2 次加减。FMA 可以将其融合为更少的指令。

关键：启用 `-C target-feature=+fma`（或 `+avx2`）。

```toml
# Cargo.toml
[profile.release]
codegen-units = 1
lto = "thin"
panic = "abort"
# 添加：
rustflags = ["-C", "target-cpu=native"]
```

`target-cpu=native` 让 LLVM 使用当前 CPU 的全部特性。

### 3.2 内联（Inline）

**当前项目当前缺失 `#[inline]` 注解的热路径函数：**

| 函数 | 调用频率 | 当前状态 |
|------|---------|---------|
| `Complex::mul` | 每次矩阵门调 N/2 次 | 无 `#[inline]` |
| `Complex::add` | 同上 | 无 `#[inline]` |
| `swap_amplitudes` | 每次 CX/Swap 调 ~N/2 次 | 无 `#[inline]` |
| `bit_mask` | 每个门调 1 次 | 可以 inline 但不太重要 |

`#[inline]` 不仅消除调用开销，更重要的是让 LLVM **看到完整的计算图**，从而进行 FMA 融合、重排、消除公共子表达式。

### 3.3 特殊函数求值加速

`Rx(theta)`、`Ry(theta)`、`Rz(theta)` 需要计算 `cos(theta/2)` 和 `sin(theta/2)`。

```rust
// 当前代码
let half = theta * 0.5;
let c = half.cos();
let s = half.sin();
```

这里的 `cos`/`sin` 是软件实现（glibc 或 musl），~50-80 周期。对于短电路（门数少）这不是瓶颈；对于深电路（数千个不同参数的旋转门），可以考虑：

1. **预计算**：如果 theta 值来自一个固定的参数集合，在 circuit 级别缓存
2. **sincos 合一**：`cos` 和 `sin` 同时计算比分别调两次快 ~2 倍
3. **近似计算**：对精度要求低的场景（如 VQE 参数扫描）

### 3.4 复数运算展开

`apply_matrix1` 和 `apply_matrix2` 使用 `Complex::mul` + `Complex::add` 组合。最内层展开后，`apply_matrix1` 的单次更新（从 4 次 mul + 2 次 add）变为直接 f64 运算，**让 LLVM 看到整个表达式的数据流图**。

```rust
// 当前（通过 Complex 结构体 + 方法调用）：
let out0 = matrix[0].mul(a0).add(matrix[1].mul(a1));
// 涉及 2×Complex::new + 2×Complex::mul + 1×Complex::add

// 展开后（直接 f64 运算）：
out0_re = m00_re * a0_re - m00_im * a0_im + m01_re * a1_re - m01_im * a1_im;
out0_im = m00_re * a0_im + m00_im * a0_re + m01_re * a1_im + m01_im * a1_re;
// 无函数调用，LLVM 可直接 FMA
```

**引入时机：** 先做 `#[inline]`，编译后检查 asm。如果 LLVM 已经内联展开，则不需要做。

---

## 4. 算法级优化

### 4.1 门融合（Gate Fusion）

连续作用于同一量子比特的多个单比特门可以合并为一个等效矩阵：

```
H → T → H  →  等效于一个 2×2 矩阵
X → Z      →  等效于 Y（相差全局相位）
```

**代价：** 矩阵乘法运算（O(1) 对单比特，O(64) 对双比特）。

**何时有效：**
- 门序列有规律的模式（如 `H-T-H` 在 Clifford+T 中频繁出现）
- 编译器可以自动发现并合并

**实现方式：**

```rust
/// 在应用之前，将连续的只作用于 qubit A 和 qubit B 的门合并
fn fuse(gates: &[Gate]) -> Gate {
    // 如果一个门序列的总计算量小于分别应用的计算量
    // 且序列只涉及 ≤ 2 个 qubit，就合并
}
```

**注意：** 门融合减少的是**态向量遍历次数**（每个遍历 N 个元素），而非单次运算量。对于浅电路，这可以显著减少内存带宽消耗。

### 4.2 分批应用（Batch Application）

如果同一门作用于多个量子比特（例如在所有 qubit 上应用 H），一次性遍历态向量并在一次遍历中同时应用多个 H，可以改善 cache 利用：

```
// 分别应用：遍历 n 次
for q in 0..n { state.apply_h(q); }

// 融合应用：一次遍历实现 n 个 H
for idx in 0..len { /* 根据 idx 的比特模式批量旋转 */ }
```

**收益：** 当多个门作用于**不重叠**的量子比特时，融合遍历显著减少总访存量。

### 4.3 对称性利用

某些量子电路会产生对称的态向量（如 GHZ 态、W 态）。检测到对称性后：

- 只存储非冗余的振幅
- 需要特殊的 gate 应用逻辑

**适用场景：** 特殊情况，不是通用优化手段。但如果已知电路结构（如 QAOA 中常见的对称性），可以专门处理。

### 4.4 Clifford 门快速路径

如果只使用 Clifford 门（H, S, CX），状态可以在 stabilizer formalism 下高效模拟（Gottesman-Knill 定理）。这不是本项目的目标（v1 声明了通用态向量模拟），但知晓其存在有助于定位 `qsim_core` 的能力边界。

---

## 5. 编译期优化

### 5.1 Rust / LLVM 编译配置

```toml
[profile.release]
codegen-units = 1          # 禁用并行编译单元，让 LLVM 看到更大的优化区域
lto = "thin"               # 跨 crate 内联（thin LTO 在 90% 收益下速度快 5x）
panic = "abort"            # 禁用栈展开，减小二进制，改善指令缓存
```

可进一步尝试：

```toml
# 以下二选一
# A) 针对当前 CPU 优化
rustflags = ["-C", "target-cpu=native"]

# B) 针对通用 x86-64-v3（Haswell 以上，含 AVX2/BM1/BMI2/FMA）
rustflags = ["-C", "target-feature=+avx2,+fma,+bmi1,+bmi2,+lzcnt,+popcnt"]
```

**注意：** `target-cpu=native` 会导致二进制不可移植。如果发布构建需要兼容性，选 B 并检测运行时特性。

### 5.2 PGO（Profile-Guided Optimization）

LLVM 的 PGO 可以收集运行时分支和循环计数，重新排列代码以优化指令缓存和分支预测：

```bash
# Step 1: 生成 instrumented 二进制
RUSTFLAGS="-Cprofile-generate=/tmp/pgo-data" cargo build --release

# Step 2: 使用典型电路运行
./target/release/examples/bench --repeats 10

# Step 3: 使用 profiling 数据重新编译
RUSTFLAGS="-Cprofile-use=/tmp/pgo-data" cargo build --release
```

### 5.3 编译时常量展开

如果门矩阵在编译时已知（如 X, H 等常见门），可以将其手写为专门的函数而非通用 `Matrix1`，让编译器看到常数矩阵并做更激进的常量折叠。

**当前项目已经这么做了**——`apply_x`、`apply_h` 等是独立方法，而非通过 `apply_matrix1` 传入运行时矩阵。

---

## 6. 测量与塌缩优化

### 6.1 合并概率计算与塌缩

当前 `collapse_qubit` 分两趟遍历：

```
第一趟：遍历全部 N → 计算 prob_one
第二趟：遍历全部 N → 缩放或清零
```

可以缩减为一趟半或更少：

```
优化 1：只遍历 N/2（用块遍历分别处理 mask=0 和 mask=1）
优化 2：如果用户只需要 outcome 不需要完整的后塌缩态，可以只算概率
```

但两趟之间有数据依赖（缩放因子 `1/sqrt(prob)` 依赖第一趟的结果），不能完全合并。

### 6.2 批量测量

如果一次性测量多个 qubit，可以合并为单次遍历：

```rust
// 同时测量 qubit a 和 b
// 遍历一次，按 (qubit_a, qubit_b) 的 4 种组合计算概率
```

这等价于计算 4 个 marginal 概率，然后在 [0,1) 上将 u 映射到对应的 outcome。

---

## 7. 性能分析方法论

### 7.1 工具链

| 工具 | 用途 |
|------|------|
| `cargo test` | 正确性验证 |
| `cargo bench` | 稳定性能回归 |
| `examples/bench` | 本项目已有的基准运行器 |
| `perf stat` | 硬件计数器（cache-misses, branch-misses, CPI） |
| `perf record` / `perf report` | 热点采样分析 |
| `cargo asm` | 检查生成的实际指令（确认向量化 / FMA） |
| `valgrind --tool=cachegrind` | 细粒度缓存模拟 |
| `flamegraph-rs` | 火焰图可视化 |

### 7.2 测量基线

基准测试中的 **`median_ms`** 是主要优化信号，原因：

- 中位数对极端异常值不敏感
- 至少 5 次重复，每次排除首次 warm-up
- 与 NumPy 基线对比（同 qubit 数、同电路深度）

```text
优化前 median_ms:    X.XX  (n=20, 重复 5 次)
优化后 median_ms:    Y.YY  (n=20, 重复 5 次)
改善比率:            X/Y   (>1.0 为改善)
```

### 7.3 目标设定

| 规模 | 当前预期 | 优化目标 |
|------|---------|---------|
| n=16 (64 KiB) | 微秒级 | 不是瓶颈，精度即可 |
| n=20 (16 MiB) | 毫秒级 | 减少 2-5 倍 |
| n=24 (256 MiB) | 可能受内存带宽限制 | 瓶颈分析后定 |
| n=28+ (4 GiB) | 当前不可行（内存限制）| 暂不考虑 |

---

## 8. 参考文献与项目对标

### 8.1 同类项目

| 项目 | 语言 | 特性 | 与我们的对比 |
|------|------|------|-------------|
| **Qiskit Aer** (IBM) | C++ | 多后端（statevector, GPU, matrix product state），融合，SIMD | 重型框架，我们有极小的 C ABI |
| **QuEST** (Oxford) | C | 分布式，多精度，自动向量化 | 学术界广泛使用，不提供 Python 薄封装 |
| **qsim** (Google) | C++ | AVX/FMA 优化，支持门融合 | 更重的 C++ 头文件库 |
| **Quantum++** | C++ | Eigen 后端，模板化 | 通用库而非嵌入核心 |
| **Qulacs** (日本) | C++ | 重视性能，有 GPU 后端 | 类似的单核优化策略 |

### 8.2 关键论文与资源

- **"Massively parallel quantum computer simulator"** (De Raedt et al., 2007) — 早期高性能模拟的奠基工作
- **"Simulating quantum circuits on a single GPU"** (Häner & Steiger, 2017) — 虽然讲 GPU，但块遍历的访存思路通用
- **"A Practical Quantum Instruction Set Architecture"** (Smith et al., 2016) — Quil/QVM 的性能架构
- **QuEST 源码** (`github.com/QuEST-Kit/QuEST`) — 参考其块遍历和 SIMD 实现
- **qsim 源码** (`github.com/quantumlib/qsim`) — 参考其门融合和 AVX 优化

### 8.3 硬件特性参考

| 微架构 | L1 缓存 | L2 缓存 | 每个周期可以加载的 f64 |
|--------|---------|---------|----------------------|
| Skylake | 32 KiB | 256 KiB | 2×256-bit (8 f64) |
| Zen 3 | 32 KiB | 512 KiB | 2×256-bit (8 f64) |
| Zen 4 | 32 KiB | 1 MiB | 2×256-bit + 2×256-bit store |
| Sapphire Rapids | 48 KiB | 2 MiB | 2×512-bit (16 f64, AVX-512) |

---

## 附录：当前项目的优化优先级（快照）

基于 `optimization-roadmap.md` 的评分和本参考文档的知识映射：

```
Phase 1 — 高回报低风险  ← 立即可以做
  ├── #[inline] 注解热路径函数
  ├── 对角门 (Z/S/T) 的块遍历改造
  └── release 配置添加 target-cpu=native

Phase 2 — 中回报中风险  ← 需要测量先行
  ├── 内存对齐验证和改造
  ├── apply_cx 内部分支消除（检查 asm 确认）
  └── collapse_qubit 改用块遍历（减少 2N→N 访问）

Phase 3 — 特定场景优化  ← 看性能画像
  ├── 软件预取（n≥20 高比特门）
  ├── matrix2 手工展开 f64（当 #[inline] 不够时）
  ├── 门融合（深度电路场景）
  └── PGO 配置

Phase 4 — 探索性工作
  ├── 大页支持
  ├── 批量应用（同时多个不重叠门）
  └── 手工 SIMD (AVX-512)
```


---

## 附录：实测 roofline 快照（2026-08-11，8 线程 Windows/MSVC）

`cargo run --release --example roofline`（示例与本文档同步维护）：

| 测量项 | 结果 | 占 roofline |
|--------|------|-------------|
| memcpy 峰值（256 MiB，best-of-3） | ~30–35 GB/s | 100% |
| `apply_X` 24q，target=0（顺序访问） | ~17 GB/s | ~50–55% |
| `apply_Z` 24q，target=0 | ~12.5 GB/s | ~37–40% |
| `apply_X` 24q，target=23（2^23 步长） | ~4–12 GB/s | ~12–33% |
| `apply_X` 26q，target=0 | ~10–16 GB/s | ~30–45% |
| 大页状态 | `is_huge() == false`（无 SeLockMemoryPrivilege，回退 4K 页） | — |

**结论：**

1. **顺序访问模式约在 roofline 的一半**，与主流 statevector 模拟器
   （qsim 等公开数据 ~60%）同级。单门微优化（NT store、手写 AVX、
   分块调参）最多再吃回 ~20–30 个百分点，边际收益有限。
2. **大步长（高比特 target）访问固有低效**（12–33%），是访问模式
   的本质，不是实现缺陷；批量/门融合是唯一结构性缓解。
3. **26q 测量噪声大**（30% vs 45% 两次运行），疑似 4K 页 TLB 压力
   叠加共享机器干扰；大页权限开启后应复测（`is_huge()` 可查）。
4. **算法级优化收益远大于微优化**：clifford 类电路走 stabilizer
   快路径是 1000× 级差距（见 optimization-roadmap.md 讨论），编译器
   phase-poly 扩展次之。微优化应排在两者之后。
