//! Phase-polynomial pass (v3.1 scope: CX + Rz(θ) + identity; everything else
//! is a hard barrier).
//!
//! Within a maximal CX/Rz segment, every qubit holds a linear form (parity
//! mask) of the segment's input bits. Each `Rz(θ)` on qubit q contributes
//! `θ` to the phase of q's current form and a global factor `e^{-iθ/2}` (the
//! simulator's symmetric-phase convention). Phases on the same form merge.
//!
//! Rewriting: `Rz(θ)` on a form `m` equals a single-qubit diagonal
//! `diag(1, e^{iθ})` applied at any point where some qubit's value equals
//! `m`. Emitted gates are `Matrix1` (never `Rz` — the symmetric-phase
//! constraint makes `Rz` unable to represent `diag(1, e^{iφ})` exactly).
//! The global factor is absorbed into the first emitted matrix.
//!
//! The CX network is re-emitted verbatim in original order (the segment's
//! net effect is a fixed permutation; phases ride along on forms). The pass
//! never grows gate count: every emitted gate replaces at least one Rz.

use std::collections::HashMap;

use crate::{Complex, Gate};

/// True when the gate participates in the phase polynomial.
fn in_scope(gate: &Gate) -> bool {
    matches!(gate, Gate::CX { .. } | Gate::Rz { .. })
}

/// Phase-polynomial rewrite over `gates` (num_qubits for parity tracking).
pub(crate) fn phase_polynomial(gates: &[Gate], num_qubits: usize) -> Vec<Gate> {
    // Parity masks are `usize` bits, one per qubit. Wide circuits cannot be
    // represented that way (shifting by >= usize::BITS overflows), so leave
    // them untouched — the pass is an optimization only and must never change
    // semantics or panic.
    if num_qubits > usize::BITS as usize {
        return gates.to_vec();
    }
    let mut out = Vec::with_capacity(gates.len());
    let mut seg = Segment::new(num_qubits);
    for gate in gates {
        if in_scope(gate) {
            seg.push(gate, &mut out);
        } else {
            seg.flush(&mut out);
            out.push(gate.clone());
        }
    }
    seg.flush(&mut out);
    out
}

struct Segment {
    /// Linear form (XOR mask over segment input bits) held by each qubit.
    parity: Vec<usize>,
    /// Accumulated phase per form mask.
    phases: HashMap<usize, f64>,
    /// Global phase exponent `G` (`e^{iG}`), from the symmetric Rz factors.
    global: f64,
    /// Index of the last diagonal gate emitted in this segment (for folding G).
    last_emitted: Option<usize>,
    /// Exact accumulated theta of the last emitted gate (single-class Rz).
    last_theta: Option<f64>,
    /// Total diagonal gates emitted in this segment.
    emitted_total: usize,
}

impl Segment {
    fn new(num_qubits: usize) -> Self {
        Self {
            parity: (0..num_qubits).map(|q| 1usize << q).collect(),
            phases: HashMap::new(),
            global: 0.0,
            last_emitted: None,
            last_theta: None,
            emitted_total: 0,
        }
    }

    fn push(&mut self, gate: &Gate, out: &mut Vec<Gate>) {
        match gate {
            Gate::Rz { target, theta } => {
                if *theta == 0.0 {
                    return; // identity: no phase, no global factor
                }
                let m = self.parity[*target];
                *self.phases.entry(m).or_insert(0.0) += theta;
                self.global -= 0.5 * theta;
            }
            Gate::CX { control, target } => {
                // The target's current form is about to change: emit any
                // pending phase on it now (the value is still realized).
                let m_t = self.parity[*target];
                if let Some(&theta) = self.phases.get(&m_t) {
                    if theta != 0.0 && m_t != 0 {
                        self.emit(out, *target, theta);
                    }
                    // Form-0 phases are purely global (constant value) —
                    // already folded into `global`; drop the entry either way.
                    self.phases.remove(&m_t);
                }
                self.parity[*target] ^= self.parity[*control];
                out.push(gate.clone());
            }
            _ => unreachable!("scope checked by caller"),
        }
    }

