//! Gate-fusion compiler.
//!
//! Reduces full statevector traversals by fusing gates that act on the same
//! qubit into single gates:
//! - R1: same-qubit 1q-1q products (`H·H` → identity, `Rz(θ1)·Rz(θ2)` → one gate)
//! - R2: diagonal phase chains collapse through the same product machinery
//! - R3: same-pair 2q cancellations (`CX·CX`, `CZ·CZ`, `Swap·Swap` → identity)
//!
//! The only commutation axiom used: gates on disjoint qubits commute (tensor
//! product structure). Any gate touching a qubit flushes that qubit's pending
//! state, so a 2q gate is a barrier for its two qubits. R3 applies only when
//! the two 2q gates are adjacent after R1/R2 flushing; commuting 1q gates
//! between them (R4-style) are out of scope for v1.
//!
//! Product policy: identity products (within `EPS`) are dropped; products
//! matching a global-phase-free standard gate (X/Y/Z/H/S/Sd/T/Td) are emitted
//! as that gate; everything else is emitted as `Matrix1` (phase-exact — the
//! simulator's `Rz` carries a symmetric phase and cannot represent a
//! `diag(1, e^{iφ})` product exactly). Single untouched gates are re-emitted
//! verbatim, so circuits with no fusion opportunity compile to identical
//! sequences.

use crate::{Complex, Gate, QscError, QscResult};

/// Element-wise tolerance for matrix recognition and identity detection.
const EPS: f64 = 1e-12;

/// Row-major 2×2 complex matrix.
type M4 = [Complex; 4];

#[derive(Debug, Clone, PartialEq)]
pub struct Circuit {
    num_qubits: usize,
    gates: Vec<Gate>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompileResult {
    pub circuit: Circuit,
    pub original_gates: usize,
    pub optimized_gates: usize,
}

impl Circuit {
    /// Empty circuit over `num_qubits`.
    pub fn new(num_qubits: usize) -> Self {
        Self {
            num_qubits,
            gates: Vec::new(),
        }
    }

    /// Construct from a gate sequence, validating every qubit index.
    pub fn from_gates(num_qubits: usize, gates: Vec<Gate>) -> QscResult<Self> {
        for gate in &gates {
            let (qs, n) = gate_qubits(gate);
            for q in &qs[..n] {
                if *q >= num_qubits {
                    return Err(QscError::invalid(format!(
                        "qubit index is out of range: {q}"
                    )));
                }
            }
        }
        Ok(Self { num_qubits, gates })
    }

    pub fn num_qubits(&self) -> usize {
        self.num_qubits
    }

    pub fn num_gates(&self) -> usize {
        self.gates.len()
    }

    pub fn gates(&self) -> &[Gate] {
        &self.gates
    }

    /// Compile (fuse) the circuit. Pure matrix math; cannot fail.
    pub fn compile(&self) -> CompileResult {
        let original_gates = self.gates.len();
        let mut compiler = Compiler::new(self.num_qubits);
        for gate in &self.gates {
            compiler.push(gate);
        }
        let gates = compiler.finish();
        CompileResult {
            circuit: Circuit {
                num_qubits: self.num_qubits,
                gates: gates.clone(),
            },
            original_gates,
            optimized_gates: gates.len(),
        }
    }
}

// ---------------------------------------------------------------------------
// Compiler pass
// ---------------------------------------------------------------------------

struct Compiler {
    num_qubits: usize,
    /// Per-qubit pending 1q state: verbatim gate, accumulated matrix, and
    /// whether more than one gate has been fused into the slot.
    pending1: Vec<Option<(Gate, M4, bool)>>,
    /// Per-unordered-pair pending 2q gate for R3, index = min*n + max.
    pending2: Vec<Option<Gate>>,
    out: Vec<Gate>,
}

impl Compiler {
    fn new(num_qubits: usize) -> Self {
        Self {
            num_qubits,
            pending1: vec![None; num_qubits],
            pending2: vec![None; num_qubits * num_qubits],
            out: Vec::new(),
        }
    }

    fn pair_index(&self, a: usize, b: usize) -> usize {
        let (lo, hi) = (a.min(b), a.max(b));
        lo * self.num_qubits + hi
    }

