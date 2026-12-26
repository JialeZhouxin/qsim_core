//! WASM→JS bridge layer via wasm-bindgen.
//!
//! Exposes `QsimState` — a JS-callable wrapper around the Rust `State` core.
//! Only compiled for `wasm32` target.

use wasm_bindgen::prelude::*;

use crate::{Circuit, Gate, QscError, State};

/// JS-callable quantum state wrapper. Holds a Rust `State` internally;
/// JS never sees the inner layout.
#[wasm_bindgen]
pub struct QsimState {
    inner: State,
}

/// Measurement result (bridge-layer type; core `CollapseResult` stays
/// free of wasm_bindgen attributes).
#[wasm_bindgen]
pub struct WasmCollapseResult {
    pub outcome: u8,
    pub probability: f64,
}

#[wasm_bindgen]
impl QsimState {
    /// Construct an n-qubit |0...0⟩ state.
    #[wasm_bindgen(constructor)]
    pub fn new(num_qubits: usize) -> Result<QsimState, JsValue> {
        State::new_zero(num_qubits)
            .map(|s| QsimState { inner: s })
            .map_err(err_to_js)
    }

    pub fn num_qubits(&self) -> usize {
        self.inner.num_qubits()
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    // --- single-qubit gates ---
    pub fn apply_x(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_x(target).map_err(err_to_js)
    }
    pub fn apply_y(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_y(target).map_err(err_to_js)
    }
    pub fn apply_z(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_z(target).map_err(err_to_js)
    }
    pub fn apply_h(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_h(target).map_err(err_to_js)
    }
    pub fn apply_s(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_s(target).map_err(err_to_js)
    }
    pub fn apply_sd(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_sd(target).map_err(err_to_js)
    }
    pub fn apply_t(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_t(target).map_err(err_to_js)
    }
    pub fn apply_td(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_td(target).map_err(err_to_js)
    }
    pub fn apply_sx(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_sx(target).map_err(err_to_js)
    }
    pub fn apply_sy(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_sy(target).map_err(err_to_js)
    }
    pub fn apply_i(&mut self, target: usize) -> Result<(), JsValue> {
        self.inner.apply_i(target).map_err(err_to_js)
    }

    // --- rotation gates ---
    pub fn apply_rx(&mut self, target: usize, theta: f64) -> Result<(), JsValue> {
        self.inner.apply_rx(target, theta).map_err(err_to_js)
    }
    pub fn apply_ry(&mut self, target: usize, theta: f64) -> Result<(), JsValue> {
        self.inner.apply_ry(target, theta).map_err(err_to_js)
    }
    pub fn apply_rz(&mut self, target: usize, theta: f64) -> Result<(), JsValue> {
        self.inner.apply_rz(target, theta).map_err(err_to_js)
    }

    // --- two-qubit gates ---
    pub fn apply_cx(&mut self, control: usize, target: usize) -> Result<(), JsValue> {
        self.inner.apply_cx(control, target).map_err(err_to_js)
    }
    pub fn apply_cy(&mut self, control: usize, target: usize) -> Result<(), JsValue> {
        self.inner.apply_cy(control, target).map_err(err_to_js)
    }
    pub fn apply_cz(&mut self, control: usize, target: usize) -> Result<(), JsValue> {
        self.inner.apply_cz(control, target).map_err(err_to_js)
    }
    pub fn apply_swap(&mut self, a: usize, b: usize) -> Result<(), JsValue> {
        self.inner.apply_swap(a, b).map_err(err_to_js)
    }
    pub fn apply_ch(&mut self, control: usize, target: usize) -> Result<(), JsValue> {
        self.inner.apply_ch(control, target).map_err(err_to_js)
    }

    // --- three-qubit gates ---
    pub fn apply_ccx(&mut self, ca: usize, cb: usize, target: usize) -> Result<(), JsValue> {
        self.inner.apply_ccx(ca, cb, target).map_err(err_to_js)
    }
    pub fn apply_cswap(&mut self, control: usize, a: usize, b: usize) -> Result<(), JsValue> {
        self.inner.apply_cswap(control, a, b).map_err(err_to_js)
    }
    pub fn apply_ccz(&mut self, ca: usize, cb: usize, target: usize) -> Result<(), JsValue> {
        self.inner.apply_ccz(ca, cb, target).map_err(err_to_js)
    }

    // --- arbitrary matrix gates ---
    /// Apply a 1q unitary given as re/im Float64Arrays of length 4.
    pub fn apply_matrix1(&mut self, target: usize, re: &[f64], im: &[f64]) -> Result<(), JsValue> {
        let matrix = build_matrix::<4>(re, im)?;
        self.inner.apply_matrix1(target, &matrix).map_err(err_to_js)
    }

    /// Apply a 2q unitary given as re/im Float64Arrays of length 16.
    pub fn apply_matrix2(
        &mut self,
        q0: usize,
        q1: usize,
        re: &[f64],
        im: &[f64],
    ) -> Result<(), JsValue> {
        let matrix = build_matrix::<16>(re, im)?;
        self.inner.apply_matrix2(q0, q1, &matrix).map_err(err_to_js)
    }

    // --- exports ---
    /// Probability distribution → Float64Array (length 2^n).
    /// Vec<f64> return auto-converts to Float64Array via wasm-bindgen.
    pub fn probabilities(&self) -> Result<Vec<f64>, JsValue> {
        let mut buf = vec![0.0; self.inner.len()];
        self.inner.probabilities_into(&mut buf).map_err(err_to_js)?;
        Ok(buf)
    }

    /// State vector real parts → Float64Array (SoA, length 2^n).
    pub fn state_reals(&self) -> Result<Vec<f64>, JsValue> {
        let mut re = vec![0.0; self.inner.len()];
        let mut im = vec![0.0; self.inner.len()];
        self.inner
            .copy_state_into(&mut re, &mut im)
            .map_err(err_to_js)?;
        Ok(re)
    }

    /// State vector imaginary parts → Float64Array (SoA, length 2^n).
    pub fn state_imags(&self) -> Result<Vec<f64>, JsValue> {
        let mut re = vec![0.0; self.inner.len()];
        let mut im = vec![0.0; self.inner.len()];
        self.inner
            .copy_state_into(&mut re, &mut im)
            .map_err(err_to_js)?;
        Ok(im)
    }

    // --- measurement ---
    pub fn collapse_qubit(&mut self, qubit: usize, u: f64) -> Result<WasmCollapseResult, JsValue> {
        self.inner
            .collapse_qubit(qubit, u)
            .map(|r| WasmCollapseResult {
                outcome: r.outcome,
                probability: r.probability,
            })
            .map_err(err_to_js)
    }
}

/// JS-callable gate encoding — variant-for-variant image of `Gate`.
///
/// - `kind`: "x","y","z","h","s","sd","t","td","sx","sy","i","rx","ry","rz",
///   "cx","cy","cz","ch","swap","ccx","cswap","ccz","matrix1","matrix2".
/// - `targets`: 1q → [target]; CX/CY/CZ/CH → [control, target]; Swap → [a, b];
///   CCX/CCZ → [control_a, control_b, target]; CSWAP → [control, a, b];
///   Matrix2 → [q0, q1].
/// - `params[0]`: theta for Rx/Ry/Rz.
/// - `matrix_re`/`matrix_im`: Matrix1 uses 4 entries, Matrix2 uses 16; empty
///   otherwise.
#[wasm_bindgen]
pub struct QsimGate {
    kind: String,
    targets: Vec<u32>,
    params: Vec<f64>,
    matrix_re: Vec<f64>,
    matrix_im: Vec<f64>,
}

#[wasm_bindgen]
impl QsimGate {
    #[wasm_bindgen(constructor)]
    pub fn new(
        kind: String,
        targets: Vec<u32>,
        params: Vec<f64>,
        matrix_re: Vec<f64>,
        matrix_im: Vec<f64>,
    ) -> QsimGate {
        QsimGate {
            kind,
            targets,
            params,
            matrix_re,
            matrix_im,
        }
    }

