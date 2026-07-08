# 阶段1: 给 qsim_core 补齐缺失门 — 实施计划

> **For agentic workers:** 按 checkbox (`- [ ]`) 语法逐任务执行。本计划不含阶段2（qsim_mvp 适配层）和阶段3（mvp_qcp 前端改动）。

**Goal:** 在 qsim_core 核心中新增 5 个门（sx, sy, i, ch, ccz）以及配套的 C ABI、WASM 桥、Python 封装、验证测试。

**Architecture:** 每个新门在 5 个层同步落地——gate 枚举 → state 核心实现 → C ABI 桥（ffi.rs + header）→ WASM 桥（wasm.rs）→ Python 封装（core.py）。实现遵循现有代码模式：单比特门用 `apply_matrix1` 或内联循环；受控门复用 `for_each_zero_target_pair_block`；三比特门用分解（H+CCX+H）。

**Tech Stack:** Rust 2024, wasm-bindgen 0.2 (wasm32), ctypes (Python). 无新依赖。

**原则:**
- 只补 5 个门，不添加任何未在 grill-me 决策中承诺的功能
- 零外部依赖新增
- 保持现有并行模式（WASM 走串行路径，原生走 Rayon 并行路径）
- 每个任务都在 git 可独立回滚

---

### 前置环境验证

```
cd E:\02_Projects\Quantum_Computing\Simulator_Project\simulator
cargo test       ← 确保所有现有测试通过
cargo run --example verify_gates   ← 确保所有门验证通过
```

---

### Task 1: gate.rs — 枚举增加 5 个新门

**Files:**
- Modify: `src/gate.rs:27-100`

- [ ] **Step 1: 追加 Sx 变体到 Gate 枚举**

在 `Gate` 枚举的 `Td { target: usize, }` 之后，追加：

```rust
    Sx {
        target: usize,
    },
    Sy {
        target: usize,
    },
    I {
        target: usize,
    },
    CH {
        control: usize,
        target: usize,
    },
    CCZ {
        control_a: usize,
        control_b: usize,
        target: usize,
    },
```

编辑位置：`gate.rs` 第 51 行 `Td { target: usize, },` 之后，（第 52 行，`Rx` 变体之前）。实际操作见下方精确 old_string/new_string。

精确编辑（edit_file, old 从 `Td` 到 `Rx`）：

```
old:        Td {
            target: usize,
        },
        Rx {

new:        Td {
            target: usize,
        },
        Sx {
            target: usize,
        },
        Sy {
            target: usize,
        },
        I {
            target: usize,
        },
        CH {
            control: usize,
            target: usize,
        },
        CCZ {
            control_a: usize,
            control_b: usize,
            target: usize,
        },
        Rx {
```

- [ ] **Step 2: 编译验证 gate.rs**

```bash
cargo build 2>&1 | head -30
```

预期：gate.rs 编译通过（state.rs 因 apply_gate match 不全而报编译警告/错误 — 这是正常的，Task 2 会修复）。

- [ ] **Step 3: Commit**

```bash
git add src/gate.rs
git commit -m "feat: add Sx, Sy, I, CH, CCZ gate enum variants"
```

---

### Task 2: state.rs — 实现 `apply_sx`, `apply_sy`, `apply_i`, `apply_ch`, `apply_ccz` + 更新 `apply_gate`

**Files:**
- Modify: `src/state.rs:91-113` (apply_gate match arms)
- Modify: `src/state.rs` 在现有 `apply_*` 方法区域插入新方法

#### 2.1 apply_i (no-op)

`apply_i` 在 `apply_h` 之后（约 `state.rs:260` 之后）插入：

```rust
    pub fn apply_i(&mut self, target: usize) -> QscResult<()> {
        self.validate_qubit(target)?;
        Ok(())
    }
```

- [ ] **Step 4: 插入 apply_i**

#### 2.2 apply_sx (√X)

`apply_sx` 在 `apply_i` 之后插入。矩阵 `SX = 1/2 [[1+i, 1-i], [1-i, 1+i]]`。直接用 `apply_matrix1` 实现：

