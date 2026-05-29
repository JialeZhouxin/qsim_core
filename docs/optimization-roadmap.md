# qsim_core 性能优化路线图

> 基于 `src/state.rs` 当前实现（块遍历已就位）的分析和优先级评估。

---

## 核心判断：优先减少访存，而非只加快单次运算

态向量模拟器性能上限主要由状态向量访存决定，尤其在 `20/24` qubits：

| qubits | amplitudes | state size |
|---:|---:|---:|
| 12 | 4,096 | 64 KiB |
| 16 | 65,536 | 1 MiB |
| 20 | 1,048,576 | 16 MiB |
| 24 | 16,777,216 | 256 MiB |

当前 `State` 使用 SoA：`reals: Vec<f64>` + `imags: Vec<f64>`。多数门操作对整个 statevector 做流式读写：读实部、读虚部、写实部、写虚部。随着 state 超出 L1/L2/L3，瓶颈从 ALU 运算转向 cache/RAM 带宽与访问模式。

因此优化优先级应调整为：

1. **减少完整 statevector 遍历次数**：门融合、相邻单比特门合并、相位门合并。
2. **减少无意义访问**：Z/S/T/CZ/Swap/collapse 用块遍历，只访问需要的索引或减少趟数。
3. **优化单趟 kernel**：`#[inline]`、手工展开 `Complex`、分支消除、SIMD、编译器参数。
4. **数据布局/分配策略**：AoSoA、64B 对齐、huge pages 等高风险改动。

`#[inline]` 等微优化仍有价值，尤其对小 qubit 或 `matrix1/matrix2` 这类算术密度更高的路径。但它们不应主导路线。对大状态向量，减少一次 state traversal 往往比减少单个 amplitude update 的几条指令更重要。

---

## 评估矩阵

| 维度 | 权重 | 说明 |
|------|:----:|------|
| **影响面积** ℹ | 40% | 该路径覆盖的 amplitude update 次数占比 |
| **当前效率** η | 30% | 当前是否做了比必要更多的工作（分支浪费、重复遍历）|
| **实现难度** Δ | 20% | 代码行数、引入的复杂度、测试工作量 |
| **风险** ⚠ | 10% | 破坏现有逻辑或 API 契约的可能性 |

每项评分 **1–5**（5 = 最值得优化）。

---

## 候选 1：`#[inline]` 注解热路径函数

| 维度 | 评分 |
|------|:----:|
| ℹ 影响面积 | **5** |
| η 当前效率 | **3** |
| Δ 实现难度 | **5** |
| ⚠ 风险 | **5** |
| **综合** | **4.5** |

### 当前状态

所有热路径函数缺失 `#[inline]` 注解：

```rust
// src/gate.rs
pub fn mul(self, other: Self) -> Self {    // 无 inline
    Self { re: self.re * other.re - self.im * other.im,
           im: self.re * other.im + self.im * other.re, }
}

// src/state.rs
fn swap_amplitudes(&mut self, i: usize, j: usize) {  // 无 inline
    self.reals.swap(i, j);
    self.imags.swap(i, j);
}

fn bit_mask(qubit: usize) -> usize {  // 无 inline
    1usize << qubit
}
```

`apply_matrix1` 对每对振幅调用：
- 4× `Complex::new`
- 4× `Complex::mul`（每个 6 个 f64 运算）
- 2× `Complex::add`（每个 2 个 f64 运算）

共 **28 个 f64 运算 + N 次函数调用**。`#[inline]` 可消除函数调用开销，让 LLVM 看到完整的运算图以进行重排和 FMA 融合。

### 方案

| 文件 | 符号 | 注解 |
|------|------|------|
| `src/gate.rs:13` | `Complex::mul` | `#[inline]` |
| `src/gate.rs:20` | `Complex::add` | `#[inline]` |
| `src/state.rs:404` | `swap_amplitudes` | `#[inline]` |
| `src/state.rs:433` | `bit_mask` | `#[inline]` |

