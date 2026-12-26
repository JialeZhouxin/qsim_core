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
//!   gates.
//! - v3: the pipeline runs the fusion pass below followed by
//!   `phase::phase_polynomial` (phase-polynomial rewriting: CX + Rz segments
//!   merge per-parity phases, emitted as `Matrix1`, never `Rz`); a stored 2q
//!   slot survives an overlapping new 2q gate when `commutes_2q_2q` says the
//!   two gates commute (more CX·CX cancellation).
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

mod commute;
mod phase;

use std::collections::HashMap;

use crate::{Complex, Gate, QscError, QscResult};
use commute::{M4, commutes_1q_2q, commutes_2q_2q};

/// Element-wise tolerance for matrix recognition and identity detection.
const EPS: f64 = commute::EPS;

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
    ///
    /// Pipeline: fusion pass first (1q-1q fusion, 2q cancellation, carry
    /// hopping), then phase-polynomial rewriting (merges per-parity Rz
    /// phases across CX layers). Fusion-first keeps R3 2q cancellation
    /// intact — a phase-first pipeline inserts `Matrix1` gates between 2q
    /// gates and blocks cancellation (measured; see
    /// `.trellis/tasks/08-11-compiler-v3/design.md`).
    pub fn compile(&self) -> CompileResult {
        let original_gates = self.gates.len();
        let mut compiler = Compiler::new();
        for gate in &self.gates {
            compiler.push(gate);
        }
        let gates = compiler.finish();
        let gates = phase::phase_polynomial(&gates, self.num_qubits);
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

/// Lossless identity of a standard 2q gate for the commutation cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct GateKey {
    kind: u8,
    q0: usize,
    q1: usize,
}

fn pair_key(a: usize, b: usize) -> (usize, usize) {
    if a <= b { (a, b) } else { (b, a) }
}

struct Compiler {
    /// Memoized `commutes_2q_2q` results for standard 2q gates, keyed by
    /// an ordered pair of full gate identities — repeated pair patterns
    /// (e.g. ladder layers) skip the 8×8 matrix check entirely. `Matrix2`
    /// gates (arbitrary matrices) bypass the cache.
    commute_cache: HashMap<(GateKey, GateKey), bool>,
    /// Per-qubit fused 1q carry, stored sparsely over qubits that hold one:
    /// verbatim gate, accumulated matrix, and whether more than one gate has
    /// been fused in. A carry hops over any 2q gate it commutes with.
    carry: HashMap<usize, (Gate, M4, bool)>,
    /// Active stored 2q gates for R3, stored sparsely over unordered qubit
    /// pairs `(min, max)` — no n² table, pair-index multiplication, or
    /// word-width masks.
    slot: HashMap<(usize, usize), Gate>,
    /// Active pairs in insertion (chronological) order — slots must be
    /// emitted in this order to preserve the original partial order of
    /// non-commuting 2q gates. Each occupied slot appears exactly once; a
    /// released pair is removed and a re-inserted pair moves to the back.
    slot_fifo: Vec<(usize, usize)>,
    out: Vec<Gate>,
}

impl Compiler {
    fn new() -> Self {
        Self {
            commute_cache: HashMap::new(),
            carry: HashMap::new(),
            slot: HashMap::new(),
            slot_fifo: Vec::new(),
            out: Vec::new(),
        }
    }