```rust
    pub fn apply_sx(&mut self, target: usize) -> QscResult<()> {
        const HALF: f64 = 0.5;
        self.apply_matrix1(
            target,
            &[
                Complex::new(HALF, HALF),   // 0.5+0.5i
                Complex::new(HALF, -HALF),  // 0.5-0.5i
                Complex::new(HALF, -HALF),  // 0.5-0.5i
                Complex::new(HALF, HALF),   // 0.5+0.5i
            ],
        )
    }
```

- [ ] **Step 5: 插入 apply_sx**

#### 2.3 apply_sy (√Y = RY(π/2))

`apply_sy` 在 `apply_sx` 之后。直接用 `apply_ry(π/2)`：

```rust
    pub fn apply_sy(&mut self, target: usize) -> QscResult<()> {
        self.apply_ry(target, std::f64::consts::FRAC_PI_2)
    }
```

- [ ] **Step 6: 插入 apply_sy**

#### 2.4 apply_ch (Controlled-H)

`apply_ch` 在 `apply_cy` 之后（约 `state.rs:387` 之后）。参考 `apply_cy` 模式：用 `for_each_zero_target_pair_block`，`if i & control_mask != 0` 时施加 H 变换。

H 变换：`|0⟩ → (|0⟩+|1⟩)/√2`, `|1⟩ → (|0⟩-|1⟩)/√2`

```rust
    pub fn apply_ch(&mut self, control: usize, target: usize) -> QscResult<()> {
        self.validate_distinct_qubits(control, target)?;
        const INV_SQRT_2: f64 = std::f64::consts::FRAC_1_SQRT_2;
        let control_mask = bit_mask(control);
        if self.should_parallelize(target) {
            Self::par_iter_pairs(&mut self.reals, &mut self.imags, target, |re, im, i, j| {
                if i & control_mask != 0 {
                    let re0 = re[i]; let im0 = im[i];
                    let re1 = re[j]; let im1 = im[j];
                    re[i] = (re0 + re1) * INV_SQRT_2;
                    im[i] = (im0 + im1) * INV_SQRT_2;
                    re[j] = (re0 - re1) * INV_SQRT_2;
                    im[j] = (im0 - im1) * INV_SQRT_2;
                }
            });
        } else {
            self.for_each_zero_target_pair_block(target, |state, i, j| {
                if i & control_mask != 0 {
                    let re0 = state.reals[i];
                    let im0 = state.imags[i];
                    let re1 = state.reals[j];
                    let im1 = state.imags[j];
                    state.reals[i] = (re0 + re1) * INV_SQRT_2;
                    state.imags[i] = (im0 + im1) * INV_SQRT_2;
                    state.reals[j] = (re0 - re1) * INV_SQRT_2;
                    state.imags[j] = (im0 - im1) * INV_SQRT_2;
                }
            });
        }
        Ok(())
    }
```

- [ ] **Step 7: 插入 apply_ch**

#### 2.5 apply_ccz (Controlled-Controlled-Z)

`apply_ccz` 在 `apply_cswap` 之后（约 `state.rs:466` 之后）。用分解 `H(t) + CCX(ca,cb,t) + H(t)`：

```rust
    pub fn apply_ccz(&mut self, control_a: usize, control_b: usize, target: usize) -> QscResult<()> {
        self.apply_h(target)?;
        self.apply_ccx(control_a, control_b, target)?;
        self.apply_h(target)?;
        Ok(())
    }
```

- [ ] **Step 8: 插入 apply_ccz**

#### 2.6 更新 apply_gate match arms

`apply_gate` 函数当前 match 覆盖了 18 个变体。新增 5 个 match arm：

在新门区域（`Gate::Td` 之后）插入：

```rust
            Gate::Sx { target } => self.apply_sx(*target),
            Gate::Sy { target } => self.apply_sy(*target),
            Gate::I { target } => self.apply_i(*target),
            Gate::CH { control, target } => self.apply_ch(*control, *target),
            Gate::CCZ { control_a, control_b, target } => self.apply_ccz(*control_a, *control_b, *target),
```

