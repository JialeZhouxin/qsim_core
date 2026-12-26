//! Clifford (stabilizer) simulator — a deep module with minimal coupling
//! to the statevector simulator.
//!
//! Implements the Aaronson–Gottesman tableau algorithm exactly as in
//! "Improved Simulation of Stabilizer Circuits" (quant-ph/0406196):
//! 2n+1 rows of (x, z) bit pairs (01 = X, 11 = Y, 10 = Z) plus a single
//! phase bit r (0 = +, 1 = −) per row; the i factors of Pauli products
//! are tracked by the `rowsum` helper's g-function.
//!
//! Limits: n ≤ 64 (each row is a u64 bitset). No RNG in the core —
//! random measurement outcomes follow the same caller-provided `u ∈ [0,1)`
//! convention as `State::collapse_qubit`.

use crate::error::{QscError, QscResult};
use crate::gate::Gate;

/// The 10 Clifford gates supported by the simulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliffordGate {
    X(usize),
    Y(usize),
    Z(usize),
    H(usize),
    S(usize),
    Sd(usize),
    CX(usize, usize),
    CY(usize, usize),
    CZ(usize, usize),
    Swap(usize, usize),
}

impl TryFrom<&Gate> for CliffordGate {
    type Error = QscError;

    fn try_from(gate: &Gate) -> Result<Self, Self::Error> {
        use CliffordGate as C;
        let non_clifford = || {
            QscError::invalid(format!(
                "gate {gate:?} is not in the Clifford gate set (X/Y/Z/H/S/Sd/CX/CY/CZ/Swap)"
            ))
        };
        Ok(match gate {
            Gate::X { target } => C::X(*target),
            Gate::Y { target } => C::Y(*target),
            Gate::Z { target } => C::Z(*target),
            Gate::H { target } => C::H(*target),
            Gate::S { target } => C::S(*target),
            Gate::Sd { target } => C::Sd(*target),
            Gate::CX { control, target } => C::CX(*control, *target),
            Gate::CY { control, target } => C::CY(*control, *target),
            Gate::CZ { control, target } => C::CZ(*control, *target),
            Gate::Swap { a, b } => C::Swap(*a, *b),
            _ => return Err(non_clifford()),
        })
    }
}

/// Stabilizer-state simulator over n ≤ 64 qubits.
///
/// Memory is O(n²) bits (2n+1 rows of two u64 bitsets); each gate is O(n)
/// bit operations; each measurement is O(n²) (O(n) when deterministic).
#[derive(Debug, Clone)]
pub struct CliffordSimulator {
    n: usize,
    /// x bits per row (row = destabilizer i for i < n, stabilizer i−n for
    /// n ≤ i < 2n, scratch row 2n for deterministic measurements).
    x: Vec<u64>,
    /// z bits per row.
    z: Vec<u64>,
    /// Phase bits: 0 = +1, 1 = −1.
    r: Vec<u8>,
}

impl CliffordSimulator {
    /// Create a simulator for `num_qubits` in the |0...0⟩ state.
    pub fn new(num_qubits: usize) -> QscResult<Self> {
        if num_qubits == 0 || num_qubits > 64 {
            return Err(QscError::invalid(format!(
                "clifford simulator supports 1..=64 qubits, got {num_qubits}"
            )));
        }
        let n = num_qubits;
        let rows = 2 * n + 1;
        let mut x = vec![0u64; rows];
        let mut z = vec![0u64; rows];
        // Destabilizer row i = X_i; stabilizer row n+i = Z_i.
        for i in 0..n {
            x[i] = 1 << i;
            z[n + i] = 1 << i;
        }
        Ok(Self {
            n,
            x,
            z,
            r: vec![0; rows],
        })
    }

    /// Number of qubits.
    pub fn num_qubits(&self) -> usize {
        self.n
    }

    fn check_qubit(&self, q: usize) -> QscResult<()> {
        if q >= self.n {
            return Err(QscError::invalid(format!(
                "qubit {q} out of range for {}-qubit clifford simulator",
                self.n
            )));
        }
        Ok(())
    }

    /// Validate both arguments of a controlled two-qubit gate before any part
    /// of its decomposition mutates the tableau.
    fn check_distinct_qubits(&self, a: usize, b: usize, name: &str) -> QscResult<()> {
        self.check_qubit(a)?;
        self.check_qubit(b)?;
        if a == b {
            return Err(QscError::invalid(format!(
                "{name} control and target must differ"
            )));
        }
        Ok(())
    }

