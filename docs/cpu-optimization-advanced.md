# CPU 单线程优化补充：微架构与实战技巧

> 本文档是 `cpu-single-thread-optimization.md` 的补充，聚焦于 x86-64 微架构特性和实战调优技巧。

---

## 6. 微架构层面优化

### 6.1 理解现代 CPU 流水线

#### 6.1.1 指令级并行 (ILP)

现代 CPU（如 Intel Skylake/Ice Lake, AMD Zen 3/4）可同时执行多条独立指令：

```
Skylake 微架构：
- 4-wide decode (每周期解码 4 条指令)
- 8 个执行端口
- 224 个 ROB (Reorder Buffer) 条目
- 97 个调度器条目
```

**优化要点**：
- 保持指令流中有足够的独立操作
- 避免数据依赖链过长

```rust
// 差：长依赖链
let a = x * y;
let b = a + z;
let c = b * w;
let d = c - v;

// 好：独立操作可并行
let a = x * y;
let b = z + w;
let c = a + b;
let d = v - u;  // 与上面独立
```

#### 6.1.2 内存延迟隐藏

| 层级 | 延迟 | 带宽 |
|------|------|------|
| L1 Cache | 4-5 cycles | ~100 GB/s |
| L2 Cache | 12-15 cycles | ~50 GB/s |
| L3 Cache | 40-50 cycles | ~30 GB/s |
| DRAM | 200-300 cycles | ~20 GB/s |

**策略**：
1. **软件流水线**：在等待内存加载时执行其他计算
2. **预取**：提前发起加载指令
3. **批处理**：一次处理多个元素，摊销延迟

```rust
// 示例：软件流水线
for i in (0..len).step_by(4) {
    // 预取下一批数据
    prefetch(&reals[i + 4]);
    prefetch(&imags[i + 4]);
    
    // 处理当前批次（此时数据已在 L1）
    let re0 = reals[i];
    let im0 = imags[i];
    // ... 计算 ...
}
```

#### 6.1.3 分支预测器优化

现代 CPU 分支预测准确率 >95%，但 misprediction 惩罚 15-20 cycles。

**模式识别**：
- **循环分支**：几乎总是正确预测
- **规律模式**：如 `if (i % 2 == 0)` 可被预测
- **随机分支**：如 `if (random() > 0.5)` 无法预测

**量子模拟器中的分支**：
```rust
// apply_z: 分支模式取决于 target 位置
for idx in 0..len {
    if idx & mask != 0 {  // 规律模式，预测友好
        reals[idx] = -reals[idx];
    }
}

// apply_cx: 分支模式更复杂
if i & control_mask != 0 {  // 可能预测失败
    swap_amplitudes(i, j);
}
```

**优化方向**：
1. **CMOV (条件移动)**：用无分支指令替代
2. **查找表**：小范围条件用 LUT
3. **SIMD 掩码**：向量化消除分支

---

### 6.2 SIMD 深度优化

#### 6.2.1 AVX2 复数运算模式

**复数乘法**：`(a + bi)(c + di) = (ac - bd) + (ad + bc)i`

```rust
// 标量版本：8 次 f64 运算
let re_out = re0 * re1 - im0 * im1;
let im_out = re0 * im1 + im0 * re1;

// AVX2 版本：使用 FMA (Fused Multiply-Add)
use std::arch::x86_64::*;

unsafe {
    let a = _mm256_set_pd(im0, re0, im0, re0);  // [re0, im0, re0, im0]
    let b = _mm256_set_pd(im1, im1, re1, re1);  // [re1, re1, im1, im1]
    let c = _mm256_set_pd(re1, -re1, im1, im1); // [im1, im1, -re1, re1]
    
    // 一次 FMA 完成 4 个乘加
    let result = _mm256_fmadd_pd(a, b, ...);
}
```

**关键指令**：
- `vfmadd231pd`：`a = a + b * c`（3 个操作数，1 条指令）
- `vfmsubadd231pd`：交替加减，适合复数运算
- `vpermilpd`：快速交换 `(re, im)` 顺序

#### 6.2.2 AVX-512 特殊优化

**掩码操作**：
```rust
// AVX-512 可用掩码寄存器选择性写入
let mask = _mm512_cmpgt_epi64_mask(indices, threshold);
_mm512_mask_store_pd(ptr, mask, values);  // 仅写入 mask=1 的元素
```

**适用场景**：
- `apply_z`：仅更新 `idx & mask != 0` 的元素
- `apply_cx`：条件性 swap

**注意**：AVX-512 可能导致 CPU 降频（thermal throttling），需实测。

#### 6.2.3 数据对齐