    /// Emit (and clear) the pending 1q gate on `q`.
    fn flush1(&mut self, q: usize) {
        let Some((gate, m, fused)) = self.pending1[q].take() else {
            return;
        };
        if fused {
            if let Some(emitted) = recognize(&m, q) {
                self.out.push(emitted);
            }
        } else {
            self.out.push(gate);
        }
    }

    /// Emit the pending 2q gate for a pair (and clear the slot).
    fn flush2(&mut self, a: usize, b: usize) {
        let pair = self.pair_index(a, b);
        if let Some(gate) = self.pending2[pair].take() {
            self.out.push(gate);
        }
    }

    /// Flush every 2q pair touching `q` (a 1q gate on `q` must come after
    /// any earlier 2q gate involving `q`, but must NOT flush `q`'s own 1q
    /// pending slot).
    fn flush_pairs(&mut self, q: usize) {
        for a in 0..self.num_qubits {
            self.flush2(a, q);
        }
    }

    /// Flush everything pending on `q`: the 1q slot plus every 2q pair
    /// touching `q`.
    fn touch(&mut self, q: usize) {
        self.flush1(q);
        self.flush_pairs(q);
    }

    fn push(&mut self, gate: &Gate) {
        let (qs, n) = gate_qubits(gate);
        match gate {
            Gate::X { .. }
            | Gate::Y { .. }
            | Gate::Z { .. }
            | Gate::H { .. }
            | Gate::S { .. }
            | Gate::Sd { .. }
            | Gate::T { .. }
            | Gate::Td { .. }
            | Gate::Rx { .. }
            | Gate::Ry { .. }
            | Gate::Rz { .. }
            | Gate::Matrix1 { .. } => {
                let target = qs[0];
                self.flush_pairs(target);
                let m = gate_matrix1(gate).expect("1q gate has a matrix");
                match self.pending1[target].take() {
                    None => self.pending1[target] = Some((gate.clone(), m, false)),
                    Some((_, acc, _)) => {
                        let acc = mul(&m, &acc);
                        self.pending1[target] = Some((gate.clone(), acc, true));
                    }
                }
            }
            Gate::CX { .. } | Gate::CY { .. } | Gate::CZ { .. } | Gate::Swap { .. } => {
                let (c, t) = (qs[0], qs[1]);
                let pair = self.pair_index(c, t);
                if self.pending2[pair].as_ref() == Some(gate) {
                    // R3: same pair, same gate, nothing between → cancel.
                    self.pending2[pair] = None;
                } else {
                    self.touch(c);
                    self.touch(t);
                    self.pending2[pair] = Some(gate.clone());
                }
            }
            _ => {
                // 3q gates and Matrix2 pass through; they flush every qubit
                // they touch (barrier).
                for q in &qs[..n] {
                    self.touch(*q);
                }
                self.out.push(gate.clone());
            }
        }
    }

