//! Commutation algebra — single source of truth for gate commutation checks.
//!
//! Two checks, both exact matrix tests (no hand-derived rule tables, `EPS`
//! tolerance):
//! - `commutes_1q_2q`: a fused 1q carry on qubit `q` vs a 2q gate (existing
//!   R4 logic, moved here).
//! - `commutes_2q_2q`: two 2q gates. Disjoint pairs always commute; same
//!   pair is a 4×4 check; overlapping pairs embed both gates in the shared
//!   3-qubit space (8×8 check).

use crate::{Complex, Gate};

/// Element-wise tolerance for matrix recognition and identity detection.
pub(crate) const EPS: f64 = 1e-12;

/// Row-major 2×2 complex matrix.
pub(crate) type M4 = [Complex; 4];

/// Row-major 4×4 complex matrix.
pub(crate) type M16 = [Complex; 16];

const ID2: M4 = [
    Complex::new(1.0, 0.0),
    Complex::new(0.0, 0.0),
    Complex::new(0.0, 0.0),
    Complex::new(1.0, 0.0),
];

fn approx(a: Complex, b: Complex) -> bool {
    (a.re - b.re).abs() <= EPS && (a.im - b.im).abs() <= EPS
}

/// Row-major 4×4 product `a · b`.
pub(crate) fn mat4_mul(a: &M16, b: &M16) -> M16 {
    let mut out = [Complex::new(0.0, 0.0); 16];
    for i in 0..4 {
        for j in 0..4 {
            let mut re = 0.0;
            let mut im = 0.0;
            for k in 0..4 {
                let x = a[4 * i + k];
                let y = b[4 * k + j];
                re += x.re * y.re - x.im * y.im;
                im += x.re * y.im + x.im * y.re;
            }
            out[4 * i + j] = Complex::new(re, im);
        }
    }
    out
}

/// Kronecker product `a ⊗ b` (2×2 each → 4×4, |q0,q1⟩ basis ordering).
pub(crate) fn kron(a: &M4, b: &M4) -> M16 {
    let mut out = [Complex::new(0.0, 0.0); 16];
    for r0 in 0..2 {
        for r1 in 0..2 {
            for c0 in 0..2 {
                for c1 in 0..2 {
                    out[(2 * r0 + r1) * 4 + (2 * c0 + c1)] = a[2 * r0 + c0].mul(b[2 * r1 + c1]);
                }
            }
        }
    }
    out
}

/// Convert a `Matrix2` from the simulator's basis convention (local index
/// `q0 + 2*q1`: q0 is the low bit, matching `State::apply_matrix2`) to the
/// commutation basis used by `embed2`/`embed3` and the standard gate
/// matrices (local index `2*q0 + q1`: q0 is the high bit).
fn matrix2_to_commute_basis(m: &M16) -> M16 {
    const PERM: [usize; 4] = [0, 2, 1, 3];
    let mut out = [Complex::new(0.0, 0.0); 16];
    for r in 0..4 {
        for c in 0..4 {
            out[4 * r + c] = m[4 * PERM[r] + PERM[c]];
        }
    }
    out
}

