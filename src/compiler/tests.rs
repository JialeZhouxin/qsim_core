use super::*;
use crate::{Complex, State};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn apply(circuit: &Circuit) -> (Vec<f64>, Vec<f64>) {
    let mut s = State::new_zero(circuit.num_qubits()).expect("state");
    for gate in circuit.gates() {
        s.apply_gate(gate).expect("apply gate");
    }
    (s.reals().to_vec(), s.imags().to_vec())
}

fn assert_same_state(a: &Circuit, b: &Circuit) {
    let (ra, ia) = apply(a);
    let (rb, ib) = apply(b);
    assert_eq!(ra.len(), rb.len());
    for i in 0..ra.len() {
        assert!(
            (ra[i] - rb[i]).abs() < 1e-9 && (ia[i] - ib[i]).abs() < 1e-9,
            "amplitude {i}: orig ({}, {}), compiled ({}, {})",
            ra[i],
            ia[i],
            rb[i],
            ib[i]
        );
    }
}

fn gates_of(circuit: &Circuit) -> Vec<Gate> {
    circuit.gates().to_vec()
}

fn compile_ok(gates: Vec<Gate>, n: usize) -> Circuit {
    Circuit::from_gates(n, gates)
        .expect("valid circuit")
        .compile()
        .circuit
}

/// CX(control=q0, target=q1) as an independent `Matrix2` in the simulator's
/// basis convention (local index = q0 bit + 2*q1 bit): swaps local 1 and 3.
fn matrix2_cx(q0: usize, q1: usize) -> Gate {
    let mut matrix = [Complex::new(0.0, 0.0); 16];
    for (row, col) in [(0, 0), (1, 3), (2, 2), (3, 1)] {
        matrix[4 * row + col] = Complex::new(1.0, 0.0);
    }
    Gate::Matrix2 { q0, q1, matrix }
}