    fn finish(mut self) -> Vec<Gate> {
        for q in 0..self.num_qubits {
            self.touch(q);
        }
        self.out
    }
}

// ---------------------------------------------------------------------------
// Matrix helpers
// ---------------------------------------------------------------------------

/// `a · b` — `a` applied after `b` (row-major 2×2).
fn mul(a: &M4, b: &M4) -> M4 {
    let c = |i: usize, j: usize| {
        Complex::new(
            a[2 * i].re * b[j].re - a[2 * i].im * b[j].im + a[2 * i + 1].re * b[2 + j].re
                - a[2 * i + 1].im * b[2 + j].im,
            a[2 * i].re * b[j].im
                + a[2 * i].im * b[j].re
                + a[2 * i + 1].re * b[2 + j].im
                + a[2 * i + 1].im * b[2 + j].re,
        )
    };
    [c(0, 0), c(0, 1), c(1, 0), c(1, 1)]
}

/// 1q gate → row-major matrix, matching `state.rs` gate semantics exactly
/// (notably `Rz(θ) = diag(e^{−iθ/2}, e^{iθ/2})`).
fn gate_matrix1(gate: &Gate) -> Option<M4> {
    const INV_SQRT_2: f64 = std::f64::consts::FRAC_1_SQRT_2;
    let c = |re: f64, im: f64| Complex::new(re, im);
    Some(match gate {
        Gate::X { .. } => [c(0.0, 0.0), c(1.0, 0.0), c(1.0, 0.0), c(0.0, 0.0)],
        Gate::Y { .. } => [c(0.0, 0.0), c(0.0, -1.0), c(0.0, 1.0), c(0.0, 0.0)],
        Gate::Z { .. } => [c(1.0, 0.0), c(0.0, 0.0), c(0.0, 0.0), c(-1.0, 0.0)],
        Gate::H { .. } => [
            c(INV_SQRT_2, 0.0),
            c(INV_SQRT_2, 0.0),
            c(INV_SQRT_2, 0.0),
            c(-INV_SQRT_2, 0.0),
        ],
        Gate::S { .. } => [c(1.0, 0.0), c(0.0, 0.0), c(0.0, 0.0), c(0.0, 1.0)],
        Gate::Sd { .. } => [c(1.0, 0.0), c(0.0, 0.0), c(0.0, 0.0), c(0.0, -1.0)],
        Gate::T { .. } => [
            c(1.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(INV_SQRT_2, INV_SQRT_2),
        ],
        Gate::Td { .. } => [
            c(1.0, 0.0),
            c(0.0, 0.0),
            c(0.0, 0.0),
            c(INV_SQRT_2, -INV_SQRT_2),
        ],
        Gate::Rx { theta, .. } => {
            let half = theta * 0.5;
            let (s, c_) = half.sin_cos();
            [c(c_, 0.0), c(0.0, -s), c(0.0, -s), c(c_, 0.0)]
        }
        Gate::Ry { theta, .. } => {
            let half = theta * 0.5;
            let (s, c_) = half.sin_cos();
            [c(c_, 0.0), c(-s, 0.0), c(s, 0.0), c(c_, 0.0)]
        }
        Gate::Rz { theta, .. } => {
            let half = theta * 0.5;
            let (s, c_) = half.sin_cos();
            [c(c_, -s), c(0.0, 0.0), c(0.0, 0.0), c(c_, s)]
        }
        Gate::Matrix1 { matrix, .. } => *matrix,
        _ => return None,
    })
}

fn approx(a: Complex, b: Complex) -> bool {
    (a.re - b.re).abs() <= EPS && (a.im - b.im).abs() <= EPS
}

/// Recognize a fused product as a standard gate (or drop identity).
/// Returns `None` for identity; `Some(gate)` otherwise (Matrix1 fallback is
/// phase-exact).
fn recognize(m: &M4, target: usize) -> Option<Gate> {
    // Identity (within EPS) → drop.
    if approx(m[0], Complex::new(1.0, 0.0))
        && approx(m[3], Complex::new(1.0, 0.0))
        && approx(m[1], Complex::new(0.0, 0.0))
        && approx(m[2], Complex::new(0.0, 0.0))
    {
        return None;
    }
    let candidates: [Gate; 8] = [
        Gate::X { target },
        Gate::Y { target },
        Gate::Z { target },
        Gate::H { target },
        Gate::S { target },
        Gate::Sd { target },
        Gate::T { target },
        Gate::Td { target },
    ];
    for gate in candidates {
        if let Some(gm) = gate_matrix1(&gate) {
            if (0..4).all(|i| approx(m[i], gm[i])) {
                return Some(gate);
            }
        }
    }
    Some(Gate::Matrix1 { target, matrix: *m })
}

/// Qubit indices a gate touches: `(array, count)`.
fn gate_qubits(gate: &Gate) -> ([usize; 3], usize) {
    match gate {
        Gate::X { target }
        | Gate::Y { target }
        | Gate::Z { target }
        | Gate::H { target }
        | Gate::S { target }
        | Gate::Sd { target }
        | Gate::T { target }
        | Gate::Td { target }
        | Gate::Rx { target, .. }
        | Gate::Ry { target, .. }
        | Gate::Rz { target, .. }
        | Gate::Matrix1 { target, .. } => ([*target, 0, 0], 1),
        Gate::CX { control, target }
        | Gate::CY { control, target }
        | Gate::CZ { control, target }
        | Gate::Matrix2 {
            q0: control,
            q1: target,
            ..
        } => ([*control, *target, 0], 2),
        Gate::Swap { a, b } => ([*a, *b, 0], 2),
        Gate::CCX {
            control_a,
            control_b,
            target,
        } => ([*control_a, *control_b, *target], 3),
        Gate::CSWAP { control, a, b } => ([*control, *a, *b], 3),
    }
}

#[cfg(test)]
mod tests;