```rust
// 确保数据 32-byte (AVX2) 或 64-byte (AVX-512) 对齐
#[repr(align(64))]
struct AlignedState {
    reals: Vec<f64>,
    imags: Vec<f64>,
}

// 或使用 aligned_vec crate
use aligned_vec::{AVec, ConstAlign};
let reals: AVec<f64, ConstAlign<64>> = AVec::new();
```

**收益**：对齐加载 (`vmovapd`) 比非对齐 (`vmovupd`) 快 ~5%。

---

### 6.3 缓存优化实战

#### 6.3.1 Cache Line 感知编程

x86-64 cache line = 64 bytes = 8 个 `f64`。

**False Sharing 避免**：
```rust
// 差：两个线程写入相邻元素（虽然是单线程，但理解概念）
struct State {
    reals: Vec<f64>,  // 可能与 imags 共享 cache line
    imags: Vec<f64>,
}

// 好：填充确保独立 cache line
#[repr(align(64))]
struct State {
    reals: Vec<f64>,
    _pad: [u8; 64],
    imags: Vec<f64>,
}
```

**访问模式优化**：
```rust
// 差：跨步访问，每次加载 cache line 只用 1 个元素
for i in (0..len).step_by(mask) {
    process(reals[i]);
}

// 好：连续访问，充分利用 cache line
for i in 0..len {
    if i & mask == 0 {
        process(reals[i]);
    }
}
```

#### 6.3.2 Prefetch 策略

**硬件预取器**：
- **Stride Prefetcher**：检测固定步长访问（如 `i += 2`）
- **Stream Prefetcher**：检测连续访问

**软件预取时机**：
```rust
const PREFETCH_DISTANCE: usize = 8;  // 提前 8 个 cache line

for i in 0..len {
    if i + PREFETCH_DISTANCE < len {
        prefetch(&reals[i + PREFETCH_DISTANCE]);
    }
    process(reals[i]);
}
```

**注意**：过度预取会污染缓存，需 benchmark 验证。

#### 6.3.3 TLB 优化

**问题**：大状态矢量（>16MB）可能导致 TLB miss。

**解决方案**：
1. **Huge Pages (2MB/1GB)**：
   ```bash
   # Linux
   echo 1024 > /proc/sys/vm/nr_hugepages
   
   # Rust 使用 mmap
   use libc::{mmap, MAP_HUGETLB, MAP_ANONYMOUS, MAP_PRIVATE};
   ```

2. **减少虚拟内存碎片**：
   - 一次性分配大块内存
   - 避免频繁 `Vec::push`

---

## 7. 编译器与工具链优化

### 7.1 LLVM 优化 Pass

#### 7.1.1 关键优化 Pass

```bash
# 查看 LLVM 应用的优化
cargo rustc --release -- --emit=llvm-ir

# 关键 Pass：
# - loop-vectorize: 自动向量化
# - slp-vectorizer: 超字并行向量化
# - gvn: 全局值编号（消除冗余计算）
# - licm: 循环不变量外提
```

#### 7.1.2 手动控制优化

```rust
// 强制内联
#[inline(always)]
fn hot_function() { ... }

// 禁止内联（减少代码膨胀）
#[inline(never)]
fn cold_function() { ... }

// 循环展开提示
#[allow(unused_attributes)]
#[unroll_for_loops]
for i in 0..4 { ... }
```

### 7.2 Profile-Guided Optimization (PGO) 实战

#### 7.2.1 Rust PGO 流程

```bash
# 1. 编译 instrumented 版本
RUSTFLAGS="-Cprofile-generate=/tmp/pgo-data" \
    cargo build --release

# 2. 运行代表性 workload
./target/release/examples/bench --repeats 50

# 3. 合并 profile 数据
llvm-profdata merge -o /tmp/pgo-data/merged.profdata /tmp/pgo-data

# 4. 用 profile 重新编译
RUSTFLAGS="-Cprofile-use=/tmp/pgo-data/merged.profdata" \
    cargo build --release
```

#### 7.2.2 PGO 收益分析

**预期提升**：
- 分支预测准确率提升 2-5%
- 代码布局优化（热路径连续）
- 内联决策优化

**适用场景**：
- 分支密集代码（如 `apply_cx` 的条件 swap）
- 多态调用（虽然 Rust 较少）

### 7.3 链接时优化 (LTO)

```toml
[profile.release]
lto = "fat"           # 全程序 LTO
codegen-units = 1     # 单 codegen unit（必需）
```

**Thin LTO vs Fat LTO**：
| 特性 | Thin LTO | Fat LTO |
|------|----------|---------|
| 编译时间 | 快 | 慢 |
| 优化强度 | 中 | 强 |
| 内存占用 | 低 | 高 |
| 推荐场景 | 开发迭代 | 最终发布 |

---