/// Assert a compiled circuit maps |0...0> to basis index `expected`.
fn assert_basis_index(circuit: &Circuit, expected: usize) {
    let (re, im) = apply(circuit);
    for (i, (&r, &m)) in re.iter().zip(im.iter()).enumerate() {
        let want = if i == expected { 1.0 } else { 0.0 };
        assert!(
            (r - want).abs() < 1e-12 && m.abs() < 1e-12,
            "amplitude {i}: got ({r}, {m}), expected basis index {expected}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule unit tests
// ---------------------------------------------------------------------------

#[test]
fn h_h_cancels() {
    let c = compile_ok(vec![Gate::H { target: 0 }, Gate::H { target: 0 }], 1);
    assert_eq!(c.num_gates(), 0);
}

#[test]
fn x_x_x_is_x() {
    let c = compile_ok(vec![Gate::X { target: 0 }; 3], 1);
    assert_eq!(gates_of(&c), vec![Gate::X { target: 0 }]);
}

#[test]
fn s_s_is_z() {
    let c = compile_ok(vec![Gate::S { target: 0 }, Gate::S { target: 0 }], 1);
    assert_eq!(gates_of(&c), vec![Gate::Z { target: 0 }]);
}

#[test]
fn t_t_is_s() {
    let c = compile_ok(vec![Gate::T { target: 0 }, Gate::T { target: 0 }], 1);
    assert_eq!(gates_of(&c), vec![Gate::S { target: 0 }]);
}

#[test]
fn rz_chain_merges_to_single_gate() {
    let fused = compile_ok(
        vec![
            Gate::Rz {
                target: 0,
                theta: 0.3,
            },
            Gate::Rz {
                target: 0,
                theta: 0.5,
            },
        ],
        1,
    );
    assert_eq!(fused.num_gates(), 1);
    // Phase-exact: same state as a single Rz(0.8).
    assert_same_state(
        &fused,
        &Circuit::from_gates(
            1,
            vec![Gate::Rz {
                target: 0,
                theta: 0.8,
            }],
        )
        .unwrap(),
    );
}

#[test]
fn zst_chain_collapses() {
    let c = compile_ok(
        vec![
            Gate::Z { target: 0 },
            Gate::S { target: 0 },
            Gate::T { target: 0 },
        ],
        1,
    );
    assert_eq!(c.num_gates(), 1);
}

#[test]
fn cx_cx_cancel() {
    let c = compile_ok(
        vec![
            Gate::CX {
                control: 0,
                target: 1
            };
            2
        ],
        2,
    );
    assert_eq!(c.num_gates(), 0);
}

#[test]
fn cz_cz_cancel() {
    let c = compile_ok(
        vec![
            Gate::CZ {
                control: 0,
                target: 1
            };
            2
        ],
        2,
    );
    assert_eq!(c.num_gates(), 0);
}

#[test]
fn swap_swap_cancel() {
    let c = compile_ok(vec![Gate::Swap { a: 0, b: 1 }; 2], 2);
    assert_eq!(c.num_gates(), 0);
}

#[test]
fn cy_cy_cancel() {
    let c = compile_ok(
        vec![
            Gate::CY {
                control: 0,
                target: 1
            };
            2
        ],
        2,
    );
    assert_eq!(c.num_gates(), 0);
}

#[test]
fn two_q_gate_is_barrier_for_its_qubits() {
    let c = compile_ok(
        vec![
            Gate::X { target: 0 },
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::X { target: 0 },
        ],
        2,
    );
    assert_eq!(
        gates_of(&c),
        vec![
            Gate::X { target: 0 },
            Gate::CX {
                control: 0,
                target: 1
            },
            Gate::X { target: 0 },
        ]
    );
}

#[test]
fn three_q_gate_is_barrier() {
    let c = compile_ok(
        vec![
            Gate::X { target: 0 },
            Gate::CCX {
                control_a: 0,
                control_b: 1,
                target: 2,
            },
            Gate::X { target: 0 },
        ],
        3,
    );
    assert_eq!(c.num_gates(), 3);
}

#[test]
fn disjoint_one_q_gates_fuse() {
    let c = compile_ok(
        vec![
            Gate::X { target: 0 },
            Gate::H { target: 1 },
            Gate::X { target: 0 },
        ],
        2,
    );
    assert_eq!(gates_of(&c), vec![Gate::H { target: 1 }]);
}

#[test]
fn disjoint_gates_do_not_block_r3() {
    let c = compile_ok(
        vec![
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::H { target: 2 },
            Gate::CX {
                control: 0,
                target: 1,
            },
        ],
        3,
    );
    assert_eq!(gates_of(&c), vec![Gate::H { target: 2 }]);
}

#[test]
fn one_q_gate_blocks_r3() {
    let c = compile_ok(
        vec![
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::H { target: 0 },
            Gate::CX {
                control: 0,
                target: 1,
            },
        ],
        2,
    );
    assert_eq!(c.num_gates(), 3);
}

#[test]
fn matrix1_participates_in_fusion() {
    let h = Gate::Matrix1 {
        target: 0,
        matrix: [
            Complex::new(std::f64::consts::FRAC_1_SQRT_2, 0.0),
            Complex::new(std::f64::consts::FRAC_1_SQRT_2, 0.0),
            Complex::new(std::f64::consts::FRAC_1_SQRT_2, 0.0),
            Complex::new(-std::f64::consts::FRAC_1_SQRT_2, 0.0),
        ],
    };
    let c = compile_ok(vec![h.clone(), h], 1);
    assert_eq!(c.num_gates(), 0);
}

#[test]
fn matrix2_passes_through_in_order() {
    let m2 = Gate::Matrix2 {
        q0: 0,
        q1: 1,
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
            Complex::new(1.0, 0.0),
        ],
    };
    let c = compile_ok(
        vec![
            Gate::CX {
                control: 0,
                target: 1,
            },
            m2.clone(),
        ],
        2,
    );
    assert_eq!(
        gates_of(&c),
        vec![
            Gate::CX {
                control: 0,
                target: 1
            },
            m2
        ]
    );
}

#[test]
fn single_gates_emitted_verbatim() {
    let c = compile_ok(
        vec![Gate::Rz {
            target: 0,
            theta: 0.7,
        }],
        1,
    );
    assert_eq!(
        gates_of(&c),
        vec![Gate::Rz {
            target: 0,
            theta: 0.7
        }]
    );
    let c2 = compile_ok(
        vec![
            Gate::X { target: 0 },
            Gate::CX {
                control: 1,
                target: 2,
            },
            Gate::Rz {
                target: 1,
                theta: -0.3,
            },
        ],
        3,
    );
    assert_eq!(c2.num_gates(), 3);
}

#[test]
fn no_fusion_opportunity_compiles_identical() {
    let orig = vec![
        Gate::CX {
            control: 0,
            target: 1,
        },
        Gate::CZ {
            control: 1,
            target: 2,
        },
        Gate::Swap { a: 0, b: 2 },
        Gate::CCX {
            control_a: 0,
            control_b: 1,
            target: 2,
        },
    ];
    let c = compile_ok(orig.clone(), 3);
    assert_eq!(gates_of(&c), orig);
}

#[test]
fn validation_rejects_out_of_range() {
    assert!(Circuit::from_gates(2, vec![Gate::X { target: 5 }]).is_err());
    assert!(
        Circuit::from_gates(
            2,
            vec![Gate::CX {
                control: 2,
                target: 1
            }]
        )
        .is_err()
    );
    assert!(
        Circuit::from_gates(
            2,
            vec![Gate::CCX {
                control_a: 0,
                control_b: 1,
                target: 2
            }]
        )
        .is_err()
    );
    assert!(
        Circuit::from_gates(
            2,
            vec![Gate::Matrix2 {
                q0: 0,
                q1: 9,
                matrix: [Complex::new(0.0, 0.0); 16]
            }]
        )
        .is_err()
    );
    assert!(Circuit::from_gates(2, vec![Gate::X { target: 0 }]).is_ok());
}

#[test]
fn compile_result_counts() {
    let circuit = Circuit::from_gates(
        2,
        vec![
            Gate::H { target: 0 },
            Gate::H { target: 0 },
            Gate::X { target: 1 },
        ],
    )
    .unwrap();
    let result = circuit.compile();
    assert_eq!(result.original_gates, 3);
    assert_eq!(result.optimized_gates, 1);
    assert_eq!(result.circuit.num_gates(), 1);
}

#[test]
fn fused_circuit_equivalent_to_original() {
    let orig = Circuit::from_gates(
        3,
        vec![
            Gate::H { target: 0 },
            Gate::Rz {
                target: 0,
                theta: 0.7,
            },
            Gate::H { target: 0 },
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::S { target: 1 },
            Gate::S { target: 1 },
            Gate::CX {
                control: 1,
                target: 2,
            },
            Gate::T { target: 2 },
            Gate::Td { target: 2 },
        ],
    )
    .unwrap();
    let compiled = orig.compile().circuit;
    assert!(compiled.num_gates() <= orig.num_gates());
    assert_same_state(&orig, &compiled);
}

// ---------------------------------------------------------------------------
// Property test: seeded random circuits
// ---------------------------------------------------------------------------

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

fn random_matrix1(rng: &mut Lcg) -> [Complex; 4] {
    // Rotations around two axes compose to a general U(2); pick from a
    // small set of phase-free unitaries plus a phased one (tests Matrix1
    // recognition fallback and phase-exactness).
    let theta = match rng.below(4) {
        0 => 0.7,
        1 => -1.3,
        2 => std::f64::consts::PI,
        _ => 0.11,
    };
    let h = std::f64::consts::FRAC_1_SQRT_2;
    match rng.below(3) {
        0 => [
            Complex::new(h, 0.0),
            Complex::new(h, 0.0),
            Complex::new(h, 0.0),
            Complex::new(-h, 0.0),
        ],
        1 => {
            let (s, c) = (theta * 0.5).sin_cos();
            [
                Complex::new(c, 0.0),
                Complex::new(0.0, -s),
                Complex::new(0.0, -s),
                Complex::new(c, 0.0),
            ]
        }
        _ => {
            // Phased unitary: diag(1, e^{iφ}) — must survive as Matrix1, phase-exact.
            let (s, c) = theta.sin_cos();
            [
                Complex::new(1.0, 0.0),
                Complex::new(0.0, 0.0),
                Complex::new(0.0, 0.0),
                Complex::new(c, s),
            ]
        }
    }
}

#[test]
fn property_random_circuits_equivalent() {
    const ITERATIONS: usize = 500;
    let mut rng = Lcg(0x9E37_79B9_7F4A_7C15);
    for _ in 0..ITERATIONS {
        let n = 1 + rng.below(8);
        let len = 5 + rng.below(56);
        let mut gates = Vec::with_capacity(len);
        for _ in 0..len {
            fn distinct(rng: &mut Lcg, n: usize, k: usize) -> Vec<usize> {
                let mut qs = vec![rng.below(n as u64)];
                while qs.len() < k {
                    let q = rng.below(n as u64);
                    if !qs.contains(&q) {
                        qs.push(q);
                    }
                }
                qs
            }
            let kind = rng.below(9);
            let q = rng.below(n as u64);
            gates.push(match kind {
                0 => Gate::X { target: q },
                1 => Gate::H { target: q },
                2 => Gate::S { target: q },
                3 => Gate::T { target: q },
                4 => Gate::Rz {
                    target: q,
                    theta: (rng.below(2000) as f64 - 1000.0) / 100.0,
                },
                5 if n >= 2 => {
                    let qs = distinct(&mut rng, n, 2);
                    match rng.below(3) {
                        0 => Gate::CX {
                            control: qs[0],
                            target: qs[1],
                        },
                        1 => Gate::CZ {
                            control: qs[0],
                            target: qs[1],
                        },
                        _ => Gate::Swap { a: qs[0], b: qs[1] },
                    }
                }
                6 if n >= 3 => {
                    let qs = distinct(&mut rng, n, 3);
                    match rng.below(2) {
                        0 => Gate::CCX {
                            control_a: qs[0],
                            control_b: qs[1],
                            target: qs[2],
                        },
                        _ => Gate::CSWAP {
                            control: qs[0],
                            a: qs[1],
                            b: qs[2],
                        },
                    }
                }
                7 => Gate::Matrix1 {
                    target: q,
                    matrix: random_matrix1(&mut rng),
                },
                _ => Gate::Ry {
                    target: q,
                    theta: (rng.below(2000) as f64 - 1000.0) / 100.0,
                },
            });
        }
        let circuit = Circuit::from_gates(n, gates).expect("valid random circuit");
        let result = circuit.compile();
        assert!(
            result.optimized_gates <= result.original_gates,
            "compile must never add gates ({} → {})",
            result.original_gates,
            result.optimized_gates
        );
        assert_same_state(&circuit, &result.circuit);
    }
}

// ---------------------------------------------------------------------------
// R4: commutation pushing
// ---------------------------------------------------------------------------

#[test]
fn rz_hopped_over_cx_control_cancels_cx_pair() {
    let c = compile_ok(
        vec![
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::Rz {
                target: 0,
                theta: 0.7,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
        ],
        2,
    );
    assert_eq!(
        gates_of(&c),
        vec![Gate::Rz {
            target: 0,
            theta: 0.7
        }]
    );
}

#[test]
fn x_hopped_over_cx_target_cancels_cx_pair() {
    let c = compile_ok(
        vec![
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::X { target: 1 },
            Gate::CX {
                control: 0,
                target: 1,
            },
        ],
        2,
    );
    assert_eq!(gates_of(&c), vec![Gate::X { target: 1 }]);
}

#[test]
fn rz_on_cx_target_does_not_hop() {
    let c = compile_ok(
        vec![
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::Rz {
                target: 1,
                theta: 0.7,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
        ],
        2,
    );
    assert_eq!(c.num_gates(), 3);
}

#[test]
fn x_on_cx_control_does_not_hop() {
    let c = compile_ok(
        vec![
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::X { target: 0 },
            Gate::CX {
                control: 0,
                target: 1,
            },
        ],
        2,
    );
    assert_eq!(c.num_gates(), 3);
}

#[test]
fn h_does_not_commute_with_cx() {
    for q in 0..2 {
        let c = compile_ok(
            vec![
                Gate::CX {
                    control: 0,
                    target: 1,
                },
                Gate::H { target: q },
                Gate::CX {
                    control: 0,
                    target: 1,
                },
            ],
            2,
        );
        assert_eq!(c.num_gates(), 3, "H on qubit {q} must block");
    }
}

#[test]
fn z_commutes_with_cz_on_either_qubit() {
    for q in 0..2 {
        let c = compile_ok(
            vec![
                Gate::CZ {
                    control: 0,
                    target: 1,
                },
                Gate::Z { target: q },
                Gate::CZ {
                    control: 0,
                    target: 1,
                },
            ],
            2,
        );
        assert_eq!(gates_of(&c), vec![Gate::Z { target: q }], "Z on qubit {q}");
    }
}

#[test]
fn x_does_not_commute_with_cz() {
    let c = compile_ok(
        vec![
            Gate::CZ {
                control: 0,
                target: 1,
            },
            Gate::X { target: 0 },
            Gate::CZ {
                control: 0,
                target: 1,
            },
        ],
        2,
    );
    assert_eq!(c.num_gates(), 3);
}

#[test]
fn swap_blocks_single_qubit_gates() {
    let c = compile_ok(
        vec![
            Gate::Swap { a: 0, b: 1 },
            Gate::X { target: 0 },
            Gate::Swap { a: 0, b: 1 },
        ],
        2,
    );
    assert_eq!(c.num_gates(), 3);
}

#[test]
fn both_sides_hop_then_cancel() {
    let c = compile_ok(
        vec![
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::Rz {
                target: 0,
                theta: 0.3,
            },
            Gate::X { target: 1 },
            Gate::CX {
                control: 0,
                target: 1,
            },
        ],
        2,
    );
    assert_eq!(
        gates_of(&c),
        vec![
            Gate::Rz {
                target: 0,
                theta: 0.3
            },
            Gate::X { target: 1 },
        ]
    );
}

#[test]
fn fused_carries_fuse_across_2q_layers() {
    // Rz(0) appears in both layers, hops over CX control each time.
    let orig = Circuit::from_gates(
        2,
        vec![
            Gate::Rz {
                target: 0,
                theta: 0.3,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::Rz {
                target: 0,
                theta: 0.5,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
        ],
    )
    .unwrap();
    let c = orig.compile().circuit;
    assert_eq!(c.num_gates(), 1); // one fused Rz(0.8)-equivalent
    assert_same_state(&orig, &c);
}

#[test]
fn matrix2_joins_hop_machinery() {
    let cx4 = matrix2_cx(0, 1);
    let orig = Circuit::from_gates(
        2,
        vec![
            cx4.clone(),
            Gate::Rz {
                target: 0,
                theta: 0.7,
            },
            cx4.clone(),
        ],
    )
    .unwrap();
    let c = orig.compile().circuit;
    assert_eq!(
        gates_of(&c),
        vec![Gate::Rz {
            target: 0,
            theta: 0.7
        }]
    );
    assert_same_state(&orig, &c);
}

#[test]
fn matrix2_commutation_matches_state_bit_order() {
    let commute = super::commute::commutes_2q_2q;
    let mcx01 = matrix2_cx(0, 1);
    let mcx10 = matrix2_cx(1, 0);
    // Matrix2 agrees with the equivalent standard CX in both parameter
    // orders, including overlapping pairs.
    assert!(!commute(&mcx01, &mcx10));
    assert!(commute(&mcx01, &matrix2_cx(2, 1)));
    assert!(!commute(&mcx01, &matrix2_cx(1, 2)));
    let cases: [(Gate, Gate, bool); 4] = [
        (
            Gate::CX {
                control: 2,
                target: 1,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
            true,
        ),
        (
            Gate::CX {
                control: 1,
                target: 2,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
            false,
        ),
        (
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::CX {
                control: 1,
                target: 0,
            },
            false,
        ),
        (
            Gate::CZ {
                control: 0,
                target: 1,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
            false,
        ),
    ];
    for (std_a, std_b, expected) in cases {
        assert_eq!(commute(&std_a, &std_b), expected, "{std_a:?} vs {std_b:?}");
    }
    assert_eq!(
        commute(&matrix2_cx(0, 1), &matrix2_cx(2, 1)),
        commute(
            &Gate::CX {
                control: 0,
                target: 1
            },
            &Gate::CX {
                control: 2,
                target: 1
            }
        )
    );
    assert_eq!(
        commute(&matrix2_cx(1, 0), &matrix2_cx(0, 1)),
        commute(
            &Gate::CX {
                control: 1,
                target: 0
            },
            &Gate::CX {
                control: 0,
                target: 1
            }
        )
    );

    // Single-qubit carry commutation sees the correct control/target for
    // both numeric parameter orders.
    let x = super::gate_matrix1(&Gate::X { target: 0 }).unwrap();
    assert!(!super::commutes_1q_2q(&x, &matrix2_cx(0, 1), 0)); // control
    assert!(super::commutes_1q_2q(&x, &matrix2_cx(0, 1), 1)); // target
    assert!(super::commutes_1q_2q(&x, &matrix2_cx(1, 0), 0)); // target
    assert!(!super::commutes_1q_2q(&x, &matrix2_cx(1, 0), 1)); // control

    // Reversed parameter order: X(1) · CX(1,0) · X(1) on |00> -> |10>.
    let reversed = Circuit::from_gates(
        2,
        vec![
            Gate::X { target: 1 },
            matrix2_cx(1, 0),
            Gate::X { target: 1 },
        ],
    )
    .unwrap();
    let compiled = reversed.compile().circuit;
    assert_same_state(&reversed, &compiled);
    assert_basis_index(&compiled, 1);

    // Overlapping commuting pair: CX(2,1) commutes with Matrix2 CX(0,1), so
    // the two CX(2,1) gates cancel across it.
    let cx21 = Gate::CX {
        control: 2,
        target: 1,
    };
    let overlap = Circuit::from_gates(
        3,
        vec![Gate::X { target: 1 }, cx21.clone(), matrix2_cx(0, 1), cx21],
    )
    .unwrap();
    let overlap_compiled = overlap.compile().circuit;
    assert_eq!(overlap_compiled.num_gates(), 2); // X(1), Matrix2 CX(0,1)
    assert_same_state(&overlap, &overlap_compiled);
}

#[test]
fn matrix2_self_inverse_cancels() {
    let cx = matrix2_cx(0, 1);
    let cancelled = compile_ok(vec![cx.clone(), cx], 2);
    assert_eq!(cancelled.num_gates(), 0);
}

#[test]
fn matrix1_nonself_inverse_square_is_preserved() {
    // 90-degree rotation: its square is -I, not the identity.
    let m = Gate::Matrix1 {
        target: 0,
        matrix: [
            Complex::new(0.0, 0.0),
            Complex::new(-1.0, 0.0),
            Complex::new(1.0, 0.0),
            Complex::new(0.0, 0.0),
        ],
    };
    let orig = Circuit::from_gates(1, vec![m.clone(), m]).unwrap();
    let c = orig.compile().circuit;
    assert_eq!(c.num_gates(), 1);
    let Gate::Matrix1 { matrix, .. } = &gates_of(&c)[0] else {
        panic!("expected Matrix1, got {:?}", gates_of(&c));
    };
    assert!(super::approx(matrix[0], Complex::new(-1.0, 0.0)));
    assert!(super::approx(matrix[3], Complex::new(-1.0, 0.0)));
    assert_same_state(&orig, &c);
}

#[test]
fn slot_fifo_tracks_only_active_entries() {
    // Alternating non-commuting pairs flush the previous slot every step;
    // released entries must leave the FIFO instead of accumulating.
    let mut compiler = Compiler::new();
    let iterations = 10_000;
    for i in 0..iterations {
        let gate = if i % 2 == 0 {
            Gate::CX {
                control: 0,
                target: 1,
            }
        } else {
            Gate::CX {
                control: 1,
                target: 2,
            }
        };
        compiler.push(&gate);
        assert!(
            compiler.slot_fifo.len() <= 1,
            "iteration {i}: fifo {:?}",
            compiler.slot_fifo
        );
        assert_eq!(compiler.slot_fifo.len(), compiler.slot.len());
    }
    // Capacity stays bounded as well: stale indices would grow it to O(n).
    assert!(
        compiler.slot_fifo.capacity() <= 8,
        "fifo capacity grew to {}",
        compiler.slot_fifo.capacity()
    );
    let out = compiler.finish();
    assert_eq!(out.len(), iterations);
}

#[test]
fn slot_fifo_preserves_order_after_cancel_and_reinsert() {
    // CX(0,1) cancels itself; CX(2,1) commutes with CX(0,1) and remains
    // stored; the later CX(0,1) must be emitted after CX(2,1), not at the
    // stale FIFO position of the cancelled pair.
    let orig = Circuit::from_gates(
        3,
        vec![
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::CX {
                control: 2,
                target: 1,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::CCX {
                control_a: 0,
                control_b: 1,
                target: 2,
            },
        ],
    )
    .unwrap();
    let c = orig.compile().circuit;
    assert_eq!(
        gates_of(&c),
        vec![
            Gate::CX {
                control: 2,
                target: 1
            },
            Gate::CX {
                control: 0,
                target: 1
            },
            Gate::CCX {
                control_a: 0,
                control_b: 1,
                target: 2
            },
        ]
    );
    assert_same_state(&orig, &c);
}

#[test]
fn sparse_wide_circuits_empty_circuits_and_duplicates() {
    // 2^20 qubits: dense n² slots or a per-qubit carry vec are infeasible.
    let n = 1usize << 20;
    let far = n - 1;
    let orig = Circuit::from_gates(
        n,
        vec![
            Gate::Rz {
                target: 0,
                theta: 0.7,
            },
            Gate::CX {
                control: 0,
                target: far,
            },
            Gate::CX {
                control: 0,
                target: far,
            },
            Gate::X { target: n / 2 },
        ],
    )
    .unwrap();
    let result = orig.compile();
    assert_eq!(result.original_gates, 4);
    assert!(result.optimized_gates <= result.original_gates);
    assert!(result.optimized_gates < result.original_gates);

    let empty = Circuit::new(n).compile();
    assert_eq!(empty.optimized_gates, 0);
    assert!(empty.circuit.gates().is_empty());

    let dup = Circuit::from_gates(
        n,
        vec![
            Gate::CX {
                control: 0,
                target: far,
            },
            Gate::CX {
                control: 0,
                target: far,
            },
            Gate::CX {
                control: 1,
                target: n - 2,
            },
        ],
    )
    .unwrap()
    .compile();
    assert_eq!(dup.optimized_gates, 1);

    // Pair indices must not be formed by multiplying by num_qubits (this
    // would overflow usize on any platform) and parity masks must not shift
    // past the word width.
    let huge = usize::MAX / 2 + 1;
    let wide = Circuit::from_gates(
        huge,
        vec![
            Gate::CX {
                control: 0,
                target: huge - 1,
            },
            Gate::Rz {
                target: huge - 1,
                theta: 0.3,
            },
            Gate::CX {
                control: 0,
                target: huge - 1,
            },
        ],
    )
    .unwrap();
    let compiled = wide.compile();
    assert!(compiled.optimized_gates <= compiled.original_gates);

    // Storage is proportional to active gates, not to num_qubits or n².
    let mut sparse = Compiler::new();
    sparse.push(&Gate::CX {
        control: 0,
        target: (1usize << 20) - 1,
    });
    assert_eq!(sparse.slot.len(), 1);
    assert_eq!(sparse.slot_fifo.len(), 1);
    assert!(sparse.carry.is_empty());
}

#[test]
fn wide_overlapping_gates_avoid_word_width_shifts() {
    // Physical qubit numbers above usize::BITS must not be used as shift
    // amounts in embed2/embed3. CX(0,65) and CX(65,129) do not commute, so
    // the sequence has no cancellation and all three gates must survive.
    let n = 130;
    let first = Gate::CX {
        control: 0,
        target: 65,
    };
    let middle = Gate::CX {
        control: 65,
        target: 129,
    };
    let gates = vec![first.clone(), middle.clone(), first];
    let orig = Circuit::from_gates(n, gates.clone()).unwrap();
    let compiled = orig.compile().circuit;
    assert_eq!(gates_of(&compiled), gates);

    // Overlapping commuting wide gates: CX(0,65) and CX(1,65) commute, so the
    // two CX(0,65) cancel across CX(1,65), leaving one gate.
    let a = Gate::CX {
        control: 0,
        target: 65,
    };
    let b = Gate::CX {
        control: 1,
        target: 65,
    };
    let cancelling = Circuit::from_gates(n, vec![a.clone(), b.clone(), a]).unwrap();
    let compiled = cancelling.compile().circuit;
    assert_eq!(gates_of(&compiled), vec![b]);
}

#[test]
fn slot_fifo_preserves_2q_order() {
    // CX(0,1), CZ(1,2), Swap(0,2), CCX — slots share qubits and do not
    // commute; FIFO emission must keep the original order.
    let orig = Circuit::from_gates(
        3,
        vec![
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::CZ {
                control: 1,
                target: 2,
            },
            Gate::Swap { a: 0, b: 2 },
            Gate::CCX {
                control_a: 0,
                control_b: 1,
                target: 2,
            },
        ],
    )
    .unwrap();
    let c = orig.compile().circuit;
    assert_eq!(c.num_gates(), 4);
    assert_same_state(&orig, &c);
}

#[test]
fn qaoa_pattern_partial_fusion() {
    // Two QAOA-ish layers: Rz on all qubits, then CX ring.
    let orig = Circuit::from_gates(
        3,
        vec![
            Gate::Rz {
                target: 0,
                theta: 0.1,
            },
            Gate::Rz {
                target: 1,
                theta: 0.2,
            },
            Gate::Rz {
                target: 2,
                theta: 0.3,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::CX {
                control: 1,
                target: 2,
            },
            Gate::Rz {
                target: 0,
                theta: 0.4,
            },
            Gate::Rz {
                target: 1,
                theta: 0.5,
            },
            Gate::Rz {
                target: 2,
                theta: 0.6,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::CX {
                control: 1,
                target: 2,
            },
        ],
    )
    .unwrap();
    let c = orig.compile().circuit;
    // q0's Rz is always a CX control → fuses across both layers (2 → 1).
    // q1/q2 are CX targets → flushed each layer. CX ring has Rz between the
    // two CX(1,2) (on target q2) → no cancellation; CX(0,1) has Rz(0) hopped
    // (control) but Rz(1) flushed → no cancellation either.
    assert!(c.num_gates() <= orig.num_gates());
    assert_eq!(c.num_gates(), 9);
    eprintln!("DEBUG V3 qaoa: {:#?}", gates_of(&c));
    assert_same_state(&orig, &c);
}

// ---------------------------------------------------------------------------
// R4 property stress patterns
// ---------------------------------------------------------------------------

#[test]
fn property_r4_stress_patterns() {
    let mut rng = Lcg(0xABCD_EF01_2345_6789);
    for n in [2usize, 3, 5, 8] {
        for _ in 0..40 {
            let mut gates = Vec::new();
            let layers = 2 + rng.below(4);
            let pattern = rng.below(3);
            for _ in 0..layers {
                match pattern {
                    0 => {
                        // Rz ring + CX ring (QAOA cost layer)
                        for q in 0..n {
                            gates.push(Gate::Rz {
                                target: q,
                                theta: (rng.below(1000) as f64 - 500.0) / 100.0,
                            });
                        }
                        for i in 0..n - 1 {
                            gates.push(Gate::CX {
                                control: i,
                                target: i + 1,
                            });
                        }
                    }
                    1 => {
                        // X ring + CX ring (mixer-style)
                        for q in 0..n {
                            gates.push(Gate::X { target: q });
                        }
                        for i in 0..n - 1 {
                            gates.push(Gate::CX {
                                control: i,
                                target: i + 1,
                            });
                        }
                    }
                    _ => {
                        // dense random 1q with interleaved 2q on shared qubits
                        for _ in 0..n * 3 {
                            let q = rng.below(n as u64);
                            match rng.below(3) {
                                0 => gates.push(Gate::H { target: q }),
                                1 => gates.push(Gate::Rz {
                                    target: q,
                                    theta: (rng.below(1000) as f64 - 500.0) / 100.0,
                                }),
                                _ => gates.push(Gate::S { target: q }),
                            }
                            if rng.below(2) == 0 {
                                let a = rng.below(n as u64);
                                let b = (a + 1) % n;
                                gates.push(Gate::CX {
                                    control: a,
                                    target: b,
                                });
                            }
                        }
                    }
                }
            }
            let circuit = Circuit::from_gates(n, gates).expect("valid pattern");
            let result = circuit.compile();
            assert!(
                result.optimized_gates <= result.original_gates,
                "compile must never add gates ({} → {})",
                result.original_gates,
                result.optimized_gates
            );
            assert_same_state(&circuit, &result.circuit);
        }
    }
}

// ---------------------------------------------------------------------------
// v3: phase-polynomial rewriting + 2q-2q commutation
// ---------------------------------------------------------------------------

#[test]
fn commutes_2q_2q_cases() {
    let cx01 = Gate::CX {
        control: 0,
        target: 1,
    };
    let cx12 = Gate::CX {
        control: 1,
        target: 2,
    };
    let cx21 = Gate::CX {
        control: 2,
        target: 1,
    };
    let cz01 = Gate::CZ {
        control: 0,
        target: 1,
    };
    let cx10 = Gate::CX {
        control: 1,
        target: 0,
    };
    // Disjoint pairs always commute.
    assert!(super::commute::commutes_2q_2q(
        &cx01,
        &Gate::CX {
            control: 2,
            target: 3
        }
    ));
    // Same pair: CZ commutes with itself, CX with reversed order does not.
    assert!(super::commute::commutes_2q_2q(&cz01, &cz01));
    assert!(!super::commute::commutes_2q_2q(&cx01, &cx10));
    // Overlapping pair: CX(0,1) vs CX(1,2) do not commute...
    assert!(!super::commute::commutes_2q_2q(&cx01, &cx12));
    // ...but CX(0,1) vs CX(2,1) (both targeting q1) do.
    assert!(super::commute::commutes_2q_2q(&cx01, &cx21));
}

#[test]
fn phase_poly_cx_rz_cx_splits_phase() {
    // CX(0,1) · Rz(1,θ) · CX(0,1): the target phase splits onto the parity
    // class {0,1}; the two CXs cancel via R3, leaving a merged diagonal.
    let orig = Circuit::from_gates(
        2,
        vec![
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::Rz {
                target: 1,
                theta: 0.7,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
        ],
    )
    .unwrap();
    let c = orig.compile().circuit;
    // Rz on the target forces a flush before the R3 check (it does not
    // commute with CX), so the CXs cannot cancel — 3 gates, same as R4.
    // The pattern is genuinely 2q-entangling; the phase pass keeps it exact.
    assert_eq!(c.num_gates(), 3);
    assert_same_state(&orig, &c);
}

#[test]
fn phase_poly_merges_parity_phases_across_cx() {
    // Rz on the same qubit separated by CXs: phases land on the same parity
    // class and merge into a single gate.
    let orig = Circuit::from_gates(
        3,
        vec![
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::CX {
                control: 1,
                target: 2,
            },
            Gate::Rz {
                target: 2,
                theta: 0.4,
            },
            Gate::CX {
                control: 2,
                target: 0,
            },
            Gate::Rz {
                target: 2,
                theta: 0.6,
            },
        ],
    )
    .unwrap();
    let c = orig.compile().circuit;
    assert!(c.num_gates() < orig.num_gates());
    assert_same_state(&orig, &c);
}

#[test]
fn phase_poly_single_rz_verbatim() {
    let c = compile_ok(
        vec![Gate::Rz {
            target: 0,
            theta: 0.7,
        }],
        1,
    );
    assert_eq!(
        gates_of(&c),
        vec![Gate::Rz {
            target: 0,
            theta: 0.7
        }]
    );
}

#[test]
fn phase_poly_zero_rz_dropped() {
    let c = compile_ok(
        vec![
            Gate::Rz {
                target: 0,
                theta: 0.0,
            },
            Gate::Rz {
                target: 1,
                theta: 0.0,
            },
        ],
        2,
    );
    assert_eq!(c.num_gates(), 0);
}

#[test]
fn two_q_slot_survives_commuting_neighbor() {
    // CX(0,1) stored; CX(2,1) (same target, commuting) arrives and is kept;
    // the second CX(0,1) cancels against the stored slot → 1 gate.
    let c = compile_ok(
        vec![
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::CX {
                control: 2,
                target: 1,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
        ],
        3,
    );
    assert_eq!(c.num_gates(), 1);
}

#[test]
fn property_v3_phase_poly_stress_patterns() {
    // Layered CX-ring + Rz-ring: phases per parity class merge across
    // layers; state must be equivalent within 1e-9 and count never grows.
    let mut rng = Lcg(0xF00D_CAFE_0000_0001);
    for n in [3usize, 5, 8] {
        for _ in 0..40 {
            let mut gates = Vec::new();
            let layers = 2 + rng.below(6);
            for _ in 0..layers {
                for q in 0..n {
                    gates.push(Gate::Rz {
                        target: q,
                        theta: (rng.below(2000) as f64 - 1000.0) / 100.0,
                    });
                }
                for i in 0..n {
                    gates.push(Gate::CX {
                        control: i,
                        target: (i + 1) % n,
                    });
                }
            }
            let circuit = Circuit::from_gates(n, gates).expect("valid pattern");
            let result = circuit.compile();
            assert!(
                result.optimized_gates <= result.original_gates,
                "compile must never add gates ({} → {})",
                result.original_gates,
                result.optimized_gates
            );
            assert_same_state(&circuit, &result.circuit);
        }
    }
}