    #[wasm_bindgen(getter)]
    pub fn kind(&self) -> String {
        self.kind.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn targets(&self) -> Vec<u32> {
        self.targets.clone()
    }

    // ponytail: Option instead of bare Vec — wasm-bindgen 0.2.126 crashes on
    // getters returning an empty Vec (`__wbindgen_malloc(0)` → null pointer).
    // Upgrade path: bump wasm-bindgen once upstream fixes empty-Vec returns.
    #[wasm_bindgen(getter)]
    pub fn params(&self) -> Option<Vec<f64>> {
        (!self.params.is_empty()).then(|| self.params.clone())
    }

    #[wasm_bindgen(getter)]
    pub fn matrix_re(&self) -> Option<Vec<f64>> {
        (!self.matrix_re.is_empty()).then(|| self.matrix_re.clone())
    }

    #[wasm_bindgen(getter)]
    pub fn matrix_im(&self) -> Option<Vec<f64>> {
        (!self.matrix_im.is_empty()).then(|| self.matrix_im.clone())
    }
}

/// Compile a gate sequence through the gate-fusion compiler. Returns the
/// compiled sequence (never longer than the input); throws on invalid kind or
/// out-of-range qubit.
///
/// Note: the input `gates` array is consumed (wasm-bindgen moves ownership of
/// exported structs into Rust); JS must not touch it after the call.
#[wasm_bindgen]
pub fn compile(num_qubits: usize, gates: Vec<QsimGate>) -> Result<Vec<QsimGate>, JsValue> {
    let gates: Vec<Gate> = gates
        .iter()
        .map(gate_from_js)
        .collect::<Result<_, _>>()
        .map_err(err_to_js)?;
    let circuit = Circuit::from_gates(num_qubits, gates).map_err(err_to_js)?;
    Ok(circuit
        .compile()
        .circuit
        .gates()
        .iter()
        .map(gate_to_js)
        .collect())
}

fn gate_to_js(gate: &Gate) -> QsimGate {
    let (kind, targets, params, matrix_re, matrix_im) = match gate {
        Gate::X { target } => ("x".into(), vec![*target as u32], vec![], vec![], vec![]),
        Gate::Y { target } => ("y".into(), vec![*target as u32], vec![], vec![], vec![]),
        Gate::Z { target } => ("z".into(), vec![*target as u32], vec![], vec![], vec![]),
        Gate::H { target } => ("h".into(), vec![*target as u32], vec![], vec![], vec![]),
        Gate::S { target } => ("s".into(), vec![*target as u32], vec![], vec![], vec![]),
        Gate::Sd { target } => ("sd".into(), vec![*target as u32], vec![], vec![], vec![]),
        Gate::T { target } => ("t".into(), vec![*target as u32], vec![], vec![], vec![]),
        Gate::Td { target } => ("td".into(), vec![*target as u32], vec![], vec![], vec![]),
        Gate::Sx { target } => ("sx".into(), vec![*target as u32], vec![], vec![], vec![]),
        Gate::Sy { target } => ("sy".into(), vec![*target as u32], vec![], vec![], vec![]),
        Gate::I { target } => ("i".into(), vec![*target as u32], vec![], vec![], vec![]),
        Gate::Rx { target, theta } => (
            "rx".into(),
            vec![*target as u32],
            vec![*theta],
            vec![],
            vec![],
        ),
        Gate::Ry { target, theta } => (
            "ry".into(),
            vec![*target as u32],
            vec![*theta],
            vec![],
            vec![],
        ),
        Gate::Rz { target, theta } => (
            "rz".into(),
            vec![*target as u32],
            vec![*theta],
            vec![],
            vec![],
        ),
        Gate::CX { control, target } => (
            "cx".into(),
            vec![*control as u32, *target as u32],
            vec![],
            vec![],
            vec![],
        ),
        Gate::CY { control, target } => (
            "cy".into(),
            vec![*control as u32, *target as u32],
            vec![],
            vec![],
            vec![],
        ),
        Gate::CZ { control, target } => (
            "cz".into(),
            vec![*control as u32, *target as u32],
            vec![],
            vec![],
            vec![],
        ),
        Gate::CH { control, target } => (
            "ch".into(),
            vec![*control as u32, *target as u32],
            vec![],
            vec![],
            vec![],
        ),
        Gate::Swap { a, b } => (
            "swap".into(),
            vec![*a as u32, *b as u32],
            vec![],
            vec![],
            vec![],
        ),
        Gate::CCX {
            control_a,
            control_b,
            target,
        } => (
            "ccx".into(),
            vec![*control_a as u32, *control_b as u32, *target as u32],
            vec![],
            vec![],
            vec![],
        ),
        Gate::CSWAP { control, a, b } => (
            "cswap".into(),
            vec![*control as u32, *a as u32, *b as u32],
            vec![],
            vec![],
            vec![],
        ),
        Gate::CCZ {
            control_a,
            control_b,
            target,
        } => (
            "ccz".into(),
            vec![*control_a as u32, *control_b as u32, *target as u32],
            vec![],
            vec![],
            vec![],
        ),
        Gate::Matrix1 { target, matrix } => (
            "matrix1".into(),
            vec![*target as u32],
            vec![],
            matrix.iter().map(|c| c.re).collect(),
            matrix.iter().map(|c| c.im).collect(),
        ),
        Gate::Matrix2 { q0, q1, matrix } => (
            "matrix2".into(),
            vec![*q0 as u32, *q1 as u32],
            vec![],
            matrix.iter().map(|c| c.re).collect(),
            matrix.iter().map(|c| c.im).collect(),
        ),
    };
    QsimGate {
        kind,
        targets,
        params,
        matrix_re,
        matrix_im,
    }
}

fn gate_from_js(gate: &QsimGate) -> Result<Gate, QscError> {
    let q = |idx: usize| -> Result<usize, QscError> {
        gate.targets
            .get(idx)
            .map(|&q| q as usize)
            .ok_or_else(|| QscError::invalid(format!("{}: missing target {idx}", gate.kind)))
    };
    Ok(match gate.kind.as_str() {
        "x" => Gate::X { target: q(0)? },
        "y" => Gate::Y { target: q(0)? },
        "z" => Gate::Z { target: q(0)? },
        "h" => Gate::H { target: q(0)? },
        "s" => Gate::S { target: q(0)? },
        "sd" => Gate::Sd { target: q(0)? },
        "t" => Gate::T { target: q(0)? },
        "td" => Gate::Td { target: q(0)? },
        "sx" => Gate::Sx { target: q(0)? },
        "sy" => Gate::Sy { target: q(0)? },
        "i" => Gate::I { target: q(0)? },
        "rx" => Gate::Rx {
            target: q(0)?,
            theta: gate.params.first().copied().unwrap_or(0.0),
        },
        "ry" => Gate::Ry {
            target: q(0)?,
            theta: gate.params.first().copied().unwrap_or(0.0),
        },
        "rz" => Gate::Rz {
            target: q(0)?,
            theta: gate.params.first().copied().unwrap_or(0.0),
        },
        "cx" => Gate::CX {
            control: q(0)?,
            target: q(1)?,
        },
        "cy" => Gate::CY {
            control: q(0)?,
            target: q(1)?,
        },
        "cz" => Gate::CZ {
            control: q(0)?,
            target: q(1)?,
        },
        "ch" => Gate::CH {
            control: q(0)?,
            target: q(1)?,
        },
        "swap" => Gate::Swap { a: q(0)?, b: q(1)? },
        "ccx" => Gate::CCX {
            control_a: q(0)?,
            control_b: q(1)?,
            target: q(2)?,
        },
        "cswap" => Gate::CSWAP {
            control: q(0)?,
            a: q(1)?,
            b: q(2)?,
        },
        "ccz" => Gate::CCZ {
            control_a: q(0)?,
            control_b: q(1)?,
            target: q(2)?,
        },
        "matrix1" => {
            if gate.matrix_re.len() < 4 || gate.matrix_im.len() < 4 {
                return Err(QscError::invalid("matrix1: need 4 re/im entries"));
            }
            let mut matrix = [crate::Complex::new(0.0, 0.0); 4];
            for idx in 0..4 {
                matrix[idx] = crate::Complex::new(gate.matrix_re[idx], gate.matrix_im[idx]);
            }
            Gate::Matrix1 {
                target: q(0)?,
                matrix,
            }
        }
        "matrix2" => {
            if gate.matrix_re.len() < 16 || gate.matrix_im.len() < 16 {
                return Err(QscError::invalid("matrix2: need 16 re/im entries"));
            }
            let mut matrix = [crate::Complex::new(0.0, 0.0); 16];
            for idx in 0..16 {
                matrix[idx] = crate::Complex::new(gate.matrix_re[idx], gate.matrix_im[idx]);
            }
            Gate::Matrix2 {
                q0: q(0)?,
                q1: q(1)?,
                matrix,
            }
        }
        other => return Err(QscError::invalid(format!("unknown gate kind: {other}"))),
    })
}

/// Re/im Float64Array pairs → `[Complex; N]`; rejects wrong lengths.
fn build_matrix<const N: usize>(re: &[f64], im: &[f64]) -> Result<[crate::Complex; N], JsValue> {
    if re.len() != N || im.len() != N {
        return Err(JsValue::from(format!(
            "matrix needs {N} re and {N} im entries, got {} and {}",
            re.len(),
            im.len()
        )));
    }
    let mut matrix = [crate::Complex::new(0.0, 0.0); N];
    for idx in 0..N {
        matrix[idx] = crate::Complex::new(re[idx], im[idx]);
    }
    Ok(matrix)
}

fn err_to_js(e: QscError) -> JsValue {
    JsValue::from(e.to_string())
}