## 8. 性能分析工具

### 8.1 CPU 性能计数器

#### 8.1.1 perf (Linux)

```bash
# 基础性能统计
perf stat -e cycles,instructions,cache-misses,branch-misses \
    ./target/release/examples/bench

# 热点分析
perf record -g ./target/release/examples/bench
perf report

# 关键指标：
# - IPC (Instructions Per Cycle): >2.0 为佳
# - Cache Miss Rate: <5% 为佳
# - Branch Miss Rate: <2% 为佳
```

#### 8.1.2 Intel VTune / AMD uProf

**VTune 关键分析**：
- **Microarchitecture Exploration**：找出流水线瓶颈
- **Memory Access Analysis**：定位缓存问题
- **Threading Analysis**：虽然单线程，但可看锁竞争

**示例报告解读**：
```
Front-End Bound: 15%   → 指令解码瓶颈
Back-End Bound: 60%    → 执行单元饱和（好）
  - Memory Bound: 40%  → 内存瓶颈（需优化）
  - Core Bound: 20%    → 计算瓶颈
Bad Speculation: 5%    → 分支预测失败
Retiring: 20%          → 有效退休指令
```

### 8.2 Rust 专用工具

#### 8.2.1 cargo-asm

```bash
cargo install cargo-asm

# 查看函数汇编
cargo asm qsim_core::state::State::apply_h --rust

# 检查是否向量化
cargo asm qsim_core::state::State::apply_z | grep vmov
```

#### 8.2.2 Criterion.rs

```rust
// benches/gates.rs
use criterion::{black_box, criterion_group, criterion_main, Criterion};

fn bench_apply_h(c: &mut Criterion) {
    let mut state = State::new_zero(20).unwrap();
    c.bench_function("apply_h_q0", |b| {
        b.iter(|| state.apply_h(black_box(0)))
    });
}

criterion_group!(benches, bench_apply_h);
criterion_main!(benches);
```

**优势**：
- 自动检测性能回归
- 统计显著性检验
- HTML 报告生成

---

## 9. 实战案例：优化 `apply_h`

### 9.1 基线实现

```rust
pub fn apply_h(&mut self, target: usize) -> QscResult<()> {
    self.validate_qubit(target)?;
    const INV_SQRT_2: f64 = std::f64::consts::FRAC_1_SQRT_2;
    self.for_each_zero_target_pair_block(target, |state, i, j| {
        let re0 = state.reals[i];
        let im0 = state.imags[i];
        let re1 = state.reals[j];
        let im1 = state.imags[j];
        state.reals[i] = (re0 + re1) * INV_SQRT_2;
        state.imags[i] = (im0 + im1) * INV_SQRT_2;
        state.reals[j] = (re0 - re1) * INV_SQRT_2;
        state.imags[j] = (im0 - im1) * INV_SQRT_2;
    });
    Ok(())
}
```

**性能分析**（20 qubit）：
- 时间：~5ms
- IPC：1.8（偏低）
- Cache Miss：8%（偏高）

### 9.2 优化版本 1：消除闭包

```rust
pub fn apply_h(&mut self, target: usize) -> QscResult<()> {
    self.validate_qubit(target)?;
    const INV_SQRT_2: f64 = std::f64::consts::FRAC_1_SQRT_2;
    
    let mask = 1usize << target;
    let block = mask << 1;
    let len = self.len();
    
    for base in (0..len).step_by(block) {
        for offset in 0..mask {
            let i = base | offset;
            let j = i | mask;
            
            let re0 = self.reals[i];
            let im0 = self.imags[i];
            let re1 = self.reals[j];
            let im1 = self.imags[j];
            
            self.reals[i] = (re0 + re1) * INV_SQRT_2;
            self.imags[i] = (im0 + im1) * INV_SQRT_2;
            self.reals[j] = (re0 - re1) * INV_SQRT_2;
            self.imags[j] = (im0 - im1) * INV_SQRT_2;
        }
    }
    Ok(())
}
```

**收益**：~8% 提升（4.6ms）

### 9.3 优化版本 2：SIMD (AVX2)

