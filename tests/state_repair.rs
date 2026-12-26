//! Regression tests for review items 04, 06, 07, 11, and 12a.
//!
//! The three independent reproductions from qsim_review.rs for these items
//! are kept with their original assertions, followed by edge-case coverage.

use qsim_core::{
    CliffordGate, CliffordSimulator, Complex, Gate, QscError, State, estimate_memory_usage,
};

fn probabilities_of(state: &State) -> Vec<f64> {
    let mut out = vec![0.0; state.len()];
    state.probabilities_into(&mut out).unwrap();
    out
}

fn amplitudes_of(state: &State) -> Vec<(f64, f64)> {
    state
        .reals()
        .iter()
        .zip(state.imags())
        .map(|(re, im)| (*re, *im))
        .collect()
}

fn assert_same_bits(actual: &[f64], expected: &[f64]) {
    let actual_bits: Vec<u64> = actual.iter().map(|v| v.to_bits()).collect();
    let expected_bits: Vec<u64> = expected.iter().map(|v| v.to_bits()).collect();
    assert_eq!(actual_bits, expected_bits);
}

// ── 04: measurement branch selection ────────────────────────────────────────

#[test]
fn deterministic_measurement_preserves_norm_at_zero() {
    let mut state = State::new_zero(2).unwrap();
    state.apply_x(0).unwrap();
    state.apply_ry(1, 0.3).unwrap();
    let result = state.collapse_qubit(0, 0.0).unwrap();
    let mut probabilities = [0.0; 4];
    state.probabilities_into(&mut probabilities).unwrap();
    assert_eq!(
        result.outcome, 1,
        "{result:?}, post-measurement {probabilities:?}"
    );
    assert!((result.probability - 1.0).abs() < 1e-12, "{result:?}");
    assert!((probabilities.iter().sum::<f64>() - 1.0).abs() < 1e-12);
    assert!(probabilities[0].abs() < 1e-12, "{probabilities:?}");
    assert!(probabilities[2].abs() < 1e-12, "{probabilities:?}");
    assert!((probabilities[1] - 0.15f64.cos().powi(2)).abs() < 1e-12);
    assert!((probabilities[3] - 0.15f64.sin().powi(2)).abs() < 1e-12);
}

