//! Comprehensive mathematical verification of every quantum gate in qsim_core.
//!
//! For each gate we:
//! 1. Build its matrix by applying to basis states
//! 2. Verify unitarity: M† × M ≈ I
//! 3. Verify expected algebraic properties and group relations
//! 4. Cross-check identities like HXH = Z, S² = Z, T⁸ = I, etc.

use qsim_core::{Complex, State};

const TOL: f64 = 1e-12;

struct Verifier {
    passed: usize,
    failed: usize,
}

impl Verifier {
    fn new() -> Self {
        Self { passed: 0, failed: 0 }
    }

    fn check(&mut self, name: &str, ok: bool) {
        if ok {
            self.passed += 1;
            println!("  ✅ {}", name);
        } else {
            self.failed += 1;
            println!("  ❌ {}", name);
        }
    }

    fn report(&self) {
        let total = self.passed + self.failed;
        println!("\n━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
        println!("  {}/{} passed, {} failed", self.passed, total, self.failed);
        println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");
    }
}

fn assert_close(a: f64, b: f64) -> bool {
    (a - b).abs() < TOL
}

/// Build the 2ⁿ×2ⁿ matrix of a gate by applying it to each basis state.
/// Returns a flat Vec of Complex numbers in row-major order.
fn build_matrix(num_qubits: usize, apply: &mut dyn FnMut(&mut State, &[usize])) -> Vec<Complex> {
    let dim = 1 << num_qubits;
    let mut mat = vec![Complex::new(0.0, 0.0); dim * dim];

    for col in 0..dim {
        // Start from |col⟩ (encode col as binary across qubits)
        let _state = State::new_zero(num_qubits).unwrap();
        // Set amplitude at index 'col' to 1.0
        // We need to encode 'col' as the correct state. Since our qubit 0 = LSB,
        // index 'col' in the state vector corresponds to basis state |col⟩
        // But we set |col⟩ by starting from |0⟩ and applying X gates.
        // Actually easier: just use from_buffers_copy to create |col⟩.
        // Since the qubit encoding is q0=LSB, the state vector index IS the basis label.
        // So |col⟩ = State with reals[col]=1.0, all others 0.
        // But State::new_zero gives |000...0⟩. To get |col⟩ we need X on bits set in col.
        // Let me use the simpler approach: just set the buffer directly.
        // We can't easily set reals because they're not pub...
        // Actually `reals()` returns &[f64], not &mut [f64].
        // Let me use from_buffers_copy.
        let mut reals = vec![0.0; dim];
        reals[col] = 1.0;
        let imags = vec![0.0; dim];
        let mut state = State::from_buffers_copy(num_qubits, &reals, &imags, false).unwrap();

        // Apply the gate
        apply(&mut state, &[]);

        // Read output: column 'col' of the matrix = state vector after gate applied to |col⟩
        for row in 0..dim {
            mat[row * dim + col] = Complex::new(state.reals()[row], state.imags()[row]);
        }
    }
    mat
}

/// Build matrix for a 1-qubit gate with target=0
fn build_1q_matrix(apply: &mut dyn FnMut(&mut State, usize)) -> Vec<Complex> {
    build_matrix(1, &mut |state, _| apply(state, 0))
}

/// Build matrix for a 2-qubit gate with control=0, target=1 (or a=0, b=1)
fn build_2q_matrix(apply: &mut dyn FnMut(&mut State, usize, usize)) -> Vec<Complex> {
    build_matrix(2, &mut |state, _| apply(state, 0, 1))
}

/// Build matrix for a 3-qubit gate
fn build_3q_matrix(apply: &mut dyn FnMut(&mut State, usize, usize, usize)) -> Vec<Complex> {
    build_matrix(3, &mut |state, _| apply(state, 0, 1, 2))
}

/// Check M† × M ≈ I (unitarity)
fn is_unitary(mat: &[Complex], dim: usize) -> bool {
    for i in 0..dim {
        for j in 0..dim {
            let mut dot = Complex::new(0.0, 0.0);
            for k in 0..dim {
                // M†[i][k] = conj(M[k][i])
                let m_ki = mat[k * dim + i];
                let conj_m_ki = Complex::new(m_ki.re, -m_ki.im);
                let m_kj = mat[k * dim + j];
                dot = dot.add(conj_m_ki.mul(m_kj));
            }
            let expected = if i == j { 1.0 } else { 0.0 };
            if !assert_close(dot.re, expected) || !assert_close(dot.im, 0.0) {
                return false;
            }
        }
    }
    true
}

/// Compare matrix against expected values
fn matches_matrix(mat: &[Complex], expected: &[f64], dim: usize) -> bool {
    for i in 0..dim {
        for j in 0..dim {
            let idx = i * dim + j;
            if !assert_close(mat[idx].re, expected[idx]) || !assert_close(mat[idx].im, 0.0) {
                return false;
            }
        }
    }
    true
}

/// Multiply two dim×dim matrices
fn mat_mul(a: &[Complex], b: &[Complex], dim: usize) -> Vec<Complex> {
    let mut out = vec![Complex::new(0.0, 0.0); dim * dim];
    for i in 0..dim {
        for j in 0..dim {
            let mut sum = Complex::new(0.0, 0.0);
            for k in 0..dim {
                sum = sum.add(a[i * dim + k].mul(b[k * dim + j]));
            }
            out[i * dim + j] = sum;
        }
    }
    out
}

fn mat_is_identity(mat: &[Complex], dim: usize) -> bool {
    for i in 0..dim {
        for j in 0..dim {
            let expected = if i == j { 1.0 } else { 0.0 };
            if !assert_close(mat[i * dim + j].re, expected) || !assert_close(mat[i * dim + j].im, 0.0) {
                return false;
            }
        }
    }
    true
}

// ═══════════════════════════════════════════════════
//  Conventional matrix definitions for verification
// ═══════════════════════════════════════════════════

fn mat_x() -> [f64; 4] { [0.0, 1.0, 1.0, 0.0] }
fn mat_y() -> [f64; 4] { [0.0, 0.0, 0.0, 0.0] } // has imaginary parts
fn mat_z() -> [f64; 4] { [1.0, 0.0, 0.0, -1.0] }
fn mat_h() -> [f64; 4] {
    let s = std::f64::consts::FRAC_1_SQRT_2;
    [s, s, s, -s]
}
fn mat_s() -> [f64; 4] { [1.0, 0.0, 0.0, 0.0] } // has imag parts
fn mat_t() -> [f64; 4] { [1.0, 0.0, 0.0, 0.0] } // has imag parts
fn mat_sd() -> [f64; 4] { [1.0, 0.0, 0.0, 0.0] } // has imag parts
fn mat_td() -> [f64; 4] { [1.0, 0.0, 0.0, 0.0] } // has imag parts

fn main() {
    let mut v = Verifier::new();

    // ═══════════════════════════════════════
    //  1. 1-qubit gate verification
    // ═══════════════════════════════════════

    println!("── 1-qubit gates ──");

    // X gate
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_x(t).unwrap());
        v.check("X is unitary", is_unitary(&mat, 2));
        v.check("X = [[0,1],[1,0]]", matches_matrix(&mat, &mat_x(), 2));
        // X² = I
        let x2 = mat_mul(&mat, &mat, 2);
        v.check("X² = I", mat_is_identity(&x2, 2));
    }

    // Y gate
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_y(t).unwrap());
        v.check("Y is unitary", is_unitary(&mat, 2));
        // Y = [[0,-i],[i,0]]
        let mut ok = true;
        // |0⟩ → i|1⟩: index (row=1, col=0) = 1*2+0 = 2
        ok &= assert_close(mat[2].re, 0.0) && assert_close(mat[2].im, 1.0);
        // |1⟩ → -i|0⟩: index (row=0, col=1) = 0*2+1 = 1
        ok &= assert_close(mat[1].re, 0.0) && assert_close(mat[1].im, -1.0);
        v.check("Y = [[0,-i],[i,0]]", ok);
        // Y² = I
        let y2 = mat_mul(&mat, &mat, 2);
        v.check("Y² = I", mat_is_identity(&y2, 2));
    }

    // Z gate
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_z(t).unwrap());
        v.check("Z is unitary", is_unitary(&mat, 2));
        v.check("Z = [[1,0],[0,-1]]", matches_matrix(&mat, &mat_z(), 2));
        // Z² = I
        let z2 = mat_mul(&mat, &mat, 2);
        v.check("Z² = I", mat_is_identity(&z2, 2));
    }

    // H gate
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_h(t).unwrap());
        v.check("H is unitary", is_unitary(&mat, 2));
        v.check("H = 1/√2 [[1,1],[1,-1]]", matches_matrix(&mat, &mat_h(), 2));
        // H² = I
        let h2 = mat_mul(&mat, &mat, 2);
        v.check("H² = I", mat_is_identity(&h2, 2));
    }

    // S gate (|0⟩→|0⟩, |1⟩→i|1⟩)
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_s(t).unwrap());
        v.check("S is unitary", is_unitary(&mat, 2));
        let mut ok = true;
        ok &= assert_close(mat[0].re, 1.0) && assert_close(mat[0].im, 0.0); // S|0⟩ = |0⟩
        ok &= assert_close(mat[3].re, 0.0) && assert_close(mat[3].im, 1.0); // S|1⟩ = i|1⟩
        v.check("S = diag(1, i)", ok);
        // S² = Z
        let s2 = mat_mul(&mat, &mat, 2);
        v.check("S² = Z", matches_matrix(&s2, &mat_z(), 2));
        // S⁴ = I
        let s4 = mat_mul(&s2, &s2, 2);
        v.check("S⁴ = I", mat_is_identity(&s4, 2));
    }

    // T gate (|0⟩→|0⟩, |1⟩→(1+i)/√2|1⟩)
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_t(t).unwrap());
        v.check("T is unitary", is_unitary(&mat, 2));
        let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
        let mut ok = true;
        ok &= assert_close(mat[0].re, 1.0) && assert_close(mat[0].im, 0.0); // T|0⟩ = |0⟩
        ok &= assert_close(mat[3].re, inv_sqrt2) && assert_close(mat[3].im, inv_sqrt2); // T|1⟩ = (1+i)/√2|1⟩
        v.check("T = diag(1, (1+i)/√2)", ok);
        // T² = S
        let t2 = mat_mul(&mat, &mat, 2);
        let mut s_check = true;
        s_check &= assert_close(t2[3].re, 0.0) && assert_close(t2[3].im, 1.0);
        v.check("T² = S", s_check);
        // T⁸ = I
        let mut t8 = mat.clone();
        for _ in 0..7 { t8 = mat_mul(&t8, &mat, 2); }
        v.check("T⁸ = I", mat_is_identity(&t8, 2));
    }

    // Sd gate (|0⟩→|0⟩, |1⟩→-i|1⟩)
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_sd(t).unwrap());
        v.check("S† is unitary", is_unitary(&mat, 2));
        let mut ok = true;
        ok &= assert_close(mat[0].re, 1.0) && assert_close(mat[0].im, 0.0);
        ok &= assert_close(mat[3].re, 0.0) && assert_close(mat[3].im, -1.0);
        v.check("S† = diag(1, -i)", ok);
        // S × S† = I
        let s_mat = build_1q_matrix(&mut |s, t| s.apply_s(t).unwrap());
        let ssd = mat_mul(&s_mat, &mat, 2);
        v.check("S × S† = I", mat_is_identity(&ssd, 2));
    }

    // Td gate (|0⟩→|0⟩, |1⟩→(1-i)/√2|1⟩)
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_td(t).unwrap());
        v.check("T† is unitary", is_unitary(&mat, 2));
        let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
        let mut ok = true;
        ok &= assert_close(mat[0].re, 1.0) && assert_close(mat[0].im, 0.0);
        ok &= assert_close(mat[3].re, inv_sqrt2) && assert_close(mat[3].im, -inv_sqrt2);
        v.check("T† = diag(1, (1-i)/√2)", ok);
        // T × T† = I
        let t_mat = build_1q_matrix(&mut |s, t| s.apply_t(t).unwrap());
        let ttd = mat_mul(&t_mat, &mat, 2);
        v.check("T × T† = I", mat_is_identity(&ttd, 2));
    }

    // Rx gate
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_rx(t, std::f64::consts::FRAC_PI_2).unwrap());
        v.check("Rx(π/2) is unitary", is_unitary(&mat, 2));
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let mut ok = true;
        ok &= assert_close(mat[0].re, s) && assert_close(mat[0].im, 0.0);   // cos(π/4)
        ok &= assert_close(mat[1].re, 0.0) && assert_close(mat[1].im, -s);  // -i sin(π/4)
        ok &= assert_close(mat[2].re, 0.0) && assert_close(mat[2].im, -s);  // -i sin(π/4)
        ok &= assert_close(mat[3].re, s) && assert_close(mat[3].im, 0.0);   // cos(π/4)
        v.check("Rx(π/2) = [[c,-is],[-is,c]]", ok);
        // Rx(0) = I
        let mat0 = build_1q_matrix(&mut |s, t| s.apply_rx(t, 0.0).unwrap());
        v.check("Rx(0) = I", mat_is_identity(&mat0, 2));
        // Rx(θ1) × Rx(θ2) = Rx(θ1+θ2)
        let mat1 = build_1q_matrix(&mut |s, t| s.apply_rx(t, 0.3).unwrap());
        let mat2 = build_1q_matrix(&mut |s, t| s.apply_rx(t, 0.5).unwrap());
        let mat12 = mat_mul(&mat1, &mat2, 2);
        let mat_sum = build_1q_matrix(&mut |s, t| s.apply_rx(t, 0.8).unwrap());
        let mut add_ok = true;
        for i in 0..4 {
            add_ok &= assert_close(mat12[i].re, mat_sum[i].re) && assert_close(mat12[i].im, mat_sum[i].im);
        }
        v.check("Rx(θ1)Rx(θ2) = Rx(θ1+θ2)", add_ok);
    }

    // Ry gate
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_ry(t, std::f64::consts::FRAC_PI_2).unwrap());
        v.check("Ry(π/2) is unitary", is_unitary(&mat, 2));
        let s = std::f64::consts::FRAC_1_SQRT_2;
        // Ry(θ) = [[cos(θ/2), -sin(θ/2)], [sin(θ/2), cos(θ/2)]]
        // Ry(π/2) = [[s, -s], [s, s]]
        let mut ok = true;
        ok &= assert_close(mat[0].re, s) && assert_close(mat[0].im, 0.0);
        ok &= assert_close(mat[1].re, -s) && assert_close(mat[1].im, 0.0);  // -s
        ok &= assert_close(mat[2].re, s) && assert_close(mat[2].im, 0.0);   // +s
        ok &= assert_close(mat[3].re, s) && assert_close(mat[3].im, 0.0);
        v.check("Ry(π/2) = [[s,-s],[s,s]]", ok);
        // Ry(0) = I
        let mat0 = build_1q_matrix(&mut |s, t| s.apply_ry(t, 0.0).unwrap());
        v.check("Ry(0) = I", mat_is_identity(&mat0, 2));
    }

    // Rz gate
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_rz(t, std::f64::consts::FRAC_PI_2).unwrap());
        v.check("Rz(π/2) is unitary", is_unitary(&mat, 2));
        let mut ok = true;
        // Rz(θ) = diag(e^{-iθ/2}, e^{iθ/2}): for θ=π/2 → diag(e^{-iπ/4}, e^{iπ/4})
        // e^{-iπ/4} = cos(π/4) - i sin(π/4) = 1/√2 - i/√2
        // e^{iπ/4} = cos(π/4) + i sin(π/4) = 1/√2 + i/√2
        let s = std::f64::consts::FRAC_1_SQRT_2;
        ok &= assert_close(mat[0].re, s) && assert_close(mat[0].im, -s);    // e^{-iπ/4}
        ok &= assert_close(mat[3].re, s) && assert_close(mat[3].im, s);     // e^{iπ/4}
        v.check("Rz(π/2) = diag(e^{-iπ/4}, e^{iπ/4})", ok);
        // Rz(0) = I
        let mat0 = build_1q_matrix(&mut |s, t| s.apply_rz(t, 0.0).unwrap());
        v.check("Rz(0) = I", mat_is_identity(&mat0, 2));
        // Rz(π) = -iZ (global phase -i)
        let mat_pi = build_1q_matrix(&mut |s, t| s.apply_rz(t, std::f64::consts::PI).unwrap());
        let mut pi_ok = true;
        pi_ok &= assert_close(mat_pi[0].re, 0.0) && assert_close(mat_pi[0].im, -1.0);   // -i
        pi_ok &= assert_close(mat_pi[3].re, 0.0) && assert_close(mat_pi[3].im, 1.0);    // i
        v.check("Rz(π) = -iZ", pi_ok);
    }

    // ═══════════════════════════════════════
    //  1Q Algebraic relations
    // ═══════════════════════════════════════

    println!("── 1Q algebraic relations ──");

    // HXH = Z
    {
        let h = build_1q_matrix(&mut |s, t| s.apply_h(t).unwrap());
        let x = build_1q_matrix(&mut |s, t| s.apply_x(t).unwrap());
        let hxh = mat_mul(&h, &mat_mul(&x, &h, 2), 2);
        let z = build_1q_matrix(&mut |s, t| s.apply_z(t).unwrap());
        let mut ok = true;
        for i in 0..4 {
            ok &= assert_close(hxh[i].re, z[i].re) && assert_close(hxh[i].im, z[i].im);
        }
        v.check("HXH = Z", ok);
    }

    // HZH = X
    {
        let h = build_1q_matrix(&mut |s, t| s.apply_h(t).unwrap());
        let z = build_1q_matrix(&mut |s, t| s.apply_z(t).unwrap());
        let hzh = mat_mul(&h, &mat_mul(&z, &h, 2), 2);
        let x = build_1q_matrix(&mut |s, t| s.apply_x(t).unwrap());
        let mut ok = true;
        for i in 0..4 {
            ok &= assert_close(hzh[i].re, x[i].re) && assert_close(hzh[i].im, x[i].im);
        }
        v.check("HZH = X", ok);
    }

    // S² = Z
    {
        let s = build_1q_matrix(&mut |s, t| s.apply_s(t).unwrap());
        let s2 = mat_mul(&s, &s, 2);
        let z = build_1q_matrix(&mut |s, t| s.apply_z(t).unwrap());
        let mut ok = true;
        for i in 0..4 {
            ok &= assert_close(s2[i].re, z[i].re) && assert_close(s2[i].im, z[i].im);
        }
        v.check("S² = Z", ok);
    }

    // XYX = -Y
    {
        let x = build_1q_matrix(&mut |s, t| s.apply_x(t).unwrap());
        let y = build_1q_matrix(&mut |s, t| s.apply_y(t).unwrap());
        let xyx = mat_mul(&x, &mat_mul(&y, &x, 2), 2);
        let mut ok = true;
        ok &= assert_close(xyx[0].re, 0.0) && assert_close(xyx[0].im, 0.0);
        ok &= assert_close(xyx[1].re, 0.0) && assert_close(xyx[1].im, 1.0);  // should be +i for -(-i)=i
        ok &= assert_close(xyx[2].re, 0.0) && assert_close(xyx[2].im, -1.0);
        ok &= assert_close(xyx[3].re, 0.0) && assert_close(xyx[3].im, 0.0);
        v.check("XYX = -Y", ok);
    }

    // ═══════════════════════════════════════
    //  2-qubit gate verification
    // ═══════════════════════════════════════

    println!("── 2-qubit gates ──");

    // CX (CNOT) — q0(LSB)=control, q1=target
    {
        let mat = build_2q_matrix(&mut |s, c, t| s.apply_cx(c, t).unwrap());
        v.check("CX is unitary", is_unitary(&mat, 4));
        // Encoding: index = q1*2 + q0 (q0=LSB)
        // |00⟩=0, |01⟩=1, |10⟩=2, |11⟩=3
        // CX(0,1): flip q1 when q0=1
        // |00⟩→|00⟩: col0→row0, |01⟩→|11⟩: col1→row3
        // |10⟩→|10⟩: col2→row2, |11⟩→|01⟩: col3→row1
        let mut ok = true;
        ok &= assert_close(mat[0].re, 1.0) && assert_close(mat[0].im, 0.0);   // |00⟩→|00⟩
        ok &= assert_close(mat[13].re, 1.0) && assert_close(mat[13].im, 0.0); // |01⟩→|11⟩ (row3,col1)
        ok &= assert_close(mat[10].re, 1.0) && assert_close(mat[10].im, 0.0); // |10⟩→|10⟩ (row2,col2)
        ok &= assert_close(mat[7].re, 1.0) && assert_close(mat[7].im, 0.0);   // |11⟩→|01⟩ (row1,col3)
        // CX² = I
        let cx2 = mat_mul(&mat, &mat, 4);
        v.check("CX² = I", mat_is_identity(&cx2, 4));
    }

    // CY
    {
        let mat = build_2q_matrix(&mut |s, c, t| s.apply_cy(c, t).unwrap());
        v.check("CY is unitary", is_unitary(&mat, 4));
        // CY(0,1): when q0=1, apply Y to q1
        // |01⟩→q1→Y|0⟩=i|1⟩ → |11⟩: mat[13].im=1
        // |11⟩→q1→Y|1⟩=-i|0⟩ → |01⟩: mat[7].im=-1
        let mut ok = true;
        ok &= assert_close(mat[0].re, 1.0) && assert_close(mat[0].im, 0.0);   // |00⟩→|00⟩
        ok &= assert_close(mat[13].re, 0.0) && assert_close(mat[13].im, 1.0); // |01⟩→|11⟩ (Y|0⟩=i|1⟩)
        ok &= assert_close(mat[10].re, 1.0) && assert_close(mat[10].im, 0.0); // |10⟩→|10⟩
        ok &= assert_close(mat[7].re, 0.0) && assert_close(mat[7].im, -1.0);  // |11⟩→|01⟩ (Y|1⟩=-i|0⟩)
        // CY² = I
        let cy2 = mat_mul(&mat, &mat, 4);
        v.check("CY² = I", mat_is_identity(&cy2, 4));
    }

    // CZ
    {
        let mat = build_2q_matrix(&mut |s, c, t| s.apply_cz(c, t).unwrap());
        v.check("CZ is unitary", is_unitary(&mat, 4));
        // CZ = diag(1, 1, 1, -1)
        let mut ok = true;
        ok &= assert_close(mat[0].re, 1.0) && assert_close(mat[0].im, 0.0);
        ok &= assert_close(mat[5].re, 1.0) && assert_close(mat[5].im, 0.0);
        ok &= assert_close(mat[10].re, 1.0) && assert_close(mat[10].im, 0.0);
        ok &= assert_close(mat[15].re, -1.0) && assert_close(mat[15].im, 0.0);
        v.check("CZ = diag(1,1,1,-1)", ok);
        // CZ² = I
        let cz2 = mat_mul(&mat, &mat, 4);
        v.check("CZ² = I", mat_is_identity(&cz2, 4));
    }

    // SWAP
    {
        let mat = build_2q_matrix(&mut |s, a, b| s.apply_swap(a, b).unwrap());
        v.check("SWAP is unitary", is_unitary(&mat, 4));
        // SWAP = [[1,0,0,0],[0,0,1,0],[0,1,0,0],[0,0,0,1]]
        let mut ok = true;
        ok &= assert_close(mat[0].re, 1.0) && assert_close(mat[0].im, 0.0);   // |00⟩→|00⟩
        ok &= assert_close(mat[4].re, 0.0) && assert_close(mat[4].im, 0.0);   // |01⟩→|10⟩
        ok &= assert_close(mat[5].re, 0.0) && assert_close(mat[5].im, 0.0);
        ok &= assert_close(mat[6].re, 1.0) && assert_close(mat[6].im, 0.0);   // |01⟩→|10⟩ (row2)
        ok &= assert_close(mat[9].re, 1.0) && assert_close(mat[9].im, 0.0);   // |10⟩→|01⟩ (row1)
        ok &= assert_close(mat[15].re, 1.0) && assert_close(mat[15].im, 0.0); // |11⟩→|11⟩
        v.check("SWAP = [[1,0,0,0],[0,0,1,0],[0,1,0,0],[0,0,0,1]]", ok);
        // SWAP² = I
        let sw2 = mat_mul(&mat, &mat, 4);
        v.check("SWAP² = I", mat_is_identity(&sw2, 4));
    }

    // ═══════════════════════════════════════
    //  2Q Algebraic relations
    // ═══════════════════════════════════════

    println!("── 2Q algebraic relations ──");

    // Swap test: H⊗H applied twice = I (each H is self-inverse, so H⊗H is too)
    {
        let h = build_1q_matrix(&mut |s, t| s.apply_h(t).unwrap());
        let mut hh = vec![Complex::new(0.0, 0.0); 16];
        for i in 0..2 {
            for j in 0..2 {
                for k in 0..2 {
                    for l in 0..2 {
                        hh[(i*2 + k) * 4 + (j*2 + l)] = h[i*2 + j].mul(h[k*2 + l]);
                    }
                }
            }
        }
        let hh2 = mat_mul(&hh, &hh, 4);
        v.check("(H⊗H)² = I₄", mat_is_identity(&hh2, 4));
    }

    // ═══════════════════════════════════════
    //  3-qubit gate verification
    // ═══════════════════════════════════════

    println!("── 3-qubit gates ──");

    // CCX (Toffoli)
    {
        let mat = build_3q_matrix(&mut |s, a, b, t| s.apply_ccx(a, b, t).unwrap());
        v.check("CCX is unitary", is_unitary(&mat, 8));
        // CCX(0,1,2): flip q2 when q0=1 AND q1=1
        // Encoding: index = q2*4 + q1*2 + q0*1 (q0=LSB)
        // |011⟩=3, |111⟩=7
        // Only |011⟩↔|111⟩
        let mut ok = true;
        // |011⟩ (col3) → |111⟩ (row7): mat[7*8+3]=mat[59]=1
        ok &= assert_close(mat[59].re, 1.0) && assert_close(mat[59].im, 0.0);
        // |111⟩ (col7) → |011⟩ (row3): mat[3*8+7]=mat[31]=1
        ok &= assert_close(mat[31].re, 1.0) && assert_close(mat[31].im, 0.0);
        // All other basis states unchanged
        for i in 0..8 {
            if i == 3 || i == 7 { continue; }
            ok &= assert_close(mat[i*8 + i].re, 1.0) && assert_close(mat[i*8 + i].im, 0.0);
        }
        v.check("CCX: |011⟩↔|111⟩, rest I", ok);
        // CCX² = I
        let ccx2 = mat_mul(&mat, &mat, 8);
        v.check("CCX² = I", mat_is_identity(&ccx2, 8));
    }

    // CSWAP (Fredkin)
    {
        let mat = build_3q_matrix(&mut |s, ctrl, a, b| s.apply_cswap(ctrl, a, b).unwrap());
        v.check("CSWAP is unitary", is_unitary(&mat, 8));
        // CSWAP(0,1,2): when q0=1, swap q1 and q2
        // Encoding: index = q2*4 + q1*2 + q0*1 (q0=LSB)
        // |101⟩=5 (q0=1,q1=0,q2=1) ↔ |011⟩=3 (q0=1,q1=1,q2=0)
        let mut ok = true;
        // |101⟩ (col5) → |011⟩ (row3): mat[3*8+5]=mat[29]=1
        ok &= assert_close(mat[29].re, 1.0) && assert_close(mat[29].im, 0.0);
        // |011⟩ (col3) → |101⟩ (row5): mat[5*8+3]=mat[43]=1
        ok &= assert_close(mat[43].re, 1.0) && assert_close(mat[43].im, 0.0);
        // All others unchanged
        for i in 0..8 {
            if i == 3 || i == 5 { continue; }
            ok &= assert_close(mat[i*8 + i].re, 1.0) && assert_close(mat[i*8 + i].im, 0.0);
        }
        v.check("CSWAP: |011⟩↔|101⟩, rest I", ok);
        // CSWAP² = I
        let csw2 = mat_mul(&mat, &mat, 8);
        v.check("CSWAP² = I", mat_is_identity(&csw2, 8));
    }

    // ═══════════════════════════════════════
    //  New gates: SX, SY, Identity, CH, CCZ
    // ═══════════════════════════════════════

    println!("── New gates: SX, SY, I, CH, CCZ ──");

    // SX (√X) — matrix [[0.5+0.5i, 0.5-0.5i], [0.5-0.5i, 0.5+0.5i]]
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_sx(t).unwrap());
        v.check("SX is unitary", is_unitary(&mat, 2));
        let mut ok = true;
        ok &= assert_close(mat[0].re, 0.5) && assert_close(mat[0].im, 0.5);
        ok &= assert_close(mat[1].re, 0.5) && assert_close(mat[1].im, -0.5);
        ok &= assert_close(mat[2].re, 0.5) && assert_close(mat[2].im, -0.5);
        ok &= assert_close(mat[3].re, 0.5) && assert_close(mat[3].im, 0.5);
        v.check("SX = 0.5*[[1+i,1-i],[1-i,1+i]]", ok);
        // SX² = X
        let sx2 = mat_mul(&mat, &mat, 2);
        let x_mat = build_1q_matrix(&mut |s, t| s.apply_x(t).unwrap());
        let mut ok2 = true;
        for i in 0..4 {
            ok2 &= assert_close(sx2[i].re, x_mat[i].re) && assert_close(sx2[i].im, x_mat[i].im);
        }
        v.check("SX² = X", ok2);
        // SX⁴ = I
        let sx4 = mat_mul(&sx2, &sx2, 2);
        v.check("SX⁴ = I", mat_is_identity(&sx4, 2));
    }

    // SY (√Y = Ry(π/2)) — matrix [[1/√2, -1/√2], [1/√2, 1/√2]] (all real)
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

    // I (Identity) — matrix [[1,0],[0,1]]
    {
        let mat = build_1q_matrix(&mut |s, t| s.apply_i(t).unwrap());
        v.check("I is unitary", is_unitary(&mat, 2));
        v.check("I = [[1,0],[0,1]]", mat_is_identity(&mat, 2));
    }

    // CH (Controlled-H) — 2-qubit, control=0(LSB), target=1
    {
        let mat = build_2q_matrix(&mut |s, c, t| s.apply_ch(c, t).unwrap());
        v.check("CH is unitary", is_unitary(&mat, 4));
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let mut ok = true;
        // |00⟩ (ctrl=0) → |00⟩
        ok &= assert_close(mat[0].re, 1.0) && assert_close(mat[0].im, 0.0);
        // |01⟩ (ctrl=1) → H|0⟩ on q1 = (|01⟩+|11⟩)/√2
        ok &= assert_close(mat[5].re, s) && assert_close(mat[5].im, 0.0);   // row1,col1
        ok &= assert_close(mat[13].re, s) && assert_close(mat[13].im, 0.0); // row3,col1
        // |10⟩ (ctrl=0) → |10⟩
        ok &= assert_close(mat[10].re, 1.0) && assert_close(mat[10].im, 0.0);
        // |11⟩ (ctrl=1) → H|1⟩ on q1 = (|01⟩-|11⟩)/√2
        ok &= assert_close(mat[7].re, s) && assert_close(mat[7].im, 0.0);   // row1,col3
        ok &= assert_close(mat[15].re, -s) && assert_close(mat[15].im, 0.0);// row3,col3
        v.check("CH(0,1) matrix verified", ok);
        // CH² = I (since H² = I)
        let ch2 = mat_mul(&mat, &mat, 4);
        v.check("CH² = I", mat_is_identity(&ch2, 4));
    }

    // CCZ (Controlled-Controlled-Z) — 3-qubit, controls=0,1 target=2
    {
        let mat = build_3q_matrix(&mut |s, a, b, t| s.apply_ccz(a, b, t).unwrap());
        v.check("CCZ is unitary", is_unitary(&mat, 8));
        // Diagonal: +1 everywhere except |111⟩ (index 7) → -1
        let mut ok = true;
        for i in 0..8 {
            let expected = if i == 7 { -1.0 } else { 1.0 };
            ok &= assert_close(mat[i * 8 + i].re, expected) && assert_close(mat[i * 8 + i].im, 0.0);
        }
        v.check("CCZ = diag(1,1,1,1,1,1,1,-1)", ok);
        // CCZ² = I (since Z² = I)
        let ccz2 = mat_mul(&mat, &mat, 8);
        v.check("CCZ² = I", mat_is_identity(&ccz2, 8));
    }

    // ═══════════════════════════════════════
    //  Matrix1 / Matrix2 verification
    // ═══════════════════════════════════════

    println!("── Matrix1 / Matrix2 ──");

    // Matrix1 with H matrix equals H gate
    {
        let h_mat = [
            Complex::new(std::f64::consts::FRAC_1_SQRT_2, 0.0),
            Complex::new(std::f64::consts::FRAC_1_SQRT_2, 0.0),
            Complex::new(std::f64::consts::FRAC_1_SQRT_2, 0.0),
            Complex::new(-std::f64::consts::FRAC_1_SQRT_2, 0.0),
        ];
        let mut state1 = State::new_zero(1).unwrap();
        state1.apply_matrix1(0, &h_mat).unwrap();
        let mut state2 = State::new_zero(1).unwrap();
        state2.apply_h(0).unwrap();
        let mut ok = true;
        for i in 0..2 {
            ok &= assert_close(state1.reals()[i], state2.reals()[i]);
            ok &= assert_close(state1.imags()[i], state2.imags()[i]);
        }
        v.check("Matrix1(H) = apply_h", ok);
    }

    // Matrix2 with CX matrix equals CX gate
    {
        let cx_mat = [
            Complex::new(1.0, 0.0), Complex::new(0.0, 0.0), Complex::new(0.0, 0.0), Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0), Complex::new(0.0, 0.0), Complex::new(0.0, 0.0), Complex::new(1.0, 0.0),
            Complex::new(0.0, 0.0), Complex::new(0.0, 0.0), Complex::new(1.0, 0.0), Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0), Complex::new(1.0, 0.0), Complex::new(0.0, 0.0), Complex::new(0.0, 0.0),
        ];
        let mut state1 = State::new_zero(2).unwrap();
        state1.apply_x(0).unwrap();
        state1.apply_matrix2(0, 1, &cx_mat).unwrap();
        let mut state2 = State::new_zero(2).unwrap();
        state2.apply_x(0).unwrap();
        state2.apply_cx(0, 1).unwrap();
        let mut ok = true;
        for i in 0..4 {
            ok &= assert_close(state1.reals()[i], state2.reals()[i]);
            ok &= assert_close(state1.imags()[i], state2.imags()[i]);
        }
        v.check("Matrix2(CX) = apply_cx", ok);
    }

    // ═══════════════════════════════════════
    //  Final report
    // ═══════════════════════════════════════

    v.report();

    if v.failed > 0 {
        std::process::exit(1);
    }
}