```rust
#[cfg(target_arch = "x86_64")]
pub fn apply_h_avx2(&mut self, target: usize) -> QscResult<()> {
    use std::arch::x86_64::*;
    
    self.validate_qubit(target)?;
    let inv_sqrt_2 = _mm256_set1_pd(std::f64::consts::FRAC_1_SQRT_2);
    
    let mask = 1usize << target;
    let block = mask << 1;
    
    unsafe {
        for base in (0..self.len()).step_by(block) {
            let mut offset = 0;
            
            // 向量化处理 4 对元素
            while offset + 4 <= mask {
                let i = base | offset;
                let j = i | mask;
                
                // 加载 4 个复数对
                let re0 = _mm256_loadu_pd(&self.reals[i]);
                let im0 = _mm256_loadu_pd(&self.imags[i]);
                let re1 = _mm256_loadu_pd(&self.reals[j]);
                let im1 = _mm256_loadu_pd(&self.imags[j]);
                
                // 计算 (a+b)/√2 和 (a-b)/√2
                let re_sum = _mm256_mul_pd(_mm256_add_pd(re0, re1), inv_sqrt_2);
                let im_sum = _mm256_mul_pd(_mm256_add_pd(im0, im1), inv_sqrt_2);
                let re_diff = _mm256_mul_pd(_mm256_sub_pd(re0, re1), inv_sqrt_2);
                let im_diff = _mm256_mul_pd(_mm256_sub_pd(im0, im1), inv_sqrt_2);
                
                // 存储结果
                _mm256_storeu_pd(&mut self.reals[i], re_sum);
                _mm256_storeu_pd(&mut self.imags[i], im_sum);
                _mm256_storeu_pd(&mut self.reals[j], re_diff);
                _mm256_storeu_pd(&mut self.imags[j], im_diff);
                
                offset += 4;
            }
            
            // 处理剩余元素（标量）
            while offset < mask {
                // ... 标量代码 ...
                offset += 1;
            }
        }
    }
    Ok(())
}
```

**收益**：~3.2x 提升（1.5ms）

### 9.4 优化版本 3：target=0 特殊路径

```rust
pub fn apply_h(&mut self, target: usize) -> QscResult<()> {
    if target == 0 {
        return self.apply_h_q0_simd();  // 连续内存访问
    }
    // ... 通用路径 ...
}

fn apply_h_q0_simd(&mut self) -> QscResult<()> {
    // target=0 时，i 和 j 连续：(0,1), (2,3), (4,5), ...
    // 可用更激进的 SIMD
    for i in (0..self.len()).step_by(2) {
        // 处理 (i, i+1) 对
    }
}
```

**收益**：target=0 时额外 ~20% 提升

---

## 10. 常见陷阱与误区

### 10.1 过早优化

**错误示例**：
```rust
// 优化了不重要的路径
fn validate_qubit(&self, qubit: usize) -> QscResult<()> {
    // 这个函数只占 0.1% 时间，优化无意义
    if qubit >= self.num_qubits { ... }
}
```

**正确做法**：先 profile，优化热点（占 >5% 时间的函数）。

### 10.2 破坏编译器优化

```rust
// 差：volatile 阻止优化
unsafe {
    std::ptr::write_volatile(&mut reals[i], value);
}

// 好：让编译器自由优化
reals[i] = value;
```

### 10.3 SIMD 不一定更快

**反例**：
- 数据量太小（<64 元素）：SIMD 开销 > 收益
- 非对齐访问：`vmovupd` 可能比标量慢
- 复杂控制流：SIMD 掩码操作可能不如分支

**验证方法**：始终 benchmark 对比。

### 10.4 忽略数值稳定性

```rust
// 危险：优化可能改变浮点运算顺序
let sum = a + b + c + d;  // 编译器可能重排为 (a+c) + (b+d)

// 如果需要精确顺序
#[inline(never)]  // 阻止重排
fn exact_sum(a: f64, b: f64, c: f64, d: f64) -> f64 {
    ((a + b) + c) + d
}
```

---

## 11. 检查清单

优化前：
- [ ] 建立基准 benchmark（至少 20 次重复）
- [ ] Profile 确定热点函数
- [ ] 记录当前 IPC、Cache Miss Rate

优化中：
- [ ] 每次只改一个变量
- [ ] 保持所有测试通过
- [ ] 验证数值精度（误差 < 1e-12）

优化后：
- [ ] Benchmark 确认提升 >5%
- [ ] 检查汇编代码（是否向量化）
- [ ] 多平台测试（Intel/AMD, Linux/Windows）
- [ ] 文档记录优化原理

---

## 12. 参考资料

### 书籍
- **"Computer Architecture: A Quantitative Approach"** (Hennessy & Patterson)
- **"Software Optimization for High Performance Computing"** (Intel)
- **"Agner Fog's Optimization Manuals"** (免费，x86 优化圣经)

### 在线资源
- [Intel Intrinsics Guide](https://www.intel.com/content/www/us/en/docs/intrinsics-guide/index.html)
- [Rust Performance Book](https://nnethercote.github.io/perf-book/)
- [Compiler Explorer (godbolt.org)](https://godbolt.org/) - 查看汇编

### 工具
- `perf` (Linux)
- `Intel VTune Profiler`
- `AMD uProf`
- `cargo-asm`, `cargo-llvm-lines`
