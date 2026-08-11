//! Ground-truth oracle tests: verify the simulator against textbook
//! answers that are independent of this implementation. Catches systematic
//! errors (bit order, phase conventions, control/target orientation) that
//! self-referential tests (compiled == uncompiled) cannot.

use qsim_core::{Complex, Gate, State};

const SQRT1_2: f64 = std::f64::consts::FRAC_1_SQRT_2;
const EPS: f64 = 1e-12;

fn amps(s: &State) -> Vec<Complex> {
    let (mut re, mut im) = (vec![0.0; s.len()], vec![0.0; s.len()]);
    s.copy_state_into(&mut re, &mut im);
    re.iter()
        .zip(&im)
        .map(|(r, i)| Complex::new(*r, *i))
        .collect()
}

fn assert_close(a: f64, b: f64, what: &str, idx: usize) {
    assert!(
        (a - b).abs() < EPS,
        "{what}: amplitude[{idx}] = {a} but textbook says {b}"
    );
}

/// Bell state: H(0), CX(0,1) -> (|00> + |11>)/sqrt2.
#[test]
fn bell_state_matches_textbook() {
    let mut s = State::new_zero(2).unwrap();
    s.apply_h(0).unwrap();
    s.apply_cx(0, 1).unwrap();
    let a = amps(&s);
    assert_close(a[0].re, SQRT1_2, "bell", 0);
    assert_close(a[0].im, 0.0, "bell", 0);
    assert_close(a[3].re, SQRT1_2, "bell", 3);
    assert_close(a[3].im, 0.0, "bell", 3);
    assert_close(a[1].re, 0.0, "bell", 1);
    assert_close(a[2].re, 0.0, "bell", 2);
}

/// GHZ: H(0), CX(0,1), CX(1,2) -> (|000> + |111>)/sqrt2.
/// Index 7 = |111> only if q0 is the LSB.
#[test]
fn ghz_three_qubit_matches_textbook() {
    let mut s = State::new_zero(3).unwrap();
    s.apply_h(0).unwrap();
    s.apply_cx(0, 1).unwrap();
    s.apply_cx(1, 2).unwrap();
    let a = amps(&s);
    assert_close(a[0].re, SQRT1_2, "ghz", 0);
    assert_close(a[7].re, SQRT1_2, "ghz", 7);
    for (i, c) in a.iter().enumerate() {
        if i != 0 && i != 7 {
            assert_close(c.re, 0.0, "ghz", i);
            assert_close(c.im, 0.0, "ghz", i);
        }
    }
}

/// Phase kickback: |1> control, |- > target: CX flips the target's phase.
/// X(0), H(0), X(1) -> |1>_1 (|0>-|1>)_0 / sqrt2; CX(1,0) -> negative.
#[test]
fn phase_kickback_sign_is_negative() {
    let mut s = State::new_zero(2).unwrap();
    s.apply_x(0).unwrap();
    s.apply_h(0).unwrap();
    s.apply_x(1).unwrap();
    let a = amps(&s);
    assert_close(a[2].re, SQRT1_2, "pre", 2); // |q1=1, q0=0>
    assert_close(a[3].re, -SQRT1_2, "pre", 3);
    s.apply_cx(1, 0).unwrap();
    let a = amps(&s);
    assert_close(a[2].re, -SQRT1_2, "post", 2);
    assert_close(a[3].re, SQRT1_2, "post", 3);
}

/// Rz convention (Nielsen & Chuang): Rz(theta) = diag(e^{-i*theta/2},
/// e^{+i*theta/2}). Rz(pi/2)|0> = e^{-i*pi/4}|0>, Rz(pi/2)|1> = e^{+i*pi/4}|1>.
#[test]
fn rz_phase_convention_matches_nielsen_chuang() {
    let mut s = State::new_zero(1).unwrap();
    s.apply_rz(0, std::f64::consts::FRAC_PI_2).unwrap();
    let a = amps(&s);
    assert_close(a[0].re, SQRT1_2, "rz|0>", 0);
    assert_close(a[0].im, -SQRT1_2, "rz|0>", 0);
    let mut s = State::new_zero(1).unwrap();
    s.apply_x(0).unwrap();
    s.apply_rz(0, std::f64::consts::FRAC_PI_2).unwrap();
    let a = amps(&s);
    assert_close(a[1].re, SQRT1_2, "rz|1>", 1);
    assert_close(a[1].im, SQRT1_2, "rz|1>", 1);
}