/// 2q gate → row-major 4×4 matrix in the shared commutation basis
/// (`2*q0 + q1`, q0 high bit), matching `state.rs` gate semantics.
pub(crate) fn gate_matrix2(gate: &Gate) -> Option<M16> {
    let c = |re: f64, im: f64| Complex::new(re, im);
    Some(match gate {
        Gate::CX { .. } => [
            c(1.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(1.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(1.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(1.0, 0.0),
            c(0.0, 0.0),
        ],
        Gate::CY { .. } => [
            c(1.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(1.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, -1.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 1.0),
            c(0.0, 0.0),
        ],
        Gate::CZ { .. } => [
            c(1.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(1.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(1.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(-1.0, 0.0),
        ],
        Gate::Swap { .. } => [
            c(1.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(1.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(1.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(1.0, 0.0),
        ],
        Gate::Matrix2 { matrix, .. } => matrix2_to_commute_basis(matrix),
        _ => return None,
    })
}

/// Qubit pair a 2q gate acts on: `(q0, q1)`.
fn gate_pair(gate: &Gate) -> Option<(usize, usize)> {
    match gate {
        Gate::CX { control, target }
        | Gate::CY { control, target }
        | Gate::CZ { control, target }
        | Gate::Matrix2 {
            q0: control,
            q1: target,
            ..
        } => Some((*control, *target)),
        Gate::Swap { a, b } => Some((*a, *b)),
        _ => None,
    }
}

/// R4 commutation check: does the carry matrix on qubit `q` commute with the
/// 2q gate `b`? Exact 4×4 check `[G, B] ≈ 0`.
pub(crate) fn commutes_1q_2q(carry_m: &M4, b: &Gate, q: usize) -> bool {
    let Some(bm) = gate_matrix2(b) else {
        return false;
    };
    let Some((c, _t)) = gate_pair(b) else {
        return false;
    };
    let g: M16 = if c == q {
        kron(carry_m, &ID2)
    } else {
        kron(&ID2, carry_m)
    };
    let gb = mat4_mul(&g, &bm);
    let bg = mat4_mul(&bm, &g);
    (0..16).all(|i| approx(gb[i], bg[i]))
}

/// Do two 2q gates commute? Exact matrix check in the shared qubit space.
pub(crate) fn commutes_2q_2q(a: &Gate, b: &Gate) -> bool {
    let Some((a0, a1)) = gate_pair(a) else {
        return false;
    };
    let Some((b0, b1)) = gate_pair(b) else {
        return false;
    };
    let Some(ma) = gate_matrix2(a) else {
        return false;
    };
    let Some(mb) = gate_matrix2(b) else {
        return false;
    };
    // Disjoint pairs always commute (tensor product structure).
    if a0 != b0 && a0 != b1 && a1 != b0 && a1 != b1 {
        return true;
    }
    let mut qubits = [a0, a1, b0, b1];
    qubits.sort_unstable();
    let mut qubits = qubits.to_vec();
    qubits.dedup();
    match qubits.len() {
        2 => {
            let ga = embed2(&ma, a0, a1, qubits[0], qubits[1]);
            let gb = embed2(&mb, b0, b1, qubits[0], qubits[1]);
            commutes_4(&ga, &gb)
        }
        _ => {
            let ga = embed3(&ma, a0, a1, qubits[0], qubits[1], qubits[2]);
            let gb = embed3(&mb, b0, b1, qubits[0], qubits[1], qubits[2]);
            commutes_8(&ga, &gb)
        }
    }
}

/// `[A, B] ≈ 0` for 4×4 matrices, comparing column by column with early
/// exit (non-commuting gates — the common case — bail on the first
/// mismatch instead of materializing both products).
fn commutes_4(a: &M16, b: &M16) -> bool {
    for j in 0..4 {
        for i in 0..4 {
            let mut ab = Complex::new(0.0, 0.0);
            let mut ba = Complex::new(0.0, 0.0);
            for k in 0..4 {
                ab = ab.add(a[4 * i + k].mul(b[4 * k + j]));
                ba = ba.add(b[4 * i + k].mul(a[4 * k + j]));
            }
            if !approx(ab, ba) {
                return false;
            }
        }
    }
    true
}

/// `[A, B] ≈ 0` for 8×8 matrices, early exit as in `commutes_4`.
fn commutes_8(a: &[Complex; 64], b: &[Complex; 64]) -> bool {
    for j in 0..8 {
        for i in 0..8 {
            let mut ab = Complex::new(0.0, 0.0);
            let mut ba = Complex::new(0.0, 0.0);
            for k in 0..8 {
                ab = ab.add(a[8 * i + k].mul(b[8 * k + j]));
                ba = ba.add(b[8 * i + k].mul(a[8 * k + j]));
            }
            if !approx(ab, ba) {
                return false;
            }
        }
    }
    true
}

/// Local position of physical qubit `q` in the sorted union space.
fn local_position(union: &[usize], q: usize) -> usize {
    union
        .iter()
        .position(|&u| u == q)
        .expect("gate qubit is part of the union")
}

/// Embed a 2q gate matrix (acting on q0, q1) into the 2-qubit union space
/// (u0, u1) — identity on any bits between them. All bit positions are
/// local union positions (0..union length), never physical qubit numbers,
/// so wide circuits cannot overflow word-width shifts.
fn embed2(m: &M16, q0: usize, q1: usize, u0: usize, u1: usize) -> M16 {
    let union = [u0, u1];
    let p0 = local_position(&union, q0);
    let p1 = local_position(&union, q1);
    let mut out = [Complex::new(0.0, 0.0); 16];
    for r in 0..4 {
        let rg = (((r >> p0) & 1) << 1) | ((r >> p1) & 1);
        for c in 0..4 {
            let cg = (((c >> p0) & 1) << 1) | ((c >> p1) & 1);
            out[r * 4 + c] = m[rg * 4 + cg];
        }
    }
    out
}

/// Embed a 2q gate matrix (acting on q0, q1) into the 3-qubit union space
/// (u0, u1, u2) — identity on untouched qubits. Uses local union positions
/// only, so physical qubit indices above the platform word width work.
fn embed3(m: &M16, q0: usize, q1: usize, u0: usize, u1: usize, u2: usize) -> [Complex; 64] {
    let union = [u0, u1, u2];
    let p0 = local_position(&union, q0);
    let p1 = local_position(&union, q1);
    let gate_touched = (1usize << p0) | (1usize << p1);
    let mut out = [Complex::new(0.0, 0.0); 64];
    for r in 0..8 {
        for c in 0..8 {
            if (r & !gate_touched) != (c & !gate_touched) {
                continue; // identity on qubits the gate does not touch
            }
            let rg = (((r >> p0) & 1) << 1) | ((r >> p1) & 1);
            let cg = (((c >> p0) & 1) << 1) | ((c >> p1) & 1);
            out[r * 8 + c] = m[rg * 4 + cg];
        }
    }
    out
}