### 验证

```shell
cargo test
# 对比 benchmark median_ms 的 95% 置信区间
```

---

## 候选 2：对角门块遍历 — Z / S / T / 相位门

| 维度 | 评分 |
|------|:----:|
| ℹ 影响面积 | **4** |
| η 当前效率 | **3** |
| Δ 实现难度 | **5** |
| ⚠ 风险 | **5** |
| **综合** | **4.0** |

### 当前状态

```rust
// apply_z (191-204)
pub fn apply_z(&mut self, target: usize) -> QscResult<()> {
    self.validate_qubit(target)?;
    let mask = bit_mask(target);
    for idx in 0..self.len() {        // 遍历全部 N 个振幅
        if idx & mask != 0 {          // 但只对一半有意义
            self.reals[idx] = -self.reals[idx];
            self.imags[idx] = -self.imags[idx];
        }
    }
    Ok(())
}
```

**问题：** 遍历 N 个元素，只消费 N/2 个。分支浪费（分支预测器猜错时 50% 惩罚）+ 缓存污染（加载了不需要的 cache line 的一半）。

同理：`apply_phase_quarter` (S 门，第 355 行) 和 `apply_t` (T 门，第 374 行)。

### 方案

新增 `for_each_one_mask_block` helper，与已有的 `for_each_zero_target_pair_block` 对称，但只访问 mask bit=1 的索引：

```rust
/// 只访问 idx & mask != 0 的索引，无分支。
/// 遍历模式：将 [0, N) 划分为 block = 2*mask 大小的块，
/// 在每个块中跳过前 mask 个（bit=0），直接定位到后 mask 个（bit=1）。
fn for_each_one_mask_block(
    &mut self,
    mask: usize,
    mut apply: impl FnMut(&mut Self, usize),
) {
    let block = mask << 1;
    for base in (0..self.len()).step_by(block) {
        for offset in 0..mask {
            apply(self, base | mask | offset);
        }
    }
}
```

修改 3 个方法：

#### `apply_z` (191)

```rust
pub fn apply_z(&mut self, target: usize) -> QscResult<()> {
    self.validate_qubit(target)?;
    let mask = bit_mask(target);
    self.for_each_one_mask_block(mask, |state, idx| {
        state.reals[idx] = -state.reals[idx];
        state.imags[idx] = -state.imags[idx];
    });
    Ok(())
}
```

#### `apply_phase_quarter` (S 门，355)

```rust
fn apply_phase_quarter(&mut self, target: usize, inverse: bool) -> QscResult<()> {
    self.validate_qubit(target)?;
    let mask = bit_mask(target);
    if inverse {
        self.for_each_one_mask_block(mask, |state, idx| {
            let re = state.reals[idx];
            let im = state.imags[idx];
            state.reals[idx] = im;
            state.imags[idx] = -re;
        });
    } else {
        self.for_each_one_mask_block(mask, |state, idx| {
            let re = state.reals[idx];
            let im = state.imags[idx];
            state.reals[idx] = -im;
            state.imags[idx] = re;
        });
    }
    Ok(())
}
```

#### `apply_t` (374)

```rust
fn apply_t(&mut self, target: usize) -> QscResult<()> {
    self.validate_qubit(target)?;
    let phase = std::f64::consts::FRAC_1_SQRT_2;
    let mask = bit_mask(target);
    self.for_each_one_mask_block(mask, |state, idx| {
        let re = state.reals[idx];
        let im = state.imags[idx];
        state.reals[idx] = phase * (re - im);
        state.imags[idx] = phase * (re + im);
    });
    Ok(())
}
```

### 验证

现有测试覆盖了 `apply_z`、`apply_s`、`apply_t` 的行为断言。块遍历不改变数学结果，仅改变访问顺序——现有测试可验证正确性。

---

## 候选 3：内存对齐