精确编辑：在 `apply_gate` 中 `Gate::Td { target } => self.apply_td(*target),` 之后，`Gate::Rx` 之前插入。

- [ ] **Step 9: 编译 state.rs**

```bash
cargo build 2>&1 | head -40
```

预期：**编译错误** — ffi.rs 和 wasm.rs 未覆盖新枚举变体（match exhaustiveness）。确认错误是为 Task 3/4 的缺失进行的，且 state.rs 本身无语法错误。

- [ ] **Step 10: Commit state.rs 部分**

```bash
git add src/state.rs
git commit -m "feat: add apply_sx, apply_sy, apply_i, apply_ch, apply_ccz to State"
```

---

### Task 3: wasm.rs — 增加 5 个 WASM 绑定方法

**Files:**
- Modify: `src/wasm.rs:66-100` (在已有 `apply_*` 方法区域插入)

#### 3.1 在单比特门区（第 68 行 apply_td 之后）追加：

```rust
    pub fn apply_sx(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_sx(target).map_err(err_to_js)
    }
    pub fn apply_sy(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_sy(target).map_err(err_to_js)
    }
    pub fn apply_i(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_i(target).map_err(err_to_js)
    }
```

#### 3.2 在双比特门区（第 92 行 apply_swap 之后）追加：

```rust
    pub fn apply_ch(&mut self, control: usize, target: usize) -> Result<(), JsValue> {
        self.inner.apply_ch(control, target).map_err(err_to_js)
    }
```

#### 3.3 在三比特门区（第 100 行 apply_cswap 之后）追加：

```rust
    pub fn apply_ccz(&mut self, ca: usize, cb: usize, target: usize) -> Result<(), JsValue> {
        self.inner.apply_ccz(ca, cb, target).map_err(err_to_js)
    }
```

- [ ] **Step 11: 编辑 wasm.rs 插入 5 个方法**

- [ ] **Step 12: Commit**

```bash
git add src/wasm.rs
git commit -m "feat: add WASM bindings for Sx, Sy, I, CH, CCZ"
```

---

### Task 4: ffi.rs — 增加 5 个 C ABI 函数

**Files:**
- Modify: `src/ffi.rs:140-187` (在 apply_td 之后、apply_rx 之前，以及 apply_cswap 之后)

#### 4.1 单比特门（在 apply_td 函数之后插入）：

```rust
#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_sx(state: *mut QscState, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_sx(target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_sy(state: *mut QscState, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_sy(target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_i(state: *mut QscState, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_i(target))
}
```

#### 4.2 双比特门（在 apply_cy 之后、apply_swap 之前插入）：

```rust
#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_ch(state: *mut QscState, control: usize, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_ch(control, target))
}
```

#### 4.3 三比特门（在 apply_cswap 之后插入）：

```rust
#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_ccz(state: *mut QscState, control_a: usize, control_b: usize, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_ccz(control_a, control_b, target))
}
```

- [ ] **Step 13: 编辑 ffi.rs 插入 5 个 C ABI 函数**

- [ ] **Step 14: Commit**

```bash
git add src/ffi.rs
git commit -m "feat: add C ABI functions for Sx, Sy, I, CH, CCZ"
```

---

### Task 5: include/qsim_core.h — 声明 5 个新 C 函数

**Files:**
- Modify: `include/qsim_core.h:48-58`

#### 5.1 在 `qsc_apply_td` 声明之后追加：

```c
QSIM_API int qsc_apply_sx(QscState *state, size_t target);
QSIM_API int qsc_apply_sy(QscState *state, size_t target);
QSIM_API int qsc_apply_i(QscState *state, size_t target);
```

#### 5.2 在 `qsc_apply_cy` 声明之后（`qsc_apply_swap` 之前）追加：

```c
QSIM_API int qsc_apply_ch(QscState *state, size_t control, size_t target);
```

#### 5.3 在 `qsc_apply_cswap` 声明之后追加：

```c
QSIM_API int qsc_apply_ccz(QscState *state, size_t control_a, size_t control_b, size_t target);
```