    /// Apply a Clifford gate.
    pub fn apply(&mut self, gate: &CliffordGate) -> QscResult<()> {
        use CliffordGate as C;
        match *gate {
            C::X(q) => {
                self.check_qubit(q)?;
                for i in 0..2 * self.n {
                    if (self.z[i] >> q) & 1 == 1 {
                        self.r[i] ^= 1;
                    }
                }
            }
            C::Y(q) => {
                self.check_qubit(q)?;
                for i in 0..2 * self.n {
                    if ((self.x[i] ^ self.z[i]) >> q) & 1 == 1 {
                        self.r[i] ^= 1;
                    }
                }
            }
            C::Z(q) => {
                self.check_qubit(q)?;
                for i in 0..2 * self.n {
                    if (self.x[i] >> q) & 1 == 1 {
                        self.r[i] ^= 1;
                    }
                }
            }
            C::H(q) => {
                self.check_qubit(q)?;
                let m = 1 << q;
                for i in 0..2 * self.n {
                    if (self.x[i] & self.z[i] & m) != 0 {
                        self.r[i] ^= 1;
                    }
                    let (xi, zi) = ((self.x[i] >> q) & 1, (self.z[i] >> q) & 1);
                    self.x[i] ^= (xi ^ zi) << q;
                    self.z[i] ^= (xi ^ zi) << q;
                }
            }
            C::S(q) => {
                self.check_qubit(q)?;
                let m = 1 << q;
                for i in 0..2 * self.n {
                    if (self.x[i] & self.z[i] & m) != 0 {
                        self.r[i] ^= 1;
                    }
                    self.z[i] ^= self.x[i] & m;
                }
            }
            C::Sd(q) => {
                self.check_qubit(q)?;
                let m = 1 << q;
                for i in 0..2 * self.n {
                    if (self.x[i] & !self.z[i] & m) != 0 {
                        self.r[i] ^= 1;
                    }
                    self.z[i] ^= self.x[i] & m;
                }
            }
            C::CX(a, b) => {
                self.check_distinct_qubits(a, b, "CX")?;
                let (ma, mb) = (1 << a, 1 << b);
                for i in 0..2 * self.n {
                    if (self.x[i] & ma) != 0
                        && (self.z[i] & mb) != 0
                        && (((self.x[i] >> b) ^ (self.z[i] >> a)) & 1) == 0
                    {
                        self.r[i] ^= 1;
                    }
                    self.x[i] ^= (self.x[i] & ma) >> a << b;
                    self.z[i] ^= (self.z[i] & mb) >> b << a;
                }
            }
            C::CZ(a, b) => {
                // Validate all parameters before the decomposition starts:
                // H(b) must not run if the gate will be rejected.
                self.check_distinct_qubits(a, b, "CZ")?;
                // CZ = H_b · CX(a,b) · H_b
                self.apply(&C::H(b))?;
                self.apply(&C::CX(a, b))?;
                self.apply(&C::H(b))?;
            }
            C::CY(a, b) => {
                // Validate all parameters before the decomposition starts:
                // Sd(b) must not run if the gate will be rejected.
                self.check_distinct_qubits(a, b, "CY")?;
                // CY = (I⊗S)·CX·(I⊗S†), since S†·X·S = −Y:
                // Sd(b), CX(a,b), S(b) applied in that order.
                self.apply(&C::Sd(b))?;
                self.apply(&C::CX(a, b))?;
                self.apply(&C::S(b))?;
            }
            C::Swap(a, b) => {
                self.check_qubit(a)?;
                self.check_qubit(b)?;
                if a == b {
                    return Err(QscError::invalid("swap qubits must differ"));
                }
                for i in 0..2 * self.n {
                    let (xa, xb) = ((self.x[i] >> a) & 1, (self.x[i] >> b) & 1);
                    let (za, zb) = ((self.z[i] >> a) & 1, (self.z[i] >> b) & 1);
                    self.x[i] ^= (xa ^ xb) << a | (xa ^ xb) << b;
                    self.z[i] ^= (za ^ zb) << a | (za ^ zb) << b;
                }
            }
        }
        Ok(())
    }

