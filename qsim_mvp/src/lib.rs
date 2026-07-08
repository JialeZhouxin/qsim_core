use qsim_core::{Complex, State};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

// ── Input types (matching mvp_qcp CircuitModel JSON) ────────────────

#[derive(Deserialize)]
struct CircuitModelInput {
    #[serde(rename = "numQubits")]
    num_qubits: usize,
    operations: Vec<OperationOrModule>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OperationOrModule {
    Op(SerdeOperation),
    #[allow(dead_code)]
    Module(serde_json::Value),
}

#[derive(Deserialize, Clone)]
struct SerdeOperation {
    gate: String,
    targets: Vec<usize>,
    #[serde(default)]
    controls: Vec<usize>,
    #[serde(default)]
    params: Vec<f64>,
    #[serde(default)]
    layer: usize,
}

// ── Output types (matching mvp_qcp SimulationAnalysis) ──────────────

#[derive(Serialize)]
struct SimulationAnalysisOutput {
    probabilities: serde_json::Map<String, serde_json::Value>,
    #[serde(rename = "blochVectors")]
    bloch_vectors: Vec<BlochVectorJson>,
    statevector: serde_json::Map<String, serde_json::Value>,
}

#[derive(Serialize)]
struct BlochVectorJson {
    x: f64,
    y: f64,
    z: f64,
}

// ── WASM entry point ────────────────────────────────────────────────

#[wasm_bindgen]
pub fn simulate(json: &str) -> Result<String, JsValue> {
    let input: CircuitModelInput = serde_json::from_str(json).map_err(|e| {
        JsValue::from_str(&format!("JSON parse error: {e}"))
    })?;

    if input.num_qubits == 0 || input.num_qubits > 14 {
        return Err(JsValue::from_str(&format!(
            "numQubits must be 1..=14, got {}",
            input.num_qubits
        )));
    }

    // Filter out ModuleInstance wrappers, keep only bare Operations
    let ops: Vec<SerdeOperation> = input
        .operations
        .into_iter()
        .filter_map(|oom| match oom {
            OperationOrModule::Op(op) => Some(op),
            OperationOrModule::Module(_) => None,
        })
        .collect();

    // Sort by layer (stable sort: same-layer ops keep original order)
    let mut sorted_ops = ops;
    sorted_ops.sort_by_key(|op| op.layer);

    let mut state = State::new_zero(input.num_qubits)
        .map_err(|e| JsValue::from_str(&e.to_string()))?;

    for op in &sorted_ops {
        apply_op(&mut state, op)
            .map_err(|e| JsValue::from_str(&format!("gate '{}': {e}", op.gate)))?;
    }

    let json = format_output(&state).map_err(|e| JsValue::from_str(&e))?;
    Ok(json)
}

// ── Gate dispatch ───────────────────────────────────────────────────

fn apply_op(state: &mut State, op: &SerdeOperation) -> Result<(), String> {
    let t = |i: usize| {
        op.targets
            .get(i)
            .copied()
            .ok_or_else(|| "missing target".to_string())
    };
    let c0 = || op.controls.first().copied();
    let c1 = || op.controls.get(1).copied();
    let p = |i: usize| {
        op.params
            .get(i)
            .copied()
            .ok_or_else(|| "missing param".to_string())
    };

    match op.gate.as_str() {
        // ── single-qubit ──
        "i" => state.apply_i(t(0)?).map_err(|e| e.to_string()),
        "x" => state.apply_x(t(0)?).map_err(|e| e.to_string()),
        "y" => state.apply_y(t(0)?).map_err(|e| e.to_string()),
        "z" => state.apply_z(t(0)?).map_err(|e| e.to_string()),
        "h" => state.apply_h(t(0)?).map_err(|e| e.to_string()),
        "sx" => state.apply_sx(t(0)?).map_err(|e| e.to_string()),
        "sy" => state.apply_sy(t(0)?).map_err(|e| e.to_string()),
        "s" => state.apply_s(t(0)?).map_err(|e| e.to_string()),
        "sdg" => state.apply_sd(t(0)?).map_err(|e| e.to_string()),
        "t" => state.apply_t(t(0)?).map_err(|e| e.to_string()),
        "tdg" => state.apply_td(t(0)?).map_err(|e| e.to_string()),
        "rx" => state.apply_rx(t(0)?, p(0)?).map_err(|e| e.to_string()),
        "ry" => state.apply_ry(t(0)?, p(0)?).map_err(|e| e.to_string()),
        "rz" => state.apply_rz(t(0)?, p(0)?).map_err(|e| e.to_string()),
        "p" => {
            // Phase(λ) = diag(1, e^{iλ})
            let lam = p(0)?;
            let mat = [
                Complex::new(1.0, 0.0),
                Complex::new(0.0, 0.0),
                Complex::new(0.0, 0.0),
                Complex::new(lam.cos(), lam.sin()),
            ];
            state.apply_matrix1(t(0)?, &mat).map_err(|e| e.to_string())
        }

        // "u" → U3(θ, φ, λ) via apply_matrix1
        "u" => {
            let (theta, phi, lam) = (p(0)?, p(1)?, p(2)?);
            let mat = u3_matrix(theta, phi, lam);
            state.apply_matrix1(t(0)?, &mat).map_err(|e| e.to_string())
        }

        // ── two-qubit controlled ──
        "cx" => state
            .apply_cx(c0().ok_or("cx needs control")?, t(0)?)
            .map_err(|e| e.to_string()),
        "cy" => state
            .apply_cy(c0().ok_or("cy needs control")?, t(0)?)
            .map_err(|e| e.to_string()),
        "cz" => state
            .apply_cz(c0().ok_or("cz needs control")?, t(0)?)
            .map_err(|e| e.to_string()),
        "ch" => state
            .apply_ch(c0().ok_or("ch needs control")?, t(0)?)
            .map_err(|e| e.to_string()),

        // Controlled Phase: diag(1, 1, 1, e^{iλ})
        "cp" => {
            let lam = p(0)?;
            let ctrl = c0().ok_or("cp needs control")?;
            let tgt = t(0)?;
            let mat = [
                Complex::new(1.0, 0.0), Complex::new(0.0, 0.0), Complex::new(0.0, 0.0), Complex::new(0.0, 0.0),
                Complex::new(0.0, 0.0), Complex::new(1.0, 0.0), Complex::new(0.0, 0.0), Complex::new(0.0, 0.0),
                Complex::new(0.0, 0.0), Complex::new(0.0, 0.0), Complex::new(1.0, 0.0), Complex::new(0.0, 0.0),
                Complex::new(0.0, 0.0), Complex::new(0.0, 0.0), Complex::new(0.0, 0.0), Complex::new(lam.cos(), lam.sin()),
            ];
            state.apply_matrix2(ctrl, tgt, &mat).map_err(|e| e.to_string())
        }

        "swap" => state.apply_swap(t(0)?, t(1)?).map_err(|e| e.to_string()),

        // ── three-qubit ──
        "ccx" => state
            .apply_ccx(
                c0().ok_or("ccx needs control_a")?,
                c1().ok_or("ccx needs control_b")?,
                t(0)?,
            )
            .map_err(|e| e.to_string()),
        "ccz" => state
            .apply_ccz(
                c0().ok_or("ccz needs control_a")?,
                c1().ok_or("ccz needs control_b")?,
                t(0)?,
            )
            .map_err(|e| e.to_string()),
        "cswap" => state
            .apply_cswap(c0().ok_or("cswap needs control")?, t(0)?, t(1)?)
            .map_err(|e| e.to_string()),

        // ── two-qubit parametric (custom matrices) ──
        "rxx" => {
            let mat = rxx_matrix(p(0)?);
            state
                .apply_matrix2(t(0)?, t(1)?, &mat)
                .map_err(|e| e.to_string())
        }
        "ryy" => {
            let mat = ryy_matrix(p(0)?);
            state
                .apply_matrix2(t(0)?, t(1)?, &mat)
                .map_err(|e| e.to_string())
        }
        "rzz" => {
            let mat = rzz_matrix(p(0)?);
            state
                .apply_matrix2(t(0)?, t(1)?, &mat)
                .map_err(|e| e.to_string())
        }
        "rzx" => {
            let mat = rzx_matrix(p(0)?);
            state
                .apply_matrix2(t(0)?, t(1)?, &mat)
                .map_err(|e| e.to_string())
        }

        // ── measurement (no-op for ideal simulation) ──
        "m" => Ok(()),

        other => Err(format!("unknown gate: {other}")),
    }
}

// ── Matrix constructors ─────────────────────────────────────────────

fn u3_matrix(theta: f64, phi: f64, lam: f64) -> [Complex; 4] {
    let half = theta * 0.5;
    let c = half.cos();
    let s = half.sin();
    [
        Complex::new(c, 0.0),
        Complex::new(-s * lam.cos(), -s * lam.sin()),
        Complex::new(s * phi.cos(), s * phi.sin()),
        Complex::new(c * (phi + lam).cos(), c * (phi + lam).sin()),
    ]
}

fn rxx_matrix(theta: f64) -> [Complex; 16] {
    let half = theta * 0.5;
    let c = half.cos();
    let s = half.sin();
    let zero = Complex::new(0.0, 0.0);
    let cm = Complex::new(c, 0.0);
    let mis = Complex::new(0.0, -s);
    [
        cm, zero, zero, mis,
        zero, cm, mis, zero,
        zero, mis, cm, zero,
        mis, zero, zero, cm,
    ]
}

fn ryy_matrix(theta: f64) -> [Complex; 16] {
    let half = theta * 0.5;
    let c = half.cos();
    let s = half.sin();
    let zero = Complex::new(0.0, 0.0);
    let cm = Complex::new(c, 0.0);
    let mis = Complex::new(0.0, -s);
    let is = Complex::new(0.0, s);
    [
        cm, zero, zero, is,
        zero, cm, mis, zero,
        zero, mis, cm, zero,
        is, zero, zero, cm,
    ]
}

fn rzz_matrix(theta: f64) -> [Complex; 16] {
    let half = theta * 0.5;
    let zero = Complex::new(0.0, 0.0);
    let p = Complex::new(half.cos(), -half.sin()); // e^{-iθ/2}
    let m = Complex::new(half.cos(), half.sin());  // e^{+iθ/2}
    [
        p, zero, zero, zero,
        zero, m, zero, zero,
        zero, zero, m, zero,
        zero, zero, zero, p,
    ]
}

fn rzx_matrix(theta: f64) -> [Complex; 16] {
    let half = theta * 0.5;
    let c = Complex::new(half.cos(), 0.0);
    let mis = Complex::new(0.0, -half.sin());
    let is = Complex::new(0.0, half.sin());
    let zero = Complex::new(0.0, 0.0);
    [
        c, mis, zero, zero,
        mis, c, zero, zero,
        zero, zero, c, is,
        zero, zero, is, c,
    ]
}

// ── Bloch vector computation ────────────────────────────────────────

fn compute_bloch_vectors(state: &State) -> Vec<BlochVectorJson> {
    let n = state.num_qubits();
    let mut vectors = Vec::with_capacity(n);
    let reals = state.reals();
    let imags = state.imags();
    let dim = state.len();

    for qubit in 0..n {
        let mask = 1usize << qubit;
        let mut x = 0.0f64;
        let mut y = 0.0f64;
        let mut z = 0.0f64;

        // Iterate over basis pairs (i, i|mask) where i & mask == 0
        let block = mask << 1;
        let mut base = 0usize;
        while base < dim {
            let max_offset = mask.min(dim - base);
            for offset in 0..max_offset {
                let i = base | offset;
                let j = i | mask;
                if j >= dim {
                    continue;
                }
                let a_re = reals[i];
                let a_im = imags[i];
                let b_re = reals[j];
                let b_im = imags[j];
                x += 2.0 * (a_re * b_re + a_im * b_im);
                y += 2.0 * (a_re * b_im - a_im * b_re);
                z += a_re * a_re + a_im * a_im - b_re * b_re - b_im * b_im;
            }
            base += block;
        }
        vectors.push(BlochVectorJson { x, y, z });
    }
    vectors
}

// ── Output formatting ───────────────────────────────────────────────

fn format_basis_label(index: usize, num_qubits: usize) -> String {
    format!("{:0width$b}", index, width = num_qubits)
}

fn format_output(state: &State) -> Result<String, String> {
    let reals = state.reals();
    let imags = state.imags();
    let n = state.num_qubits();
    let dim = state.len();

    let mut probabilities = serde_json::Map::new();
    let mut statevector = serde_json::Map::new();

    for i in 0..dim {
        let label = format_basis_label(i, n);
        let prob = reals[i] * reals[i] + imags[i] * imags[i];
        probabilities.insert(
            label.clone(),
            serde_json::Value::Number(
                serde_json::Number::from_f64(prob).ok_or("non-finite probability")?,
            ),
        );
        statevector.insert(
            label,
            serde_json::json!({
                "real": reals[i],
                "imag": imags[i],
            }),
        );
    }

    let bloch_vectors = compute_bloch_vectors(state);

    let output = SimulationAnalysisOutput {
        probabilities,
        bloch_vectors,
        statevector,
    };

    serde_json::to_string(&output).map_err(|e| e.to_string())
}

// ── Tests ───────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_basis_label() {
        assert_eq!(format_basis_label(0, 3), "000");
        assert_eq!(format_basis_label(5, 3), "101");
        assert_eq!(format_basis_label(7, 3), "111");
        assert_eq!(format_basis_label(0, 1), "0");
        assert_eq!(format_basis_label(1, 1), "1");
    }

    #[test]
    fn test_u3_identity() {
        let m = u3_matrix(0.0, 0.0, 0.0);
        assert!((m[0].re - 1.0).abs() < 1e-12);
        assert!((m[3].re - 1.0).abs() < 1e-12);
        assert!(m[1].re.abs() < 1e-12 && m[1].im.abs() < 1e-12);
        assert!(m[2].re.abs() < 1e-12 && m[2].im.abs() < 1e-12);
    }

    #[test]
    fn test_u3_hadamard() {
        // U3(π/2, 0, π) ≈ H (up to global phase)
        let m = u3_matrix(std::f64::consts::FRAC_PI_2, 0.0, std::f64::consts::PI);
        let s = 1.0 / 2.0_f64.sqrt();
        assert!((m[0].re - s).abs() < 1e-12);
        assert!((m[1].re - s).abs() < 1e-12);
        assert!((m[2].re - s).abs() < 1e-12);
        assert!((m[3].re + s).abs() < 1e-12); // -1/√2
    }

    #[test]
    fn test_rxx_identity() {
        let m = rxx_matrix(0.0);
        // Should be identity
        for i in [0, 5, 10, 15] {
            assert!((m[i].re - 1.0).abs() < 1e-12);
        }
    }

    #[test]
    fn test_rzz_identity() {
        let m = rzz_matrix(0.0);
        for i in [0, 5, 10, 15] {
            assert!((m[i].re - 1.0).abs() < 1e-12);
        }
    }

    #[test]
    fn test_bloch_zero_state() {
        let state = State::new_zero(2).unwrap();
        let bv = compute_bloch_vectors(&state);
        assert_eq!(bv.len(), 2);
        for v in &bv {
            assert!(v.x.abs() < 1e-12);
            assert!(v.y.abs() < 1e-12);
            assert!((v.z - 1.0).abs() < 1e-12);
        }
    }

    #[test]
    fn test_bloch_x_state() {
        let mut state = State::new_zero(1).unwrap();
        // |+⟩ = H|0⟩ → Bloch (1, 0, 0)
        state.apply_h(0).unwrap();
        let bv = compute_bloch_vectors(&state);
        assert!((bv[0].x - 1.0).abs() < 1e-12);
        assert!(bv[0].y.abs() < 1e-12);
        assert!(bv[0].z.abs() < 1e-12);
    }

    #[test]
    fn test_bell_state_output() {
        let mut state = State::new_zero(2).unwrap();
        state.apply_h(0).unwrap();
        state.apply_cx(0, 1).unwrap();
        let json = format_output(&state).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let probs = &parsed["probabilities"];
        let p00 = probs["00"].as_f64().unwrap();
        let p11 = probs["11"].as_f64().unwrap();
        let p01 = probs["01"].as_f64().unwrap();
        let p10 = probs["10"].as_f64().unwrap();
        assert!((p00 - 0.5).abs() < 1e-12);
        assert!((p11 - 0.5).abs() < 1e-12);
        assert!(p01 < 1e-12);
        assert!(p10 < 1e-12);
    }

    #[test]
    fn test_unknown_gate_error() {
        let op = SerdeOperation {
            gate: "unknown_gate".into(),
            targets: vec![0],
            controls: vec![],
            params: vec![],
            layer: 0,
        };
        let mut state = State::new_zero(1).unwrap();
        let err = apply_op(&mut state, &op).unwrap_err();
        assert!(err.contains("unknown gate"));
    }

    #[test]
    fn test_measure_noop() {
        let op = SerdeOperation {
            gate: "m".into(),
            targets: vec![0],
            controls: vec![],
            params: vec![],
            layer: 0,
        };
        let mut state = State::new_zero(2).unwrap();
        state.apply_h(0).unwrap();
        apply_op(&mut state, &op).unwrap();
        // State unchanged (still entangled with H applied)
        let reals = state.reals();
        let s = 1.0 / 2.0_f64.sqrt();
        assert!((reals[0] - s).abs() < 1e-12);
    }
}