- [ ] **Step 15: 编辑 include/qsim_core.h**

- [ ] **Step 16: Commit**

```bash
git add include/qsim_core.h
git commit -m "feat: declare new C ABI functions in header"
```

---

### Task 6: python/qsim_core/core.py — 增加 Python 封装

**Files:**
- Modify: `python/qsim_core/core.py:68-85` (dllexport ffirse 区域) 和 `Gate` 类工厂方法区域

#### 6.1 增加 ctypes 绑定（在 h/s/t 的 for 循环之后添加）：

在 `for _name in ("x", "y", "z", "h", "s", "t"):` → `fn.restype = ctypes.c_int` 之后（约第 71 行之后），追加：

```python
for _name in ("sx", "sy", "i"):
    fn = getattr(_lib, f"qsc_apply_{_name}")
    fn.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
    fn.restype = ctypes.c_int
```

在 `for _name in ("cx", "cz", "swap"):` 之后（约第 86 行之后），追加：

```python
fn = getattr(_lib, "qsc_apply_ch")
fn.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_size_t]
fn.restype = ctypes.c_int
```

在 `for _name in ("ccx", "cswap"):` 之后（约第 82 行之后），追加：

```python
fn = getattr(_lib, "qsc_apply_ccz")
fn.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_size_t, ctypes.c_size_t]
fn.restype = ctypes.c_int
```

#### 6.2 增加 Gate 工厂方法

在 `Gate.td()` 静态方法之后追加：

```python
    @staticmethod
    def sx(target: int) -> "Gate":
        return Gate("sx", (target,))

    @staticmethod
    def sy(target: int) -> "Gate":
        return Gate("sy", (target,))

    @staticmethod
    def i(target: int) -> "Gate":
        return Gate("i", (target,))

    @staticmethod
    def ch(control: int, target: int) -> "Gate":
        return Gate("ch", (control, target))

    @staticmethod
    def ccz(control_a: int, control_b: int, target: int) -> "Gate":
        return Gate("ccz", (control_a, control_b, target))
```

#### 6.3 apply_gate 分发

在 `apply_gate` 的 `if name in {"x", "y", "z", "h", "s", "t", "sd", "td"}:` 条件中追加新单比特门名：

```python
        if name in {"x", "y", "z", "h", "s", "t", "sd", "td", "sx", "sy", "i"}:
```

在 `if name in {"cx", "cz", "cy", "swap"}:` 条件中追加：

```python
        if name in {"cx", "cz", "cy", "swap", "ch"}:
```

在 `if name in {"ccx", "cswap"}:` 条件中追加：

```python
        if name in {"ccx", "cswap", "ccz"}:
```

- [ ] **Step 17: 编辑 core.py**

- [ ] **Step 18: Commit**

```bash
git add python/qsim_core/core.py
git commit -m "feat: add Python bindings for Sx, Sy, I, CH, CCZ"
```

---

### Task 7: examples/verify_gates.rs — 追加 5 个新门的验证

**Files:**
- Modify: `examples/verify_gates.rs:568-627` (CSWAP 验证之后，最终报告之前)

#### 7.1 SX (√X) 验证

SX 矩阵 = `[[0.5+0.5i, 0.5-0.5i], [0.5-0.5i, 0.5+0.5i]]`

- 幺正性
- 矩阵分量验证
- SX² = X (即：`mat_mul(sx, sx, 2)` 等于 X 矩阵)
- SX⁴ = I