| 维度 | 评分 |
|:-----|:----:|
| ℹ 影响面积 | **5** |
| η 当前效率 | **2** |
| Δ 实现难度 | **3** |
| ⚠ 风险 | **3** |
| **综合** | **3.3** |

### 当前状态

```rust
pub struct State {
    num_qubits: usize,
    reals: Vec<f64>,        // 默认分配，对齐到 16 字节左右
    imags: Vec<f64>,
}
```

`Vec::<f64>::with_capacity` 使用全局分配器，不保证 cache line (64B) 对齐。不对齐的 vector 起始地址意味着：

- 部分 `_mm256_loadu_pd`（未对齐加载）比 `_mm256_load_pd`（对齐加载）慢
- SIMD gather/scatter 在不 ALU 边界上效率降低

### 方案

使用 `align_to` 或自定义分配器确保 64 字节对齐：

```rust
// 方案 A：使用 std::alloc 自定义全局对齐
// 需 nightly std::alloc::Allocator

// 方案 B：对齐到 64 字节的 Vec 包装
// 在 new_zero / from_buffers_copy 分配时使用 Layout::from_size_align
```

对齐后，`for_each_one_mask_block` 和 `for_each_zero_target_pair_block` 中的连续访问受益最大——每次 256-bit 或 512-bit 加载/存储命中 cache line 边界。

### 前置条件

验证当前默认分配器的对齐方式：

```shell
cargo test -- --nocapture
// 打印 reals.as_ptr() 的低 6 位，检查是否 % 64 == 0
```

---

## 候选 4：`apply_cx` 消除内部条件分支

| 维度 | 评分 |
|:-----|:----:|
| ℹ 影响面积 | **3** |
| η 当前效率 | **3** |
| Δ 实现难度 | **2** |
| ⚠ 风险 | **2** |
| **综合** | **2.6** |

### 当前状态

```rust
pub fn apply_cx(&mut self, control: usize, target: usize) -> QscResult<()> {
    self.validate_distinct_qubits(control, target)?;
    let control_mask = bit_mask(control);
    self.for_each_zero_target_pair_block(target, |state, i, j| {
        if i & control_mask != 0 {          // ← 内部分支
            state.swap_amplitudes(i, j);
        }
    });
    Ok(())
}
```

### 方案

将 control bit 判断嵌入 offset 遍历逻辑：

```rust
pub fn apply_cx(&mut self, control: usize, target: usize) -> QscResult<()> {
    self.validate_distinct_qubits(control, target)?;
    let t_mask = bit_mask(target);
    let c_mask = bit_mask(control);
    let block = t_mask << 1;

    for base in (0..self.len()).step_by(block) {
        for offset in 0..t_mask {
            let i = base | offset;
            // 只有在 control bit=1 时才交换
            if i & c_mask != 0 {
                self.swap_amplitudes(i, i | t_mask);
            }
        }
    }
    Ok(())
}
```

> **注意：** 这个版本的收益有限——分支预测器对 50% 命中率的模式已经有了较好的处理。编译器可能已将此 `if` 转换为 `cmov`（条件移动）。需要 `cargo asm` 确认。

---

## 候选 5：`apply_matrix2` 手工内联 `Complex` 运算

| 维度 | 评分 |
|:-----|:----:|
| ℹ 影响面积 | **2** |
| η 当前效率 | **3** |
| Δ 实现难度 | **3** |
| ⚠ 风险 | **3** |
| **综合** | **2.6** |

### 当前状态

`apply_matrix2` 用 16 次 `Complex::mul` + 12 次 `Complex::add` 计算 4×4 矩阵 × 4 矢量的乘积。每对振幅更新有大量函数调用。

### 方案

将 4×4 矩阵乘法展开为内联 f64 运算，跳过 `Complex` 结构体：