/// Ry(pi)|0> = |1> (flip), Ry(pi/2)|0> = (|0>+|1>)/sqrt2 (positive signs).
#[test]
fn ry_rotation_signs_match_standard() {
    let mut s = State::new_zero(1).unwrap();
    s.apply_ry(0, std::f64::consts::PI).unwrap();
    let a = amps(&s);
    assert_close(a[1].re, 1.0, "ry(pi)", 1);
    assert_close(a[0].re, 0.0, "ry(pi)", 0);
    let mut s = State::new_zero(1).unwrap();
    s.apply_ry(0, std::f64::consts::FRAC_PI_2).unwrap();
    let a = amps(&s);
    assert_close(a[0].re, SQRT1_2, "ry(pi/2)", 0);
    assert_close(a[1].re, SQRT1_2, "ry(pi/2)", 1);
}

/// CZ convention: -1 on |11>.
#[test]
fn cz_phase_on_11_is_negative() {
    let mut s = State::new_zero(2).unwrap();
    s.apply_x(0).unwrap();
    s.apply_x(1).unwrap();
    s.apply_cz(0, 1).unwrap();
    let a = amps(&s);
    assert_close(a[3].re, -1.0, "cz", 3);
}

/// Toffoli: X(0), X(1), CCX(0,1,2) -> |111> (index 7, q0 LSB).
#[test]
fn toffoli_flips_target_only_on_11() {
    let mut s = State::new_zero(3).unwrap();
    s.apply_x(0).unwrap();
    s.apply_x(1).unwrap();
    s.apply_ccx(0, 1, 2).unwrap();
    let a = amps(&s);
    assert_close(a[7].re, 1.0, "toffoli", 7);
    assert_close(a[3].re, 0.0, "toffoli", 3);
}

/// CSWAP: |1> control swaps the other two: |101> -> |1 1 0> (idx 5 -> 3;
/// q0 stays the control).
#[test]
fn cswap_swaps_under_control() {
    let mut s = State::new_zero(3).unwrap();
    s.apply_x(0).unwrap();
    s.apply_x(2).unwrap();
    let a = amps(&s);
    assert_close(a[5].re, 1.0, "cswap in", 5);
    s.apply_cswap(0, 1, 2).unwrap();
    let a = amps(&s);
    assert_close(a[3].re, 1.0, "cswap out", 3);
    assert_close(a[5].re, 0.0, "cswap out", 5);
}

/// Bernstein-Vazirani with secret s = 101 (q0=1, q1=0, q2=1): the
/// x-register must end in |101> deterministically.
#[test]
fn bernstein_vazirani_recovers_secret() {
    let mut s = State::new_zero(4).unwrap();
    // x-register |000>, ancilla |-> = X(3) H(3)
    for q in 0..3 {
        s.apply_h(q).unwrap();
    }
    s.apply_x(3).unwrap();
    s.apply_h(3).unwrap();
    // oracle for s = 101: CX(i, 3) for each set bit i
    s.apply_cx(0, 3).unwrap();
    s.apply_cx(2, 3).unwrap();
    for q in 0..3 {
        s.apply_h(q).unwrap();
    }
    let a = amps(&s);
    // P(x-register = 101) = |a[5]|^2 + |a[13]|^2 = 1
    let p = a[5].re * a[5].re + a[5].im * a[5].im + a[13].re * a[13].re + a[13].im * a[13].im;
    assert!((p - 1.0).abs() < EPS, "BV: P(101) = {p}, want 1");
}

/// Grover on 2 qubits, one marked element (|11>): one iteration is exact.
/// Oracle CZ(0,1); diffusion H H X X CZ X X H H.
#[test]
fn grover_two_qubit_finds_marked_element_exactly() {
    let mut s = State::new_zero(2).unwrap();
    s.apply_h(0).unwrap();
    s.apply_h(1).unwrap();
    s.apply_cz(0, 1).unwrap(); // mark |11>
    s.apply_h(0).unwrap();
    s.apply_h(1).unwrap();
    s.apply_x(0).unwrap();
    s.apply_x(1).unwrap();
    s.apply_cz(0, 1).unwrap();
    s.apply_x(0).unwrap();
    s.apply_x(1).unwrap();
    s.apply_h(0).unwrap();
    s.apply_h(1).unwrap();
    let a = amps(&s);
    // X X CZ X X realizes the NEGATIVE diffusion (2|00><00| - I with a
    // global -1), so the textbook result carries a -1 global phase.
    assert_close(a[3].re, -1.0, "grover", 3);
    for i in 0..3 {
        assert_close(a[i].re, 0.0, "grover", i);
        assert_close(a[i].im, 0.0, "grover", i);
    }
}