```rust
    // SX (√X)
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_sx(t).unwrap());
        v.check("SX is unitary", is_unitary(&mat, 2));
        let mut ok = true;
        ok &= assert_close(mat[0].re, 0.5) && assert_close(mat[0].im, 0.5);
        ok &= assert_close(mat[1].re, 0.5) && assert_close(mat[1].im, -0.5);
        ok &= assert_close(mat[2].re, 0.5) && assert_close(mat[2].im, -0.5);
        ok &= assert_close(mat[3].re, 0.5) && assert_close(mat[3].im, 0.5);
        v.check("SX = [[0.5+0.5i, 0.5-0.5i],[0.5-0.5i, 0.5+0.5i]]", ok);
        // SX² = X
        let sx2 = mat_mul(&mat, &mat, 2);
        let x_mat = build_1q_matrix(&mut |s, t| s.apply_x(t).unwrap());
        let mut sx2x = true;
        for i in 0..4 {
            sx2x &= assert_close(sx2[i].re, x_mat[i].re) && assert_close(sx2[i].im, x_mat[i].im);
        }
        v.check("SX² = X", sx2x);
        // SX⁴ = I
        let sx4 = mat_mul(&sx2, &sx2, 2);
        v.check("SX⁴ = I", mat_is_identity(&sx4, 2));
    }
```

- [ ] **Step 19: 插入 SX 验证**

#### 7.2 SY (√Y = RY(π/2)) 验证

- 幺正性
- 矩阵分量验证

```rust
    // SY (√Y, RY(π/2))
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_sy(t).unwrap());
        v.check("SY is unitary", is_unitary(&mat, 2));
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let mut ok = true;
        ok &= assert_close(mat[0].re, s) && assert_close(mat[0].im, 0.0);
        ok &= assert_close(mat[1].re, -s) && assert_close(mat[1].im, 0.0);
        ok &= assert_close(mat[2].re, s) && assert_close(mat[2].im, 0.0);
        ok &= assert_close(mat[3].re, s) && assert_close(mat[3].im, 0.0);
        v.check("SY = [[s,-s],[s,s]]", ok);
    }
```

- [ ] **Step 20: 插入 SY 验证**

#### 7.3 I (Identity) 验证

- 幺正性
- I = 恒等矩阵

```rust
    // I (Identity)
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_i(t).unwrap());
        v.check("I is unitary", is_unitary(&mat, 2));
        v.check("I = [[1,0],[0,1]]", mat_is_identity(&mat, 2));
    }
```

- [ ] **Step 21: 插入 I 验证**

#### 7.4 CH (Controlled-Hadamard) 验证

- 2-qubit 门，control=0, target=1
- 幺正性
- CH² = I

```rust
    // CH (Controlled-H)
    {
        let mat = build_2q_matrix(&mut |s, c, t| s.apply_ch(c, t).unwrap());
        v.check("CH is unitary", is_unitary(&mat, 4));
        // CH = diag(1, 1, H) — when q0=0: identity on q1; when q0=1: H on q1
        // |00⟩ (col0) → |00⟩ (row0), |01⟩ (col1) → |01⟩ (row1)
        // |10⟩ (col2) → (|0⟩+|1⟩)/√2⊗|0⟩? Actually H on target, control active
        // index = q1*2+q0: |10⟩ (col=2, q0=0,q1=1) when control=0? Wait.
        // control=0(LSB), target=1. When q0=0 → no effect. When q0=1 → H on q1.
        // |00⟩(col0)→|00⟩(row0), |01⟩(col1)→|01⟩(row1): unchanged when ctrl=0
        // |10⟩(col2,q0=0,q1=1)→|10⟩(row2): ctrl=0, unchanged
        // |11⟩(col3,q0=1,q1=1)→H on q1: q1 is 1→H|1⟩=(|0⟩-|1⟩)/√2
        //   → (|0⟩-|1⟩)/√2 on q1, |1⟩ on q0 → state = (|10⟩-|11⟩)/√2
        //   So mat at col3: row2=1/√2, row3=-1/√2
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let mut ok = true;
        // col0 (|00⟩) → row0
        ok &= assert_close(mat[0].re, 1.0) && assert_close(mat[0].im, 0.0);
        // col1 (|01⟩) → row1
        ok &= assert_close(mat[5].re, 1.0) && assert_close(mat[5].im, 0.0);
        // col2 (|10⟩) → row2, unchanged
        ok &= assert_close(mat[10].re, 1.0) && assert_close(mat[10].im, 0.0);
        // col3 (|11⟩) → (|10⟩-|11⟩)/√2 → row2=1/√2, row3=-1/√2
        ok &= assert_close(mat[11].re, s) && assert_close(mat[11].im, 0.0);    // col3→row2
        ok &= assert_close(mat[15].re, -s) && assert_close(mat[15].im, 0.0);   // col3→row3
        v.check("CH: ctrl=0→I, ctrl=1→H", ok);
        // CH² = I
        let ch2 = mat_mul(&mat, &mat, 4);
        v.check("CH² = I", mat_is_identity(&ch2, 4));
    }
```