#[test]
fn collapse_covers_both_branches_and_u_endpoints() {
    // Equal superposition: u=0 and just below 1 must still select live branches.
    let endpoints = [
        (0.0, 0u8),
        (0.499_999_999_999_999_94, 0),
        (0.5, 1),
        (1.0 - f64::EPSILON, 1),
    ];
    for (u, expected) in endpoints {
        let mut state = State::new_zero(1).unwrap();
        state.apply_h(0).unwrap();
        let result = state.collapse_qubit(0, u).unwrap();
        assert_eq!(result.outcome, expected, "u={u}");
        assert!((result.probability - 0.5).abs() < 1e-12, "u={u}");
        let probabilities = probabilities_of(&state);
        assert!((probabilities.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        assert!((probabilities[expected as usize] - 1.0).abs() < 1e-12);
        assert!(probabilities[1 - expected as usize].abs() < 1e-12);
    }

    // Deterministic |0> and |1> branches at both endpoints of u.
    for (u, expected) in [(0.0, 0u8), (1.0 - f64::EPSILON, 0)] {
        let mut state = State::new_zero(1).unwrap();
        let result = state.collapse_qubit(0, u).unwrap();
        assert_eq!(result.outcome, expected, "|0>, u={u}");
        assert!((result.probability - 1.0).abs() < 1e-12);
        assert_eq!(state.reals(), &[1.0, 0.0]);
    }
    for (u, expected) in [(0.0, 1u8), (1.0 - f64::EPSILON, 1)] {
        let mut state = State::new_zero(1).unwrap();
        state.apply_x(0).unwrap();
        let result = state.collapse_qubit(0, u).unwrap();
        assert_eq!(result.outcome, expected, "|1>, u={u}");
        assert!((result.probability - 1.0).abs() < 1e-12);
        assert_eq!(state.reals(), &[0.0, 1.0]);
    }
}

#[test]
fn collapse_normalizes_by_selected_mass_for_unnormalized_input() {
    // Total mass is 3^2 + 4^2 = 25; the reported probability is normalized
    // and the post-measurement branch has unit norm.
    let mut state = State::from_buffers_copy(1, &[3.0, 0.0], &[0.0, 4.0], false).unwrap();
    let result = state.collapse_qubit(0, 0.2).unwrap();
    assert_eq!(result.outcome, 0);
    assert!((result.probability - 9.0 / 25.0).abs() < 1e-12);
    assert!((state.reals()[0] - 1.0).abs() < 1e-12);
    assert!(state.imags()[0].abs() < 1e-12);
    assert!(state.reals()[1].abs() < 1e-12);
    assert!(state.imags()[1].abs() < 1e-12);

    let mut state = State::from_buffers_copy(1, &[3.0, 0.0], &[0.0, 4.0], false).unwrap();
    let result = state.collapse_qubit(0, 0.4).unwrap();
    assert_eq!(result.outcome, 1);
    assert!((result.probability - 16.0 / 25.0).abs() < 1e-12);
    assert!(state.reals()[0].abs() < 1e-12);
    assert!(state.imags()[0].abs() < 1e-12);
    assert!(state.reals()[1].abs() < 1e-12);
    assert!((state.imags()[1] - 1.0).abs() < 1e-12);
}

#[test]
fn repeated_measurement_is_deterministic() {
    let mut state = State::new_zero(2).unwrap();
    state.apply_h(0).unwrap();
    let first = state.collapse_qubit(0, 0.9).unwrap();
    assert_eq!(first.outcome, 1);
    assert!((first.probability - 0.5).abs() < 1e-12);
    let after_first = amplitudes_of(&state);
    for u in [0.0, 0.25, 0.75, 1.0 - f64::EPSILON] {
        let again = state.collapse_qubit(0, u).unwrap();
        assert_eq!(again.outcome, 1, "u={u}");
        assert!((again.probability - 1.0).abs() < 1e-12, "u={u}");
        assert_eq!(amplitudes_of(&state), after_first);
    }

    // Measuring the partner of an entangled pair is also deterministic.
    let mut bell = State::new_zero(2).unwrap();
    bell.apply_h(0).unwrap();
    bell.apply_cx(0, 1).unwrap();
    assert_eq!(bell.collapse_qubit(0, 0.7).unwrap().outcome, 1);
    let partner = bell.collapse_qubit(1, 0.0).unwrap();
    assert_eq!(partner.outcome, 1);
    assert!((partner.probability - 1.0).abs() < 1e-12);
    let probabilities = probabilities_of(&bell);
    assert!((probabilities[3] - 1.0).abs() < 1e-12, "{probabilities:?}");
}

#[test]
fn collapse_rejects_invalid_totals_without_touching_state() {
    let cases: Vec<(usize, Vec<f64>, Vec<f64>)> = vec![
        (1, vec![0.0, 0.0], vec![0.0, 0.0]),
        (1, vec![f64::NAN, 0.0], vec![0.0, 0.0]),
        (1, vec![0.0, 0.0], vec![f64::NAN, 0.0]),
        (1, vec![0.0, f64::INFINITY], vec![0.0, 0.0]),
        // Finite amplitudes whose squared masses overflow to infinity.
        (2, vec![f64::MAX, 0.0, 0.0, 0.0], vec![0.0; 4]),
    ];
    for (num_qubits, reals, imags) in cases {
        let mut state = State::from_buffers_copy(num_qubits, &reals, &imags, false).unwrap();
        let before_reals = state.reals().to_vec();
        let before_imags = state.imags().to_vec();
        let err = state.collapse_qubit(0, 0.0).unwrap_err();
        assert!(
            err.to_string().contains("total probability"),
            "unexpected error: {err}"
        );
        assert_same_bits(state.reals(), &before_reals);
        assert_same_bits(state.imags(), &before_imags);
    }
}

#[test]
fn collapse_errors_leave_state_intact() {
    let mut state = State::new_zero(2).unwrap();
    state.apply_h(0).unwrap();
    state.apply_h(1).unwrap();
    let before_reals = state.reals().to_vec();
    let before_imags = state.imags().to_vec();

    assert!(state.collapse_qubit(2, 0.5).is_err());
    assert!(state.collapse_qubit(0, 1.0).is_err());
    assert!(state.collapse_qubit(0, -0.01).is_err());
    assert!(state.collapse_qubit(0, f64::NAN).is_err());

    assert_same_bits(state.reals(), &before_reals);
    assert_same_bits(state.imags(), &before_imags);
}

// ── 06: failed Clifford controlled gates are atomic ─────────────────────────

#[test]
fn invalid_clifford_control_leaves_state_intact() {
    let mut sim = CliffordSimulator::new(1).unwrap();
    let before = sim.probabilities().unwrap();
    assert!(sim.apply(&CliffordGate::CZ(1, 0)).is_err());
    assert_eq!(sim.probabilities().unwrap(), before);
}

#[test]
fn invalid_clifford_controlled_gates_are_phase_atomic() {
    let invalid = [
        (1usize, CliffordGate::CZ(1, 0)),
        (1, CliffordGate::CZ(0, 1)),
        (1, CliffordGate::CZ(0, 0)),
        (1, CliffordGate::CY(1, 0)),
        (1, CliffordGate::CY(0, 1)),
        (1, CliffordGate::CY(0, 0)),
        (2, CliffordGate::CZ(2, 0)),
        (2, CliffordGate::CZ(0, 2)),
        (2, CliffordGate::CZ(1, 1)),
        (2, CliffordGate::CY(2, 1)),
        (2, CliffordGate::CY(1, 2)),
        (2, CliffordGate::CY(1, 1)),
    ];
    for (n, gate) in invalid {
        let mut sim = CliffordSimulator::new(n).unwrap();
        let mut twin = CliffordSimulator::new(n).unwrap();
        for q in 0..n {
            sim.apply(&CliffordGate::H(q)).unwrap();
            twin.apply(&CliffordGate::H(q)).unwrap();
        }
        sim.apply(&CliffordGate::S(0)).unwrap();
        twin.apply(&CliffordGate::S(0)).unwrap();
        if n > 1 {
            sim.apply(&CliffordGate::CX(0, 1)).unwrap();
            twin.apply(&CliffordGate::CX(0, 1)).unwrap();
        }

        let before = sim.probabilities().unwrap();
        assert!(sim.apply(&gate).is_err(), "{gate:?} on {n} qubits");
        assert_eq!(sim.probabilities().unwrap(), before, "{gate:?}");

        // Follow-up gates turn any residual relative-phase error into a
        // probability difference against the untouched twin.
        for q in 0..n {
            sim.apply(&CliffordGate::H(q)).unwrap();
            twin.apply(&CliffordGate::H(q)).unwrap();
        }
        assert_eq!(
            sim.probabilities().unwrap(),
            twin.probabilities().unwrap(),
            "{gate:?} left a hidden phase change"
        );
    }
}

// ── 07: non-finite state import ─────────────────────────────────────────────

#[test]
fn norm_validation_rejects_nan() {
    assert!(State::from_buffers_copy(1, &[f64::NAN, 0.0], &[0.0, 0.0], true).is_err());
}

#[test]
fn norm_validation_rejects_non_finite_and_keeps_normal_behavior() {
    let bad: [(&[f64], &[f64]); 6] = [
        (&[f64::NAN, 0.0], &[0.0, 0.0]),
        (&[0.0, 0.0], &[f64::NAN, 0.0]),
        (&[f64::INFINITY, 0.0], &[0.0, 0.0]),
        (&[0.0, f64::NEG_INFINITY], &[0.0, 0.0]),
        (&[0.0, 0.0], &[f64::INFINITY, 0.0]),
        (&[f64::MAX, 0.0], &[0.0, 0.0]),
    ];
    for &(reals, imags) in &bad {
        assert!(
            State::from_buffers_copy(1, reals, imags, true).is_err(),
            "accepted reals={reals:?} imags={imags:?}"
        );
    }

    let reals = [0.5; 4];
    let imags = [0.0; 4];
    let state = State::from_buffers_copy(2, &reals, &imags, true).unwrap();
    assert_eq!(state.reals(), &reals);
    assert_eq!(state.imags(), &imags);

    // Within normalization tolerance is still accepted.
    let within = [0.5, 0.5, 0.5, 0.5 + 5e-10];
    assert!(State::from_buffers_copy(2, &within, &imags, true).is_ok());

    // Outside tolerance keeps the original error wording.
    let outside = [1.0 + 1e-6, 0.0];
    let err = State::from_buffers_copy(1, &outside, &[0.0, 0.0], true).unwrap_err();
    assert!(err.to_string().contains("not normalized"));

    // Disabling validation retains the unchecked copy behavior.
    let unchecked = State::from_buffers_copy(1, &[2.0, 0.0], &[0.0, 0.0], false).unwrap();
    assert_eq!(unchecked.reals(), &[2.0, 0.0]);
}

// ── 11: parallel Matrix2 enumeration ────────────────────────────────────────

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    fn unit(&mut self) -> f64 {
        ((self.next() >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    }
}

fn normalized_random_state(num_qubits: usize, seed: u64) -> State {
    let len = 1usize << num_qubits;
    let mut rng = Lcg(seed);
    let mut reals = Vec::with_capacity(len);
    let mut imags = Vec::with_capacity(len);
    let mut norm_sq = 0.0;
    for _ in 0..len {
        let re = rng.unit();
        let im = rng.unit();
        norm_sq += re * re + im * im;
        reals.push(re);
        imags.push(im);
    }
    let scale = 1.0 / norm_sq.sqrt();
    for value in reals.iter_mut().chain(imags.iter_mut()) {
        *value *= scale;
    }
    State::from_buffers_copy(num_qubits, &reals, &imags, true).unwrap()
}

fn phase_root(power: usize) -> Complex {
    match power % 4 {
        0 => Complex::new(1.0, 0.0),
        1 => Complex::new(0.0, 1.0),
        2 => Complex::new(-1.0, 0.0),
        _ => Complex::new(0.0, -1.0),
    }
}

/// D1 · DFT4 · D2 / 2: unitary, non-symmetric, with distinct complex
/// entries so a q0/q1 swap or local-bit reordering cannot hide.
fn test_matrix2() -> [Complex; 16] {
    let half = Complex::new(0.5, 0.0);
    let mut matrix = [Complex::new(0.0, 0.0); 16];
    for row in 0..4 {
        for col in 0..4 {
            let left = phase_root(row + 1);
            let root = phase_root(row * col);
            let right = phase_root(2 * col + 1);
            matrix[4 * row + col] = left.mul(root).mul(right).mul(half);
        }
    }
    matrix
}

fn apply_matrix2_reference(state: &State, q0: usize, q1: usize, matrix: &[Complex; 16]) -> State {
    let len = state.len();
    let q0_mask = 1usize << q0;
    let q1_mask = 1usize << q1;
    let mut reals = state.reals().to_vec();
    let mut imags = state.imags().to_vec();
    for base in 0..len {
        if base & (q0_mask | q1_mask) != 0 {
            continue;
        }
        let indices = [
            base,
            base | q0_mask,
            base | q1_mask,
            base | q0_mask | q1_mask,
        ];
        let input = indices.map(|idx| Complex::new(state.reals()[idx], state.imags()[idx]));
        let mut output = [Complex::new(0.0, 0.0); 4];
        for (row, out) in output.iter_mut().enumerate() {
            for (col, amp) in input.iter().enumerate() {
                *out = out.add(matrix[4 * row + col].mul(*amp));
            }
        }
        for (row, idx) in indices.iter().enumerate() {
            reals[*idx] = output[row].re;
            imags[*idx] = output[row].im;
        }
    }
    State::from_buffers_copy(state.num_qubits(), &reals, &imags, false).unwrap()
}

#[test]
fn parallel_matrix2_matches_reference_for_distant_qubits() {
    let matrix = test_matrix2();

    // n=17 stays on the serial path; n>=18 exercises the parallel path.
    let cases: [(usize, usize, usize); 7] = [
        (17, 0, 1),
        (18, 0, 1),
        (18, 0, 17),
        (18, 17, 0),
        (18, 5, 12),
        (18, 12, 5),
        (19, 2, 18),
    ];
    for &(num_qubits, q0, q1) in &cases {
        let seed =
            0x51a7_4bad_0000_0000 ^ ((num_qubits as u64) << 40) ^ ((q0 as u64) << 20) ^ q1 as u64;
        let mut state = normalized_random_state(num_qubits, seed);
        let reference = apply_matrix2_reference(&state, q0, q1, &matrix);

        state.apply_gate(&Gate::Matrix2 { q0, q1, matrix }).unwrap();

        for idx in 0..state.len() {
            assert!(
                (state.reals()[idx] - reference.reals()[idx]).abs() < 1e-12,
                "n={num_qubits} q0={q0} q1={q1} re[{idx}]: {} vs {}",
                state.reals()[idx],
                reference.reals()[idx]
            );
            assert!(
                (state.imags()[idx] - reference.imags()[idx]).abs() < 1e-12,
                "n={num_qubits} q0={q0} q1={q1} im[{idx}]: {} vs {}",
                state.imags()[idx],
                reference.imags()[idx]
            );
        }

        let total: f64 = state
            .reals()
            .iter()
            .zip(state.imags())
            .map(|(re, im)| re * re + im * im)
            .sum();
        assert!(
            (total - 1.0).abs() < 1e-10,
            "n={num_qubits} q0={q0} q1={q1}: norm changed to {total}"
        );
    }
}

// ── 12a: allocation and size boundaries ─────────────────────────────────────

#[test]
fn state_length_rejects_shift_truncation_and_overflow() {
    assert!(estimate_memory_usage(usize::BITS as usize).is_err());
    assert!(State::new_zero(usize::BITS as usize).is_err());
    assert!(State::new_zero(usize::BITS as usize + 1).is_err());
    assert!(State::new_zero(usize::MAX).is_err());
    assert!(matches!(
        State::from_buffers_copy(usize::BITS as usize, &[], &[], true),
        Err(QscError::InvalidArgument(_))
    ));

    #[cfg(target_pointer_width = "64")]
    {
        // `(1 << 32) + 1` used to truncate through `as u32` to shift 1,
        // silently accepting a two-entry buffer as a 2-qubit state.
        let truncated = (1usize << 32) + 1;
        assert!(State::new_zero(truncated).is_err());
        assert!(estimate_memory_usage(truncated).is_err());
        assert!(State::from_buffers_copy(truncated, &[1.0, 0.0], &[0.0, 0.0], false).is_err());
    }
}

#[test]
fn oversized_state_requests_return_errors_without_exhausting_memory() {
    // 64-bit: 60 qubits -> 2^60 * 8 bytes per buffer, total *16 overflows usize.
    // 32-bit: 28 qubits -> same overflow at the platform word width.
    let boundary = usize::BITS as usize - 4;
    assert!(matches!(
        estimate_memory_usage(boundary),
        Err(QscError::InvalidArgument(_))
    ));
    assert!(matches!(
        State::new_zero(boundary),
        Err(QscError::AllocationFailed(_))
    ));
    assert!(matches!(
        State::new_zero(usize::BITS as usize - 1),
        Err(QscError::AllocationFailed(_))
    ));

    // Buffer-length validation still happens before any allocation.
    assert!(matches!(
        State::from_buffers_copy(boundary, &[1.0], &[1.0], false),
        Err(QscError::InvalidArgument(_))
    ));
}

#[test]
fn small_state_allocation_and_try_clone_still_work() {
    let state = State::new_zero(4).unwrap();
    let cloned = state.try_clone().unwrap();
    assert_eq!(state, cloned);
    assert_eq!(cloned.reals(), state.reals());
    assert_eq!(cloned.imags(), state.imags());
    let derived = state.clone();
    assert_eq!(state, derived);
}