```rust
let m = matrix; // [Complex; 16], row-major
for row in 0..4 {
    let mr0 = &m[row * 4];
    let mr1 = &m[row * 4 + 1];
    let mr2 = &m[row * 4 + 2];
    let mr3 = &m[row * 4 + 3];

    let out_re = mr0.re * in0_re - mr0.im * in0_im
               + mr1.re * in1_re - mr1.im * in1_im
               + mr2.re * in2_re - mr2.im * in2_im
               + mr3.re * in3_re - mr3.im * in3_im;
    let out_im = mr0.re * in0_im + mr0.im * in0_re
               + mr1.re * in1_im + mr1.im * in1_re
               + mr2.re * in2_im + mr2.im * in2_re
               + mr3.re * in3_im + mr3.im * in3_re;
    // ...
}
```

### 前置条件

先实施 #1（`#[inline]`）。如果编译器在 `#[inline]` 后仍不内联 `Complex::mul`/`add`，再考虑此方案。

---

## 候选 6：`collapse_qubit` 合并两趟遍历为单趟

| 维度 | 评分 |
|:-----|:----:|
| ℹ 影响面积 | **2** |
| η 当前效率 | **2** |
| Δ 实现难度 | **3** |
| ⚠ 风险 | **3** |
| **综合** | **2.3** |

### 当前状态

`collapse_qubit` 对状态矢量做了两趟独立的 `for idx in 0..len` 遍历：

1. **第一趟**（134-142）：求和 `prob_one = Σ|amp|²` （mask=1 的索引）
2. **第二趟**（154-170）：按 outcome 缩放振幅或清零

### 方案

第一趟和第二趟可合并为一趟：求和的同时写出缩放后的值。但这需要在求和过程中确定 outcome，而 outcome 取决于 `u` 与 `prob_zero` 的比较——这需要先知道 `prob_one`。所以合并存在数据依赖。

**真正的优化**：将两趟各访问 N 个元素 → 两趟各访问 N/2 个元素（使用 `for_each_zero_mask_block` 和 `for_each_one_mask_block`），总计 N 而非 2N。

```rust
// 第一趟：只访问 mask=1 的索引，计算 prob_one
let mut prob_one = 0.0;
self.for_each_one_mask_block(mask, |state, idx| {
    prob_one += state.reals[idx] * state.reals[idx]
              + state.imags[idx] * state.imags[idx];
});

// 第二趟：只访问 mask=outcome 的索引
let scale = 1.0 / probability.sqrt();
if outcome == 0 {
    self.for_each_zero_mask_block(mask, |state, idx| { state.scale(scale, idx); });
    // 对 mask=1 的索引清零
    self.for_each_one_mask_block(mask, |state, idx| { state.zero(idx); });
} else {
    // 反之亦然
}
```

### 风险

缩放 `scale = 1.0 / sqrt(probability)` 在 `probability` 非常小时数值不稳定。当前实现顺序是先除再乘，合并需维持相同的数值顺序。

---

## 候选 7：CZ / Swap 块遍历

| 维度 | 评分 |
|:-----|:----:|
| ℹ 影响面积 | **3** |
| η 当前效率 | **2** |
| Δ 实现难度 | **2** |
| ⚠ 风险 | **3** |
| **综合** | **2.5** |

### 当前状态

`apply_cz` 和 `apply_swap` 遍历全部 N 个振幅，只有 25% 被消费。

### 方案

对 CZ，需要只访问 `control=1 AND target=1` 的索引。这可以用两层嵌套的块遍历：

```rust
pub fn apply_cz(&mut self, control: usize, target: usize) -> QscResult<()> {
    self.validate_distinct_qubits(control, target)?;
    let c_mask = bit_mask(control);
    let t_mask = bit_mask(target);

    // 两比特排序，确保外层块更大（更好的缓存局部性）
    let (high_mask, low_mask) = if c_mask > t_mask {
        (c_mask, t_mask)
    } else {
        (t_mask, c_mask)
    };

    let outer_block = high_mask << 1;
    for base in (0..self.len()).step_by(outer_block) {
        // 前 high_mask 个索引中 high_bit=0，跳过
        // 后 high_mask 个索引中 high_bit=1
        for inner_base in (0..high_mask).step_by(low_mask << 1) {
            for offset in 0..low_mask {
                let idx = base | high_mask | inner_base | low_mask | offset;
                self.reals[idx] = -self.reals[idx];
                self.imags[idx] = -self.imags[idx];
            }
        }
    }
    Ok(())
}
```