- [ ] **Step 22: 插入 CH 验证**

#### 7.5 CCZ (Controlled-Controlled-Z) 验证

- 3-qubit 门
- 幺正性
- CCZ² = I
- 在 |111⟩ 上加相位 -1

```rust
    // CCZ (Controlled-Controlled-Z)
    {
        let mat = build_3q_matrix(&mut |s, ca, cb, t| s.apply_ccz(ca, cb, t).unwrap());
        v.check("CCZ is unitary", is_unitary(&mat, 8));
        // CCZ = diag(1,1,1,1,1,1,1,-1) in the basis where q0/q1 both active
        // Encoding: index = q2*4+q1*2+q0 (q0=LSB)
        // Controls q0,q1; target q2. When q0=q1=1, apply Z to q2.
        // Only |111⟩ gets phase -1: col7→row7 = -1
        let mut ok = true;
        for i in 0..8 {
            let expected = if i == 7 { -1.0 } else { 1.0 };
            ok &= assert_close(mat[i*8 + i].re, expected)
               && assert_close(mat[i*8 + i].im, 0.0);
        }
        v.check("CCZ: |111⟩→ -|111⟩, rest I", ok);
        // CCZ² = I
        let ccz2 = mat_mul(&mat, &mat, 8);
        v.check("CCZ² = I", mat_is_identity(&ccz2, 8));
    }
```

- [ ] **Step 23: 插入 CCZ 验证**

- [ ] **Step 24: Commit**

```bash
git add examples/verify_gates.rs
git commit -m "test: add gate verification for Sx, Sy, I, CH, CCZ"
```

---

### Task 8: 全量回归测试

- [ ] **Step 25: 编译**

```bash
cargo build --release 2>&1
```

预期：零错误，零警告。

- [ ] **Step 26: 运行 Rust 单元测试**

```bash
cargo test 2>&1
```

预期：所有测试通过（包括 ffi.rs 的 FFI 测试和 state.rs 的~55个单元测试）。

- [ ] **Step 27: 运行门验证**

```bash
cargo run --example verify_gates
```

预期：46 项验证全部通过。最终输出 `{passed}/{total} passed, 0 failed`。

- [ ] **Step 28: 验证 WASM 编译（无 Rayon）**

```bash
cargo build --target wasm32-unknown-unknown --release 2>&1
```

预期：编译通过。WASM 目标不链接 Rayon，但新增代码不含 `#[cfg]` 依赖 Rayon 的函数。

- [ ] **Step 29: 最终 commit**

```bash
git add -A && cargo build --release && cargo test && cargo run --example verify_gates
git commit --allow-empty -m "chore: verify full regression after gate additions"
```

---

## 完成定义

- [ ] 5 个新门在 `gate.rs` 枚举中定义
- [ ] 5 个 `apply_*` 方法在 `state.rs` 中实现并接入 `apply_gate`
- [ ] 5 个 `#[wasm_bindgen]` 方法在 `wasm.rs` 中暴露
- [ ] 5 个 `extern "C" fn` 在 `ffi.rs` 中暴露
- [ ] 5 个声明在 `include/qsim_core.h` 中
- [ ] 5 个静态工厂方法 + 3 个 dispatch arm 在 `python/qsim_core/core.py` 中
- [ ] 5 组验证测试在 `examples/verify_gates.rs` 中
- [ ] `cargo test` — 全通过
- [ ] `cargo run --example verify_gates` — 无失败
- [ ] `cargo build --target wasm32-unknown-unknown --release` — 通过

---

**文档版本:** 2025-07-08-v1  
**下一步:** 阶段2 — 新建 `qsim_mvp` 适配层 crate