    /// Emit the merged diagonal for form `mask` on qubit `q`.
    fn emit(&mut self, out: &mut Vec<Gate>, q: usize, theta: f64) {
        let (s, c) = theta.sin_cos();
        let m = [
            Complex::new(1.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(c, s),
        ];
        self.last_emitted = Some(out.len());
        self.last_theta = Some(theta);
        self.emitted_total += 1;
        out.push(Gate::Matrix1 {
            target: q,
            matrix: m,
        });
    }

    /// Emit all remaining phases (forms still realized at segment end),
    /// then fold the segment-global phase into the last emitted gate (or a
    /// standalone global-phase gate when nothing else was emitted).
    fn flush(&mut self, out: &mut Vec<Gate>) {
        let mut masks: Vec<usize> = self
            .phases
            .iter()
            .filter(|(_, theta)| **theta != 0.0)
            .map(|(&m, _)| m)
            .collect();
        masks.sort_by_key(|&m| self.lowest_qubit(m));
        for mask in masks {
            let theta = self.phases[&mask];
            if mask == 0 {
                // Constant form: relative phase is trivial; only the global
                // factor remains, folded in below.
                continue;
            }
            let q = self.lowest_qubit(mask);
            self.emit(out, q, theta);
        }
        self.phases.clear();
        if self.global != 0.0 {
            let (gs, gc) = self.global.sin_cos();
            let g = Complex::new(gc, gs);
            if let Some(last) = self.last_emitted {
                // Fold e^{iG} into the last emitted diagonal gate.
                let Gate::Matrix1 { matrix, .. } = &mut out[last] else {
                    unreachable!("emitted gates are Matrix1");
                };
                matrix[0] = g.mul(matrix[0]);
                matrix[3] = g.mul(matrix[3]);
            } else if let Some(q) = self.parity.iter().position(|_| true) {
                // Standalone global phase e^{iG}·I on any qubit.
                out.push(Gate::Matrix1 {
                    target: q,
                    matrix: [g, Complex::new(0.0, 0.0), Complex::new(0.0, 0.0), g],
                });
            }
        }
        // A segment whose phases reduce to a single class (with no
        // constant-form contributions) emits one gate whose folded matrix is
        // exactly `diag(e^{-iθ/2}, e^{iθ/2})` — a genuine Rz. Emit `Rz` with
        // the exact accumulated theta (verbatim for single-Rz segments).
        // Multi-class products with residual global phase stay `Matrix1`
        // (spec: symmetric-phase constraint).
        if self.emitted_total == 1 {
            if let Some(last) = self.last_emitted {
                let Gate::Matrix1 { target, matrix } = &out[last] else {
                    unreachable!("emitted gates are Matrix1");
                };
                let unit = |z: Complex| (z.re * z.re + z.im * z.im - 1.0).abs() <= 1e-9;
                let symmetric = unit(matrix[0])
                    && unit(matrix[3])
                    && (matrix[0].re - matrix[3].re).abs() <= 1e-9
                    && (matrix[0].im + matrix[3].im).abs() <= 1e-9;
                if symmetric {
                    out[last] = Gate::Rz {
                        target: *target,
                        theta: self.last_theta.expect("theta recorded"),
                    };
                }
            }
        }
        for (q, p) in self.parity.iter_mut().enumerate() {
            *p = 1usize << q;
        }
        self.global = 0.0;
        self.last_emitted = None;
        self.last_theta = None;
        self.emitted_total = 0;
    }

    /// Lowest-index qubit currently realizing `mask`.
    fn lowest_qubit(&self, mask: usize) -> usize {
        self.parity
            .iter()
            .position(|&p| p == mask)
            .expect("form is realized by construction")
    }
}