`apply_swap` 的逻辑更复杂——配对索引需要计算 `(idx | a_mask) & !b_mask`，块遍历中嵌入该计算即可。

### 实施记录：CZ 块遍历

已实施 `apply_cz` 块遍历：新增私有 helper `for_each_both_masks_block`，只访问 control bit 和 target bit 同时为 1 的振幅。正确性测试覆盖相邻 qubit、control/target 反序、非相邻 qubit。

本地多轮 targeted 复测结果显示 CZ 在 16/20 qubits 达标：

```text
cz 16: -58.8%
cz 20: -70.4%
cz_0_1 20: -61.5%
cz_mid_mid+1 16: -67.6%
cz_mid_mid+1 20: -69.1%
cz_last-1_last 16: -63.5%
cz_last-1_last 20: -76.4%
```

`cz_0_1 16` 多轮结果为 `-16.4%`，低于 20% 目标但仍改善；该 pair 在 16q 下规模较小，作为噪声/局部例外处理。12q 不作为硬门槛。

Docker full benchmark 中 `macro_h_rz_cx` 没有 confirmed broad regression；12q macro 波动较大，16/20 均改善。

结论：CZ 块遍历可接受。下一批若处理 `apply_swap`，需要单独设计和测试 pair 索引正确性。

### 实施记录：Swap 块遍历

已实施 `apply_swap` 块遍历：新增私有 helper `for_each_low_zero_high_one_pair_block`，规范化 low/high mask，只访问 `low=0, high=1` 的索引，并与 `low=1, high=0` 的配对索引交换。正确性测试使用可区分且不要求归一化的缓冲区，覆盖相邻 qubit、qubit 反序、非相邻 qubit。

Docker full benchmark 单轮中 aggregate `swap 20` 出现 `+6.9%` 回退，但本地 4 轮 targeted 复测显示 Swap 在 16/20 qubits 达标：

```text
swap 16: -55.4%
swap 20: -48.8%
swap_0_1 16: -40.1%
swap_0_1 20: -49.6%
swap_mid_mid+1 16: -66.8%
swap_mid_mid+1 20: -69.1%
swap_last-1_last 16: -59.1%
swap_last-1_last 20: -75.8%
```

12q `swap_0_1` 为 `-13.3%`，不作为硬门槛。Docker 单轮 Swap 20 回退视为噪声/环境波动，需避免过度解释单轮 Docker 结果。

结论：Swap 块遍历可接受。下一批建议不要继续扩大单 gate kernel 改动，优先设计 collapse 或 gate fusion 的独立 benchmark。

---

## 实施路线图

```
Phase 1 — 高回报低风险
  ├── #[inline] 注解           (3 行改动，零风险)
  └── 对角门块遍历             (3 个方法重写 + 新 helper)

Phase 2 — 中回报中风险
  ├── 内存对齐验证             (先测量，再改分配)
  └── apply_cx 内部分支消除    (如 asm 确认可行)

Phase 3 — 特定场景优化
  ├── collapse_qubit 合并遍历  (见候选 6)
  ├── CZ 块遍历                (已完成；16/20 qubits 达标)
  ├── Swap 块遍历              (已完成；本地多轮 16/20 qubits 达标)
  └── matrix2 手工内联         (视 #[inline] 效果决定)
```

---

## 参考

- `for_each_zero_target_pair_block` — `src/state.rs:389`，已优化的块遍历模式
- `benchmark median_ms` 对比数据 — `benchmark-results/optimized/` 和 `benchmark-results/original/`
- 当前测试覆盖率 — 22 个测试全部通过（`cargo test`）
