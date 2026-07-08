//! WASM→JS bridge layer via wasm-bindgen.
//!
//! Exposes `QsimState` — a JS-callable wrapper around the Rust `State` core.
//! Only compiled for `wasm32` target.

use wasm_bindgen::prelude::*;

use crate::{State, QscError};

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
        self.inner.copy_state_into(&mut re, &mut im).map_err(err_to_js)?;
        Ok(re)
    }

    /// State vector imaginary parts → Float64Array (SoA, length 2^n).
    pub fn state_imags(&self) -> Result<Vec<f64>, JsValue> {
        let mut re = vec![0.0; self.inner.len()];
        let mut im = vec![0.0; self.inner.len()];
        self.inner.copy_state_into(&mut re, &mut im).map_err(err_to_js)?;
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

fn err_to_js(e: QscError) -> JsValue {
    JsValue::from(e.to_string())
}
