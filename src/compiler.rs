//! Gate-fusion compiler.
//!
//! Reduces full statevector traversals by fusing gates that act on the same
//! qubit into single gates:
//! - R1: same-qubit 1q-1q products (`H·H` → identity, `Rz(θ1)·Rz(θ2)` → one gate)
//! - R2: diagonal phase chains collapse through the same product machinery
//! - R3: same-pair 2q cancellations (`CX·CX`, `CZ·CZ`, `Swap·Swap` → identity)
//! - R4: commutation pushing — a pending fused 1q gate hops over any 2q gate
//!   it commutes with (exact 4×4 matrix check), so 1q gates collect and fuse
//!   across 2q layers; R3 cancellation applies across hopped (commuting)
//!   gates. No gate rewrites: `Rz` on a CX target does not commute and does
//!   not hop (phase-polynomial rewriting is v3).
//!
//! Gates on disjoint qubits commute (tensor product structure) — 1q gates on
//! different qubits never interact. A fused 1q carry hops over a 2q gate
//! touching its qubit iff `[G, B] = 0` (matrix check, `EPS` tolerance); a
//! non-commuting carry is flushed (pair slots first, in insertion order, then
//! the carry). 3q gates are hard barriers.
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

/// Row-major 4×4 complex matrix.
type M16 = [Complex; 16];

const ID2: M4 = [
    Complex::new(1.0, 0.0),
    Complex::new(0.0, 0.0),
    Complex::new(0.0, 0.0),
    Complex::new(1.0, 0.0),
];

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
    /// Per-qubit fused 1q carry: verbatim gate, accumulated matrix, and
    /// whether more than one gate has been fused in. A carry hops over any
    /// 2q gate it commutes with.
    carry: Vec<Option<(Gate, M4, bool)>>,
    /// Per-unordered-pair stored 2q gate for R3, index = min*n + max.
    slot: Vec<Option<Gate>>,
    /// Pair indices in insertion (chronological) order — slots must be
    /// emitted in this order to preserve the original partial order of
    /// non-commuting 2q gates.
    slot_fifo: Vec<usize>,
    out: Vec<Gate>,
}

impl Compiler {
    fn new(num_qubits: usize) -> Self {
        Self {
            num_qubits,
            carry: vec![None; num_qubits],
            slot: vec![None; num_qubits * num_qubits],
            slot_fifo: Vec::new(),
            out: Vec::new(),
        }
    }

    fn pair_index(&self, a: usize, b: usize) -> usize {
        let (lo, hi) = (a.min(b), a.max(b));
        lo * self.num_qubits + hi
    }

    fn pair_qubits(&self, pair: usize) -> (usize, usize) {
        (pair / self.num_qubits, pair % self.num_qubits)
    }