    /// Emit (and clear) the fused 1q carry on `q`.
    fn flush_carry(&mut self, q: usize) {
        let Some((gate, m, fused)) = self.carry.remove(&q) else {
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

    /// Remove the FIFO entry at `index` and emit its stored slot, if any.
    fn flush_pair_at(&mut self, index: usize) {
        let pair = self.slot_fifo.remove(index);
        if let Some(gate) = self.slot.remove(&pair) {
            self.out.push(gate);
        }
    }

    /// Emit every stored slot touching `q`, in chronological (FIFO) order.
    fn flush_slots_touching(&mut self, q: usize) {
        let mut index = 0;
        while index < self.slot_fifo.len() {
            let (a, b) = self.slot_fifo[index];
            if a == q || b == q {
                self.flush_pair_at(index);
            } else {
                index += 1;
            }
        }
    }

    /// `commutes_2q_2q` with memoization for standard gates.
    fn commutes_cached(&mut self, a: &Gate, b: &Gate) -> bool {
        if matches!(a, Gate::Matrix2 { .. }) || matches!(b, Gate::Matrix2 { .. }) {
            return commutes_2q_2q(a, b);
        }
        let (Some(ka), Some(kb)) = (gate_cache_key(a), gate_cache_key(b)) else {
            return commutes_2q_2q(a, b);
        };
        let key = if ka <= kb { (ka, kb) } else { (kb, ka) };
        if let Some(&hit) = self.commute_cache.get(&key) {
            return hit;
        }
        let result = commutes_2q_2q(a, b);
        self.commute_cache.insert(key, result);
        result
    }

    /// Emit stored slots touching `q` that do not commute with `new_gate`,
    /// in chronological (FIFO) order. The same-pair slot always flushes
    /// (the slot can only hold one gate).
    fn flush_slots_touching_noncommuting(
        &mut self,
        q: usize,
        new_gate: &Gate,
        new_pair: (usize, usize),
    ) {
        let mut index = 0;
        while index < self.slot_fifo.len() {
            let pair = self.slot_fifo[index];
            let (a, b) = pair;
            if a == q || b == q {
                if pair == new_pair {
                    self.flush_pair_at(index);
                    continue;
                }
                let stored = self.slot.get(&pair).cloned();
                if let Some(stored) = stored {
                    if !self.commutes_cached(&stored, new_gate) {
                        self.flush_pair_at(index);
                        continue;
                    }
                } else {
                    // Defensive: keep the FIFO free of empty entries.
                    self.slot_fifo.remove(index);
                    continue;
                }
            }
            index += 1;
        }
    }

    /// Emit every stored slot, in chronological order.
    fn flush_all_slots(&mut self) {
        let fifo = std::mem::take(&mut self.slot_fifo);
        for pair in fifo {
            if let Some(gate) = self.slot.remove(&pair) {
                self.out.push(gate);
            }
        }
        self.slot.clear();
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
        let flush_needed = match self.carry.get(&q) {
            Some((_, m, _)) => !commutes_1q_2q(m, gate, q),
            None => false,
        };
        if flush_needed {
            self.flush_qubit(q);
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
                if let Some((_, acc, fused)) = self.carry.get_mut(&target) {
                    *acc = mul(&m, acc);
                    *fused = true;
                } else {
                    self.carry.insert(target, (gate.clone(), m, false));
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
                let pair = pair_key(c, t);
                let cancels = self
                    .slot
                    .get(&pair)
                    .is_some_and(|stored| stored == gate && gate_is_self_inverse(gate));
                if cancels {
                    // R3: same pair, same gate, only commuting gates passed
                    // between (they hopped) → cancel. Custom matrices only
                    // cancel when their square is actually the identity.
                    self.slot.remove(&pair);
                    if let Some(index) = self.slot_fifo.iter().position(|&p| p == pair) {
                        self.slot_fifo.remove(index);
                    }
                } else {
                    // A new 2q gate invalidates every stored slot touching
                    // c or t UNLESS the stored gate commutes with it
                    // (v3: `commutes_2q_2q` keeps overlapping commuting
                    // slots alive → more CX·CX cancellation). A same-pair
                    // slot always flushes — the slot holds one gate.
                    self.flush_slots_touching_noncommuting(c, gate, pair);
                    self.flush_slots_touching_noncommuting(t, gate, pair);
                    self.slot.insert(pair, gate.clone());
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
        let mut qubits: Vec<usize> = self.carry.keys().copied().collect();
        qubits.sort_unstable();
        for q in qubits {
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

/// Lossless identity of a standard 2q gate for the commutation cache.
fn gate_cache_key(gate: &Gate) -> Option<GateKey> {
    let (kind, q0, q1) = match gate {
        Gate::CX { control, target } => (0, *control, *target),
        Gate::CY { control, target } => (1, *control, *target),
        Gate::CZ { control, target } => (2, *control, *target),
        Gate::Swap { a, b } => (3, *a, *b),
        _ => return None,
    };
    Some(GateKey { kind, q0, q1 })
}

/// Whether applying this 2q gate twice is the identity. Two equal gates are
/// not automatically self-inverse: a custom `Matrix2` is only cancelled when
/// its squared matrix is the identity within tolerance.
fn gate_is_self_inverse(gate: &Gate) -> bool {
    match gate {
        Gate::CX { .. } | Gate::CY { .. } | Gate::CZ { .. } | Gate::Swap { .. } => true,
        Gate::Matrix2 { matrix, .. } => {
            let squared = commute::mat4_mul(matrix, matrix);
            let one = Complex::new(1.0, 0.0);
            let zero = Complex::new(0.0, 0.0);
            let identity = [
                one, zero, zero, zero, //
                zero, one, zero, zero, //
                zero, zero, one, zero, //
                zero, zero, zero, one,
            ];
            (0..16).all(|i| approx(squared[i], identity[i]))
        }
        _ => false,
    }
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
        | Gate::Sx { target }
        | Gate::Sy { target }
        | Gate::I { target }
        | Gate::Rx { target, .. }
        | Gate::Ry { target, .. }
        | Gate::Rz { target, .. }
        | Gate::Matrix1 { target, .. } => ([*target, 0, 0], 1),
        Gate::CX { control, target }
        | Gate::CY { control, target }
        | Gate::CZ { control, target }
        | Gate::CH { control, target }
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
        Gate::CCZ {
            control_a,
            control_b,
            target,
        } => ([*control_a, *control_b, *target], 3),
    }
}

#[cfg(test)]
mod tests;
