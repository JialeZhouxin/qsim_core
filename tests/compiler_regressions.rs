//! Regression tests for the compiler findings (items 01, 02, 03).
use qsim_core::{Circuit, Complex, Gate, State};

fn assert_basis_output(n: usize, gates: Vec<Gate>, expected_index: usize) {
    let circuit = Circuit::from_gates(n, gates).unwrap();
    let compiled = circuit.compile();
    for (stage, sequence) in [("original", &circuit), ("compiled", &compiled.circuit)] {
        let mut state = State::new_zero(n).unwrap();
        for gate in sequence.gates() {
            state.apply_gate(gate).unwrap();
        }
        let mut probabilities = vec![0.0; state.len()];
        state.probabilities_into(&mut probabilities).unwrap();
        assert!(
            (probabilities[expected_index] - 1.0).abs() < 1e-12,
            "{stage}: expected index {expected_index}, got {probabilities:?}"
        );
    }
}

#[test]
fn identical_matrix2_gates_can_have_a_nontrivial_square() {
    // A cyclic shift of the four basis vectors sends 0 -> 1 -> 2.
    let mut matrix = [Complex::new(0.0, 0.0); 16];
    for col in 0..4 {
        let row = (col + 1) % 4;
        matrix[4 * row + col] = Complex::new(1.0, 0.0);
    }
    let shift = Gate::Matrix2 {
        q0: 0,
        q1: 1,
        matrix,
    };
    assert_basis_output(2, vec![shift.clone(), shift], 2);
}

#[test]
fn matrix2_commutation_uses_the_statevector_bit_order() {
    // CX(0, 1) in State::apply_matrix2 order, swapping indices 1 and 3.
    let mut matrix = [Complex::new(0.0, 0.0); 16];
    for index in [0, 7, 10, 13] {
        matrix[index] = Complex::new(1.0, 0.0);
    }
    let cx = Gate::Matrix2 {
        q0: 0,
        q1: 1,
        matrix,
    };
    let x = Gate::X { target: 0 };
    assert_basis_output(2, vec![x.clone(), cx, x], 2);
}

#[test]
fn commutation_cache_distinguishes_cx_and_cy() {
    let first = Gate::CY {
        control: 0,
        target: 2,
    };
    let second = Gate::CY {
        control: 1,
        target: 2,
    };
    let cx = Gate::CX {
        control: 0,
        target: 2,
    };
    let h = Gate::H { target: 0 };
    // The first three CYs equal CY(1,2). Alternating CY and CX then
    // puts a relative minus sign on q0=1, detected by the final H.
    let gates = vec![
        h.clone(),
        Gate::X { target: 1 },
        first.clone(),
        second.clone(),
        first,
        cx.clone(),
        second,
        cx,
        h,
    ];
    assert_basis_output(3, gates, 3);
}

/// Deterministic LCG (no external dependencies).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    fn below(&mut self, n: u64) -> usize {
        (self.next() % n) as usize
    }
}

fn matrix2_cx(q0: usize, q1: usize) -> Gate {
    let mut matrix = [Complex::new(0.0, 0.0); 16];
    for (row, col) in [(0, 0), (1, 3), (2, 2), (3, 1)] {
        matrix[4 * row + col] = Complex::new(1.0, 0.0);
    }
    Gate::Matrix2 { q0, q1, matrix }
}

fn matrix2_shift() -> [Complex; 16] {
    let mut matrix = [Complex::new(0.0, 0.0); 16];
    for col in 0..4 {
        let row = (col + 1) % 4;
        matrix[4 * row + col] = Complex::new(1.0, 0.0);
    }
    matrix
}

#[test]
fn fixed_seed_mixed_circuits_match_amplitudes() {
    let mut rng = Lcg(0x5EED_1234_9876_ABCD);
    for iteration in 0..120 {
        let n = 3 + rng.below(3);
        let len = 20 + rng.below(40);
        let mut gates = Vec::with_capacity(len);
        for _ in 0..len {
            let q = rng.below(n as u64);
            let kind = rng.below(14);
            let mut other = rng.below(n as u64);
            if other == q && n > 1 {
                other = (other + 1) % n;
            }
            let gate = match kind {
                0 => Gate::H { target: q },
                1 => Gate::X { target: q },
                2 => Gate::Y { target: q },
                3 => Gate::Z { target: q },
                4 => Gate::S { target: q },
                5 => Gate::T { target: q },
                6 => Gate::Ry {
                    target: q,
                    theta: (rng.below(1000) as f64 - 500.0) / 100.0,
                },
                7 => Gate::Rz {
                    target: q,
                    theta: (rng.below(1000) as f64 - 500.0) / 100.0,
                },
                8 => Gate::CX {
                    control: q,
                    target: other,
                },
                9 => Gate::CY {
                    control: q,
                    target: other,
                },
                10 => Gate::CZ {
                    control: q,
                    target: other,
                },
                11 => Gate::Swap { a: q, b: other },
                12 => matrix2_cx(q, other),
                _ => {
                    if rng.below(2) == 0 {
                        Gate::Matrix2 {
                            q0: q,
                            q1: other,
                            matrix: matrix2_shift(),
                        }
                    } else {
                        let (s, c) = (0.3f64).sin_cos();
                        Gate::Matrix1 {
                            target: q,
                            matrix: [
                                Complex::new(1.0, 0.0),
                                Complex::new(0.0, 0.0),
                                Complex::new(0.0, 0.0),
                                Complex::new(c, s),
                            ],
                        }
                    }
                }
            };
            gates.push(gate);
        }
        let circuit = Circuit::from_gates(n, gates).expect("valid mixed circuit");
        let result = circuit.compile();
        assert!(
            result.optimized_gates <= result.original_gates,
            "iteration {iteration}: compile grew gate count"
        );
        let mut orig_state = State::new_zero(n).unwrap();
        for gate in circuit.gates() {
            orig_state.apply_gate(gate).unwrap();
        }
        let mut compiled_state = State::new_zero(n).unwrap();
        for gate in result.circuit.gates() {
            compiled_state.apply_gate(gate).unwrap();
        }
        let (or, oi) = (orig_state.reals(), orig_state.imags());
        let (cr, ci) = (compiled_state.reals(), compiled_state.imags());
        for i in 0..or.len() {
            assert!(
                (or[i] - cr[i]).abs() < 1e-9 && (oi[i] - ci[i]).abs() < 1e-9,
                "iteration {iteration} amplitude {i}: orig ({}, {}), compiled ({}, {})",
                or[i],
                oi[i],
                cr[i],
                ci[i]
            );
        }
    }
}