    /// Emit (and clear) the fused 1q carry on `q`.
    fn flush_carry(&mut self, q: usize) {
        let Some((gate, m, fused)) = self.carry[q].take() else {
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

    /// Emit (and clear) the stored 2q gate for a pair index.
    fn flush_slot(&mut self, pair: usize) {
        if let Some(gate) = self.slot[pair].take() {
            self.out.push(gate);
        }
    }

    /// Emit every stored slot touching `q`, in chronological (FIFO) order.
    fn flush_slots_touching(&mut self, q: usize) {
        let fifo: Vec<usize> = self.slot_fifo.clone();
        for pair in fifo {
            let (a, b) = self.pair_qubits(pair);
            if a == q || b == q {
                self.flush_slot(pair);
            }
        }
    }

    /// Emit every stored slot, in chronological order.
    fn flush_all_slots(&mut self) {
        let fifo: Vec<usize> = self.slot_fifo.clone();
        for pair in fifo {
            self.flush_slot(pair);
        }
    }

    /// Flush everything on `q`: stored slots touching `q` (older, FIFO
    /// order), then the carry (newer — a carry only survives past gates it
    /// commuted with, so slots are always older than the carry).
    fn flush_qubit(&mut self, q: usize) {
        self.flush_slots_touching(q);
        self.flush_carry(q);
    }

    /// R4 hop-or-flush: a carry on `q` that commutes with `gate` hops (stays
    /// pending, logically after `gate`); a non-commuting carry is flushed.
    fn hop_or_flush(&mut self, q: usize, gate: &Gate) {
        if let Some((_, m, _)) = &self.carry[q] {
            if !commutes(m, gate, q) {
                self.flush_qubit(q);
            }
        }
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
                // 1q gates never flush anything (R4): they fuse into the
                // carry and hop over commuting 2q gates later.
                let target = qs[0];
                let m = gate_matrix1(gate).expect("1q gate has a matrix");
                match self.carry[target].take() {
                    None => self.carry[target] = Some((gate.clone(), m, false)),
                    Some((_, acc, _)) => {
                        let acc = mul(&m, &acc);
                        self.carry[target] = Some((gate.clone(), acc, true));
                    }
                }
            }
            Gate::CX { .. }
            | Gate::CY { .. }
            | Gate::CZ { .. }
            | Gate::Swap { .. }
            | Gate::Matrix2 { .. } => {
                let (c, t) = (qs[0], qs[1]);
                // R4: hops first (commuting carries stay pending), then
                // non-commuting carries flush (slots first, then carry).
                self.hop_or_flush(c, gate);
                self.hop_or_flush(t, gate);
                let pair = self.pair_index(c, t);
                if self.slot[pair].as_ref() == Some(gate) {
                    // R3: same pair, same gate, only commuting gates passed
                    // between (they hopped) → cancel.
                    self.slot[pair] = None;
                } else {
                    // A new 2q gate invalidates every stored slot touching
                    // c or t: those 2q gates are older, and a 2q gate on an
                    // overlapping pair need not commute with this one. (2q-2q
                    // commutation awareness is beyond R4's 1q-hop scope.)
                    self.flush_slots_touching(c);
                    self.flush_slots_touching(t);
                    self.slot[pair] = Some(gate.clone());
                    self.slot_fifo.push(pair);
                }
            }
            _ => {
                // 3q gates are hard barriers: flush every stored slot (FIFO
                // order preserves the original partial order), then the
                // carries of the involved qubits, then pass through.
                self.flush_all_slots();
                for q in &qs[..n] {
                    self.flush_carry(*q);
                }
                self.out.push(gate.clone());
            }
        }
    }

    fn finish(mut self) -> Vec<Gate> {
        self.flush_all_slots();
        for q in 0..self.num_qubits {
            self.flush_carry(q);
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

/// Row-major 4×4 product `a · b`.
fn mat4_mul(a: &M16, b: &M16) -> M16 {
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
fn kron(a: &M4, b: &M4) -> M16 {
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

/// 2q gate → row-major 4×4 matrix in its own |q0,q1⟩ basis, matching
/// `state.rs` semantics.
fn gate_matrix2(gate: &Gate) -> Option<M16> {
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
        Gate::Matrix2 { matrix, .. } => *matrix,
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

/// R4 commutation check: does the carry matrix on qubit `q` commute with the
/// 2q gate `b`? Exact 4×4 check `[G, B] ≈ 0` — the single source of truth,
/// no hand-derived rule tables.
fn commutes(carry_m: &M4, b: &Gate, q: usize) -> bool {
    let Some(bm) = gate_matrix2(b) else {
        return false;
    };
    let (qs, _) = gate_qubits(b);
    let g: M16 = if qs[0] == q {
        kron(carry_m, &ID2)
    } else {
        kron(&ID2, carry_m)
    };
    let gb = mat4_mul(&g, &bm);
    let bg = mat4_mul(&bm, &g);
    (0..16).all(|i| approx(gb[i], bg[i]))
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