/// QFT on 2 qubits, input |1> (q0 = 1): standard circuit
/// H(1); CU1(pi/2, c=1, t=0); H(0) gives the bit-reversed QFT:
/// (|00> - |01> + i|10> - i|11>)/2.
#[test]
fn qft_two_qubit_matches_textbook() {
    let mut s = State::new_zero(2).unwrap();
    s.apply_x(0).unwrap();
    let cphase = Gate::Matrix2 {
        q0: 1,
        q1: 0,
        matrix: [
            Complex::new(1.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(1.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(1.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 1.0),
        ],
    };
    s.apply_h(1).unwrap();
    s.apply_gate(&cphase).unwrap();
    s.apply_h(0).unwrap();
    let a = amps(&s);
    assert_close(a[0].re, 0.5, "qft", 0);
    assert_close(a[0].im, 0.0, "qft", 0);
    assert_close(a[1].re, -0.5, "qft", 1);
    assert_close(a[1].im, 0.0, "qft", 1);
    assert_close(a[2].re, 0.0, "qft", 2);
    assert_close(a[2].im, 0.5, "qft", 2);
    assert_close(a[3].re, 0.0, "qft", 3);
    assert_close(a[3].im, -0.5, "qft", 3);
}

/// Teleportation: q2 = |1>, Bell pair on (q0, q1). Alice: CX(2,0), H(2).
/// Collapse q2 then q0 (u=0 -> first outcome), apply classical corrections
/// on q1, and the qubit must be exactly |1>.
#[test]
fn teleportation_recovers_qubit_after_corrections() {
    let mut s = State::new_zero(3).unwrap();
    s.apply_x(2).unwrap(); // |psi> = |1> on q2
    s.apply_h(0).unwrap();
    s.apply_cx(0, 1).unwrap(); // Bell pair q0,q1
    s.apply_cx(2, 0).unwrap(); // Alice: entangle her qubit with her half
    s.apply_h(2).unwrap();
    // Alice measures q2, q0 (u=0 -> first nonzero outcome in each)
    let m2 = s.collapse_qubit(2, 0.0).unwrap().outcome;
    let m0 = s.collapse_qubit(0, 0.0).unwrap().outcome;
    // Bob's corrections: Z^{m0} X^{m2} on q1
    if m0 == 1 {
        s.apply_z(1).unwrap();
    }
    if m2 == 1 {
        s.apply_x(1).unwrap();
    }
    let a = amps(&s);
    // q1 must be exactly |1>: all mass on indices with bit 1 set
    let (mut p0, mut p1) = (0.0, 0.0);
    for (i, c) in a.iter().enumerate() {
        let p = c.re * c.re + c.im * c.im;
        if (i >> 1) & 1 == 1 {
            p1 += p;
        } else {
            p0 += p;
        }
    }
    assert!((p1 - 1.0).abs() < EPS, "teleport: P(q1=1) = {p1}, want 1");
    assert!(p0 < EPS, "teleport: P(q1=0) = {p0}, want 0");
}

/// Regression: parallel path passed block-local offsets to the control
/// check, so CX/CY with control > target silently became identity.
#[test]
fn cx_control_above_target_acts() {
    let mut s = State::new_zero(4).unwrap();
    s.apply_x(3).unwrap(); // control qubit |1>
    s.apply_cx(3, 1).unwrap(); // control=3 > target=1, non-adjacent
    let a = amps(&s);
    // |q3=1,q1=0> -> |q3=1,q1=1> = index 0b1010 = 10
    assert_close(a[10].re, 1.0, "cx(3,1)", 10);
    assert_close(a[8].re, 0.0, "cx(3,1)", 8);
}

#[test]
fn cy_control_above_target_acts() {
    let mut s = State::new_zero(4).unwrap();
    s.apply_x(3).unwrap();
    s.apply_cy(3, 1).unwrap(); // Y on target when control=1
    let a = amps(&s);
    // Y|0⟩ = +i|1⟩: index 10 with phase i
    assert_close(a[10].re, 0.0, "cy(3,1)", 10);
    assert_close(a[10].im, 1.0, "cy(3,1)", 10);
}

#[test]
fn y_gate_phase_matches_standard() {
    // Y|0⟩ = +i|1⟩, Y|1⟩ = −i|0⟩ — the |0⟩→|1⟩ branch phase is invisible
    // to probability tests; lock it down here.
    let mut s = State::new_zero(1).unwrap();
    s.apply_y(0).unwrap();
    let a = amps(&s);
    assert_close(a[1].re, 0.0, "y|0>", 1);
    assert_close(a[1].im, 1.0, "y|0>", 1);
    let mut s = State::new_zero(1).unwrap();
    s.apply_x(0).unwrap();
    s.apply_y(0).unwrap();
    let a = amps(&s);
    assert_close(a[0].re, 0.0, "y|1>", 0);
    assert_close(a[0].im, -1.0, "y|1>", 0);
}