    /// Rowsum(h, i): set generator h := h + i (Pauli product), tracking
    /// the i-exponent via the g-function (AG04 §3.2).
    fn rowsum(&mut self, h: usize, i: usize) {
        let mut gsum: i32 = 0;
        for j in 0..self.n {
            let (x1, z1) = ((self.x[i] >> j) & 1, (self.z[i] >> j) & 1);
            let (x2, z2) = ((self.x[h] >> j) & 1, (self.z[h] >> j) & 1);
            let (x1, z1, x2, z2) = (x1 as i32, z1 as i32, x2 as i32, z2 as i32);
            let g = match (x1, z1) {
                (0, 0) => 0,
                (1, 1) => z2 - x2,
                (1, 0) => z2 * (2 * x2 - 1),
                (0, 1) => x2 * (1 - 2 * z2),
                _ => unreachable!(),
            };
            gsum += g;
        }
        let s = 2 * self.r[h] as i32 + 2 * self.r[i] as i32 + gsum;
        self.r[h] = if s.rem_euclid(4) == 0 { 0 } else { 1 };
        self.x[h] ^= self.x[i];
        self.z[h] ^= self.z[i];
    }

    /// Measure qubit in the standard basis (AG04 §3.2, Cases I/II).
    /// Returns (outcome, probability). Random outcomes (probability 1/2)
    /// are resolved by the caller-provided `u`: 0 for u < 0.5, else 1.
    pub fn measure(&mut self, qubit: usize, u: f64) -> QscResult<(u8, f64)> {
        self.check_qubit(qubit)?;
        let n = self.n;
        let m = 1 << qubit;
        let p = (n..2 * n).find(|&p| (self.x[p] & m) != 0);
        match p {
            Some(p) => {
                // Case I: random outcome. Eliminate x_ia in every other row.
                for i in 0..2 * n {
                    if i != p && (self.x[i] & m) != 0 {
                        self.rowsum(i, p);
                    }
                }
                // Destabilizer slot p−n inherits the old stabilizer row p;
                // row p becomes ±Z_a. The pair (p−n, p) keeps inner
                // product 1 because the old row p had x_a = 1.
                self.x[p - n] = self.x[p];
                self.z[p - n] = self.z[p];
                self.r[p - n] = self.r[p];
                self.x[p] = 0;
                self.z[p] = m;
                self.r[p] = if u < 0.5 { 0 } else { 1 };
                Ok((self.r[p], 0.5))
            }
            None => {
                // Case II: deterministic. Reconstruct Z_a in the
                // stabilizer basis using the scratch row 2n.
                let s = 2 * n;
                self.x[s] = 0;
                self.z[s] = 0;
                self.r[s] = 0;
                for i in 0..n {
                    if (self.x[i] & m) != 0 {
                        self.rowsum(s, i + n);
                    }
                }
                Ok((self.r[s], 1.0))
            }
        }
    }

    /// Full 2^n-element probability distribution. Only feasible for small
    /// n (guarded at 20 qubits — beyond that use `sample`).
    pub fn probabilities(&self) -> QscResult<Vec<f64>> {
        if self.n > 20 {
            return Err(QscError::invalid(format!(
                "probabilities() supports up to 20 qubits, got {}; use sample()",
                self.n
            )));
        }
        let mut out = vec![0.0; 1 << self.n];
        for x in 0..(1u64 << self.n) {
            let mut t = self.clone();
            let mut prob = 1.0;
            let mut ok = true;
            for a in 0..self.n {
                let want = (x >> a) & 1;
                let (o, pa) = t.measure(a, if want == 0 { 0.0 } else { 1.0 })?;
                if o as u64 != want {
                    ok = false;
                    break;
                }
                prob *= pa;
            }
            if ok {
                out[x as usize] = prob;
            }
        }
        Ok(out)
    }

    /// Measure all n qubits (q0 = LSB), returning the bitstring and its
    /// probability. Each random bit resolves against its own caller-supplied
    /// `us[a]` (must have at least `n` entries) — pass fresh values for an
    /// unbiased sample, or repeat values for a reproducible one.
    pub fn sample(&mut self, us: &[f64]) -> QscResult<(u64, f64)> {
        if us.len() < self.n {
            return Err(QscError::invalid(format!(
                "sample() needs one u per qubit ({}), got {}",
                self.n,
                us.len()
            )));
        }
        let mut t = self.clone();
        let mut out = 0u64;
        let mut prob = 1.0;
        for a in 0..self.n {
            let (o, pa) = t.measure(a, us[a])?;
            out |= (o as u64) << a;
            prob *= pa;
        }
        Ok((out, prob))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::State;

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

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    fn ref_gate(g: &CliffordGate) -> Gate {
        match *g {
            CliffordGate::X(q) => Gate::X { target: q },
            CliffordGate::Y(q) => Gate::Y { target: q },
            CliffordGate::Z(q) => Gate::Z { target: q },
            CliffordGate::H(q) => Gate::H { target: q },
            CliffordGate::S(q) => Gate::S { target: q },
            CliffordGate::Sd(q) => Gate::Sd { target: q },
            CliffordGate::CX(a, b) => Gate::CX {
                control: a,
                target: b,
            },
            CliffordGate::CY(a, b) => Gate::CY {
                control: a,
                target: b,
            },
            CliffordGate::CZ(a, b) => Gate::CZ {
                control: a,
                target: b,
            },
            CliffordGate::Swap(a, b) => Gate::Swap { a, b },
        }
    }

    fn random_circuit(lcg: &mut Lcg, n: usize, depth: usize) -> Vec<CliffordGate> {
        let mut out = Vec::new();
        let mut guard = 0;
        while out.len() < depth && guard < depth * 4 {
            guard += 1;
            if lcg.below(3) < 2 {
                let q = lcg.below(n);
                out.push(match lcg.below(7) {
                    0 => CliffordGate::X(q),
                    1 => CliffordGate::Y(q),
                    2 => CliffordGate::Z(q),
                    3 => CliffordGate::H(q),
                    4 => CliffordGate::S(q),
                    5 => CliffordGate::Sd(q),
                    _ => CliffordGate::H(q),
                });
            } else {
                let a = lcg.below(n);
                let b = lcg.below(n);
                if a == b {
                    continue;
                }
                out.push(match lcg.below(4) {
                    0 => CliffordGate::CX(a, b),
                    1 => CliffordGate::CZ(a, b),
                    2 => CliffordGate::CY(a, b),
                    _ => CliffordGate::Swap(a, b),
                });
            }
        }
        out
    }

    /// AG04 canonical-form invariant: row i (destabilizer) has symplectic
    /// inner product 1 with row n+i (stabilizer) and 0 with everything else.
    fn assert_canonical(t: &CliffordSimulator) {
        let n = t.n;
        for i in 0..2 * n {
            for j in 0..2 * n {
                let ip = (t.x[i] & t.z[j]).count_ones() ^ (t.z[i] & t.x[j]).count_ones();
                let expect = if i < n && j >= n && j == n + i {
                    1
                } else if i >= n && j < n && i == n + j {
                    1
                } else {
                    0
                };
                assert_eq!(ip % 2, expect, "canonical form broken at rows {i},{j}");
            }
        }
    }

    // ---- textbook oracles -------------------------------------------------

    #[test]
    fn zero_state_is_deterministic_zero() {
        let c = CliffordSimulator::new(3).unwrap();
        let p = c.probabilities().unwrap();
        assert!((p[0] - 1.0).abs() < 1e-12);
        assert!(p.iter().skip(1).all(|v| *v == 0.0));
    }

    #[test]
    fn x_flips_qubit() {
        let mut c = CliffordSimulator::new(2).unwrap();
        c.apply(&CliffordGate::X(0)).unwrap();
        let p = c.probabilities().unwrap();
        assert!((p[1] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn h_creates_superposition() {
        let mut c = CliffordSimulator::new(1).unwrap();
        c.apply(&CliffordGate::H(0)).unwrap();
        let p = c.probabilities().unwrap();
        assert!((p[0] - 0.5).abs() < 1e-12 && (p[1] - 0.5).abs() < 1e-12);
    }

    #[test]
    fn ghz_three_qubit() {
        let mut c = CliffordSimulator::new(3).unwrap();
        c.apply(&CliffordGate::H(0)).unwrap();
        c.apply(&CliffordGate::CX(0, 1)).unwrap();
        c.apply(&CliffordGate::CX(1, 2)).unwrap();
        let p = c.probabilities().unwrap();
        assert!((p[0] - 0.5).abs() < 1e-12 && (p[7] - 0.5).abs() < 1e-12);
        for i in 1..7 {
            assert!(p[i] == 0.0);
        }
    }

    #[test]
    fn hxh_equals_z() {
        let mut a = CliffordSimulator::new(1).unwrap();
        a.apply(&CliffordGate::H(0)).unwrap();
        a.apply(&CliffordGate::X(0)).unwrap();
        a.apply(&CliffordGate::H(0)).unwrap();
        let mut b = CliffordSimulator::new(1).unwrap();
        b.apply(&CliffordGate::Z(0)).unwrap();
        assert_eq!(a.probabilities().unwrap(), b.probabilities().unwrap());
    }

    #[test]
    fn ss_equals_z_and_sd_s_inverts() {
        let mut a = CliffordSimulator::new(1).unwrap();
        a.apply(&CliffordGate::S(0)).unwrap();
        a.apply(&CliffordGate::S(0)).unwrap();
        let mut b = CliffordSimulator::new(1).unwrap();
        b.apply(&CliffordGate::Z(0)).unwrap();
        assert_eq!(a.probabilities().unwrap(), b.probabilities().unwrap());
        let mut c = CliffordSimulator::new(1).unwrap();
        c.apply(&CliffordGate::Sd(0)).unwrap();
        c.apply(&CliffordGate::S(0)).unwrap();
        assert_eq!(c.probabilities().unwrap()[0], 1.0);
    }

    #[test]
    fn double_cx_is_identity() {
        let mut c = CliffordSimulator::new(2).unwrap();
        c.apply(&CliffordGate::CX(0, 1)).unwrap();
        c.apply(&CliffordGate::CX(0, 1)).unwrap();
        assert_eq!(c.probabilities().unwrap()[0], 1.0);
    }

    #[test]
    fn swap_moves_an_x() {
        let mut c = CliffordSimulator::new(2).unwrap();
        c.apply(&CliffordGate::X(0)).unwrap();
        c.apply(&CliffordGate::Swap(0, 1)).unwrap();
        let p = c.probabilities().unwrap();
        assert!((p[2] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn cy_on_controls_gives_11() {
        // CY(0,1) X(0) |00> = i|11> (up to phase): probability 1 on |11>.
        let mut c = CliffordSimulator::new(2).unwrap();
        c.apply(&CliffordGate::X(0)).unwrap();
        c.apply(&CliffordGate::CY(0, 1)).unwrap();
        let p = c.probabilities().unwrap();
        assert!((p[3] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn measure_deterministic_outcomes() {
        let mut c = CliffordSimulator::new(2).unwrap();
        assert_eq!(c.measure(0, 0.0).unwrap(), (0, 1.0));
        c.apply(&CliffordGate::X(1)).unwrap();
        assert_eq!(c.measure(1, 0.9).unwrap(), (1, 1.0));
    }

    #[test]
    fn measure_random_outcome_uses_u() {
        let mut c = CliffordSimulator::new(1).unwrap();
        c.apply(&CliffordGate::H(0)).unwrap();
        let (o, p) = c.measure(0, 0.3).unwrap();
        assert_eq!(o, 0);
        assert!((p - 0.5).abs() < 1e-12);
        let mut c = CliffordSimulator::new(1).unwrap();
        c.apply(&CliffordGate::H(0)).unwrap();
        let (o, p) = c.measure(0, 0.7).unwrap();
        assert_eq!(o, 1);
        assert!((p - 0.5).abs() < 1e-12);
    }

    #[test]
    fn sample_probability_matches_distribution() {
        let mut c = CliffordSimulator::new(4).unwrap();
        for _ in 0..5 {
            c.apply(&CliffordGate::H(0)).unwrap();
            c.apply(&CliffordGate::CX(0, 1)).unwrap();
        }
        let (x, p) = c.sample(&[0.9; 4]).unwrap();
        let dist = c.probabilities().unwrap();
        assert!((dist[x as usize] - p).abs() < 1e-12);
    }

    #[test]
    fn sample_uses_one_u_per_qubit() {
        let mut c = CliffordSimulator::new(2).unwrap();
        // Bell 态: 测 q0 随机 (u0), 测 q1 确定 (跟随 q0)
        c.apply(&CliffordGate::H(0)).unwrap();
        c.apply(&CliffordGate::CX(0, 1)).unwrap();
        let (x0, _) = c.sample(&[0.9, 0.9]).unwrap(); // u0 >= 0.5 -> q0 = 1
        assert_eq!(x0, 0b11);
        let (x1, _) = c.sample(&[0.1, 0.1]).unwrap(); // u0 < 0.5 -> q0 = 0
        assert_eq!(x1, 0b00);
    }

    #[test]
    fn sample_rejects_short_u_slice() {
        let mut c = CliffordSimulator::new(3).unwrap();
        let e = c.sample(&[0.1, 0.1]).unwrap_err();
        assert!(e.to_string().contains("one u per qubit"));
    }

    #[test]
    fn try_from_gate_rejects_non_clifford() {
        assert!(
            CliffordGate::try_from(&Gate::Rz {
                target: 0,
                theta: 1.0
            })
            .is_err()
        );
        assert!(
            CliffordGate::try_from(&Gate::CCX {
                control_a: 0,
                control_b: 1,
                target: 2
            })
            .is_err()
        );
        assert!(CliffordGate::try_from(&Gate::T { target: 0 }).is_err());
        assert!(
            CliffordGate::try_from(&Gate::CX {
                control: 0,
                target: 1
            })
            .is_ok()
        );
    }

    // ---- cross-checks against the statevector simulator -------------------

    #[test]
    fn cross_check_random_circuits() {
        let mut lcg = Lcg(0xdecaf_bad);
        for &n in &[3usize, 5, 8, 12] {
            for &depth in &[10usize, 25, 50] {
                for _ in 0..20 {
                    let gates = random_circuit(&mut lcg, n, depth);
                    let mut c = CliffordSimulator::new(n).unwrap();
                    let mut s = State::new_zero(n).unwrap();
                    for g in &gates {
                        c.apply(g).unwrap();
                        s.apply_gate(&ref_gate(g)).unwrap();
                    }
                    let mut sp = vec![0.0; 1 << n];
                    s.probabilities_into(&mut sp).unwrap();
                    let cp = c.probabilities().unwrap();
                    for (i, (a, b)) in sp.iter().zip(&cp).enumerate() {
                        assert!(
                            (a - b).abs() < 1e-9,
                            "n={n} depth={depth}: P[{i}] = {a} vs {b}"
                        );
                    }
                    assert_canonical(&c);
                }
            }
        }
    }

    #[test]
    fn cross_check_measurements() {
        let mut lcg = Lcg(0x5eed_1234);
        for _ in 0..50 {
            let (n, depth) = (6usize, 20usize);
            let gates = random_circuit(&mut lcg, n, depth);
            let mut c = CliffordSimulator::new(n).unwrap();
            let mut s = State::new_zero(n).unwrap();
            for g in &gates {
                c.apply(g).unwrap();
                s.apply_gate(&ref_gate(g)).unwrap();
            }
            let mut qs = [0usize, 2, 5];
            // 每个 qubit 测量: 比对 outcome + probability
            for q in qs.iter_mut() {
                let u = 0.3 + 0.1 * (*q as f64);
                let (co, cp) = c.measure(*q, u).unwrap();
                let cr = s.collapse_qubit(*q, u).unwrap();
                assert_eq!(co, cr.outcome, "outcome mismatch on qubit {q}");
                assert!(
                    (cp - cr.probability).abs() < 1e-12,
                    "probability mismatch on qubit {q}: {cp} vs {}",
                    cr.probability
                );
            }
            // 测量后状态: 全概率仍一致
            let mut sp = vec![0.0; 1 << n];
            s.probabilities_into(&mut sp).unwrap();
            let cp = c.probabilities().unwrap();
            for (i, (a, b)) in sp.iter().zip(&cp).enumerate() {
                assert!((a - b).abs() < 1e-9, "post-measure P[{i}] = {a} vs {b}");
            }
            assert_canonical(&c);
        }
    }

    #[test]
    fn invalid_controlled_gates_leave_tableau_untouched() {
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
        for &(n, gate) in &invalid {
            let mut sim = CliffordSimulator::new(n).unwrap();
            for q in 0..n {
                sim.apply(&CliffordGate::H(q)).unwrap();
            }
            sim.apply(&CliffordGate::S(0)).unwrap();
            if n > 1 {
                sim.apply(&CliffordGate::CX(0, 1)).unwrap();
            }
            let x_before = sim.x.clone();
            let z_before = sim.z.clone();
            let r_before = sim.r.clone();
            let p_before = sim.probabilities().unwrap();
            assert!(sim.apply(&gate).is_err(), "{gate:?} should be rejected");
            assert_eq!(sim.x, x_before, "{gate:?} changed x rows");
            assert_eq!(sim.z, z_before, "{gate:?} changed z rows");
            assert_eq!(sim.r, r_before, "{gate:?} changed phase bits");
            assert_eq!(sim.probabilities().unwrap(), p_before);
            assert_canonical(&sim);
        }
    }
}
