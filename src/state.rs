use crate::{Complex, Gate, QscError, QscResult};

const NORMALIZATION_TOLERANCE: f64 = 1e-9;

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    num_qubits: usize,
    reals: Vec<f64>,
    imags: Vec<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CollapseResult {
    pub outcome: u8,
    pub probability: f64,
}

pub fn estimate_memory_usage(num_qubits: usize) -> QscResult<usize> {
    let len = state_len(num_qubits)?;
    len.checked_mul(2)
        .and_then(|v| v.checked_mul(std::mem::size_of::<f64>()))
        .ok_or_else(|| QscError::invalid("state memory estimate overflows usize"))
}

impl State {
    pub fn new_zero(num_qubits: usize) -> QscResult<Self> {
        let len = state_len(num_qubits)?;
        let mut reals = vec![0.0; len];
        let imags = vec![0.0; len];
        reals[0] = 1.0;
        Ok(Self {
            num_qubits,
            reals,
            imags,
        })
    }

    pub fn from_buffers_copy(
        num_qubits: usize,
        reals: &[f64],
        imags: &[f64],
        validate_norm: bool,
    ) -> QscResult<Self> {
        let len = state_len(num_qubits)?;
        if reals.len() != len || imags.len() != len {
            return Err(QscError::invalid(
                "state buffers must both have length 2^num_qubits",
            ));
        }
        if validate_norm {
            let norm: f64 = reals
                .iter()
                .zip(imags.iter())
                .map(|(re, im)| re * re + im * im)
                .sum();
            if (norm - 1.0).abs() > NORMALIZATION_TOLERANCE {
                return Err(QscError::invalid("state buffers are not normalized"));
            }
        }
        Ok(Self {
            num_qubits,
            reals: reals.to_vec(),
            imags: imags.to_vec(),
        })
    }

    pub fn num_qubits(&self) -> usize {
        self.num_qubits
    }

    pub fn len(&self) -> usize {
        self.reals.len()
    }

    pub fn is_empty(&self) -> bool {
        self.reals.is_empty()
    }

    pub fn reals(&self) -> &[f64] {
        &self.reals
    }

    pub fn imags(&self) -> &[f64] {
        &self.imags
    }

    pub fn apply_gate(&mut self, gate: &Gate) -> QscResult<()> {
        match gate {
            Gate::X { target } => self.apply_x(*target),
            Gate::Y { target } => self.apply_y(*target),
            Gate::Z { target } => self.apply_z(*target),
            Gate::H { target } => self.apply_h(*target),
            Gate::S { target } => self.apply_phase_quarter(*target, false),
            Gate::T { target } => self.apply_t(*target),
            Gate::Rx { target, theta } => self.apply_rx(*target, *theta),
            Gate::Ry { target, theta } => self.apply_ry(*target, *theta),
            Gate::Rz { target, theta } => self.apply_rz(*target, *theta),
            Gate::CX { control, target } => self.apply_cx(*control, *target),
            Gate::CZ { control, target } => self.apply_cz(*control, *target),
            Gate::Swap { a, b } => self.apply_swap(*a, *b),
            Gate::Matrix1 { target, matrix } => self.apply_matrix1(*target, matrix),
            Gate::Matrix2 { q0, q1, matrix } => self.apply_matrix2(*q0, *q1, matrix),
        }
    }

    pub fn probabilities_into(&self, out: &mut [f64]) -> QscResult<()> {
        if out.len() != self.len() {
            return Err(QscError::invalid(
                "probability output length must equal state length",
            ));
        }
        for (idx, out_value) in out.iter_mut().enumerate() {
            *out_value = self.reals[idx] * self.reals[idx] + self.imags[idx] * self.imags[idx];
        }
        Ok(())
    }

    pub fn copy_state_into(&self, re_out: &mut [f64], im_out: &mut [f64]) -> QscResult<()> {
        if re_out.len() != self.len() || im_out.len() != self.len() {
            return Err(QscError::invalid(
                "state output buffers must both equal state length",
            ));
        }
        re_out.copy_from_slice(&self.reals);
        im_out.copy_from_slice(&self.imags);
        Ok(())
    }

    pub fn collapse_qubit(&mut self, qubit: usize, u: f64) -> QscResult<CollapseResult> {
        self.validate_qubit(qubit)?;
        if !(0.0..1.0).contains(&u) {
            return Err(QscError::invalid(
                "collapse random value u must satisfy 0 <= u < 1",
            ));
        }

        let mask = bit_mask(qubit);
        let mut prob_one = 0.0;
        for idx in 0..self.len() {
            if idx & mask != 0 {
                prob_one += self.reals[idx] * self.reals[idx] + self.imags[idx] * self.imags[idx];
            }
        }
        let prob_zero = (1.0 - prob_one).max(0.0);
        let (outcome, keep_one, probability) = if u < prob_zero {
            (0, false, prob_zero)
        } else {
            (1, true, prob_one)
        };
        if probability <= 0.0 {
            return Err(QscError::invalid(
                "cannot collapse to an outcome with zero probability",
            ));
        }
        let scale = 1.0 / probability.sqrt();
        for idx in 0..self.len() {
            let is_one = idx & mask != 0;
            if is_one == keep_one {
                self.reals[idx] *= scale;
                self.imags[idx] *= scale;
            } else {
                self.reals[idx] = 0.0;
                self.imags[idx] = 0.0;
            }
        }
        Ok(CollapseResult {
            outcome,
            probability,
        })
    }

    pub fn apply_x(&mut self, target: usize) -> QscResult<()> {
        self.validate_qubit(target)?;
        self.for_each_zero_target_pair_block(target, |state, i, j| state.swap_amplitudes(i, j));
        Ok(())
    }

    pub fn apply_y(&mut self, target: usize) -> QscResult<()> {
        self.validate_qubit(target)?;
        self.for_each_zero_target_pair_block(target, |state, i, j| {
            let re0 = state.reals[i];
            let im0 = state.imags[i];
            let re1 = state.reals[j];
            let im1 = state.imags[j];
            state.reals[i] = im1;
            state.imags[i] = -re1;
            state.reals[j] = -im0;
            state.imags[j] = re0;
        });
        Ok(())
    }

    pub fn apply_z(&mut self, target: usize) -> QscResult<()> {
        self.validate_qubit(target)?;
        let mask = bit_mask(target);
        self.for_each_one_mask_block(mask, |state, idx| {
            state.reals[idx] = -state.reals[idx];
            state.imags[idx] = -state.imags[idx];
        });
        Ok(())
    }

    pub fn apply_h(&mut self, target: usize) -> QscResult<()> {
        self.validate_qubit(target)?;
        const INV_SQRT_2: f64 = std::f64::consts::FRAC_1_SQRT_2;
        self.for_each_zero_target_pair_block(target, |state, i, j| {
            let re0 = state.reals[i];
            let im0 = state.imags[i];
            let re1 = state.reals[j];
            let im1 = state.imags[j];
            state.reals[i] = (re0 + re1) * INV_SQRT_2;
            state.imags[i] = (im0 + im1) * INV_SQRT_2;
            state.reals[j] = (re0 - re1) * INV_SQRT_2;
            state.imags[j] = (im0 - im1) * INV_SQRT_2;
        });
        Ok(())
    }

    pub fn apply_rx(&mut self, target: usize, theta: f64) -> QscResult<()> {
        let half = theta * 0.5;
        let c = half.cos();
        let s = half.sin();
        self.apply_matrix1(
            target,
            &[
                Complex::new(c, 0.0),
                Complex::new(0.0, -s),
                Complex::new(0.0, -s),
                Complex::new(c, 0.0),
            ],
        )
    }

    pub fn apply_ry(&mut self, target: usize, theta: f64) -> QscResult<()> {
        let half = theta * 0.5;
        let c = half.cos();
        let s = half.sin();
        self.apply_matrix1(
            target,
            &[
                Complex::new(c, 0.0),
                Complex::new(-s, 0.0),
                Complex::new(s, 0.0),
                Complex::new(c, 0.0),
            ],
        )
    }

    pub fn apply_rz(&mut self, target: usize, theta: f64) -> QscResult<()> {
        let half = theta * 0.5;
        let c = half.cos();
        let s = half.sin();
        self.validate_qubit(target)?;
        self.for_each_zero_target_pair_block(target, |state, i, j| {
            let re0 = state.reals[i];
            let im0 = state.imags[i];
            let re1 = state.reals[j];
            let im1 = state.imags[j];

            state.reals[i] = re0 * c + im0 * s;
            state.imags[i] = im0 * c - re0 * s;
            state.reals[j] = re1 * c - im1 * s;
            state.imags[j] = re1 * s + im1 * c;
        });
        Ok(())
    }

    pub fn apply_cx(&mut self, control: usize, target: usize) -> QscResult<()> {
        self.validate_distinct_qubits(control, target)?;
        let control_mask = bit_mask(control);
        self.for_each_zero_target_pair_block(target, |state, i, j| {
            if i & control_mask != 0 {
                state.swap_amplitudes(i, j);
            }
        });
        Ok(())
    }

    pub fn apply_cz(&mut self, control: usize, target: usize) -> QscResult<()> {
        self.validate_distinct_qubits(control, target)?;
        let control_mask = bit_mask(control);
        let target_mask = bit_mask(target);
        self.for_each_both_masks_block(control_mask, target_mask, |state, idx| {
            state.reals[idx] = -state.reals[idx];
            state.imags[idx] = -state.imags[idx];
        });
        Ok(())
    }

    pub fn apply_swap(&mut self, a: usize, b: usize) -> QscResult<()> {
        self.validate_distinct_qubits(a, b)?;
        let a_mask = bit_mask(a);
        let b_mask = bit_mask(b);
        for idx in 0..self.len() {
            if idx & a_mask == 0 && idx & b_mask != 0 {
                self.swap_amplitudes(idx, (idx | a_mask) & !b_mask);
            }
        }
        Ok(())
    }

    pub fn apply_matrix1(&mut self, target: usize, matrix: &[Complex; 4]) -> QscResult<()> {
        self.validate_qubit(target)?;
        self.for_each_zero_target_pair_block(target, |state, i, j| {
            let a0 = Complex::new(state.reals[i], state.imags[i]);
            let a1 = Complex::new(state.reals[j], state.imags[j]);
            let out0 = matrix[0].mul(a0).add(matrix[1].mul(a1));
            let out1 = matrix[2].mul(a0).add(matrix[3].mul(a1));
            state.reals[i] = out0.re;
            state.imags[i] = out0.im;
            state.reals[j] = out1.re;
            state.imags[j] = out1.im;
        });
        Ok(())
    }

    pub fn apply_matrix2(&mut self, q0: usize, q1: usize, matrix: &[Complex; 16]) -> QscResult<()> {
        self.validate_distinct_qubits(q0, q1)?;
        let q0_mask = bit_mask(q0);
        let q1_mask = bit_mask(q1);
        for base in 0..self.len() {
            if base & q0_mask != 0 || base & q1_mask != 0 {
                continue;
            }
            let indices = [
                base,
                base | q0_mask,
                base | q1_mask,
                base | q0_mask | q1_mask,
            ];
            let input = [
                Complex::new(self.reals[indices[0]], self.imags[indices[0]]),
                Complex::new(self.reals[indices[1]], self.imags[indices[1]]),
                Complex::new(self.reals[indices[2]], self.imags[indices[2]]),
                Complex::new(self.reals[indices[3]], self.imags[indices[3]]),
            ];
            let mut output = [Complex::new(0.0, 0.0); 4];
            for row in 0..4 {
                for col in 0..4 {
                    output[row] = output[row].add(matrix[row * 4 + col].mul(input[col]));
                }
            }
            for row in 0..4 {
                self.reals[indices[row]] = output[row].re;
                self.imags[indices[row]] = output[row].im;
            }
        }
        Ok(())
    }

    fn apply_phase_quarter(&mut self, target: usize, inverse: bool) -> QscResult<()> {
        self.validate_qubit(target)?;
        let mask = bit_mask(target);
        if inverse {
            self.for_each_one_mask_block(mask, |state, idx| {
                let re = state.reals[idx];
                let im = state.imags[idx];
                state.reals[idx] = im;
                state.imags[idx] = -re;
            });
        } else {
            self.for_each_one_mask_block(mask, |state, idx| {
                let re = state.reals[idx];
                let im = state.imags[idx];
                state.reals[idx] = -im;
                state.imags[idx] = re;
            });
        }
        Ok(())
    }

    fn apply_t(&mut self, target: usize) -> QscResult<()> {
        self.validate_qubit(target)?;
        let phase = std::f64::consts::FRAC_1_SQRT_2;
        let mask = bit_mask(target);
        self.for_each_one_mask_block(mask, |state, idx| {
            let re = state.reals[idx];
            let im = state.imags[idx];
            state.reals[idx] = phase * (re - im);
            state.imags[idx] = phase * (re + im);
        });
        Ok(())
    }

    fn for_each_zero_target_pair_block(
        &mut self,
        target: usize,
        mut apply: impl FnMut(&mut Self, usize, usize),
    ) {
        let mask = bit_mask(target);
        let block = mask << 1;
        for base in (0..self.len()).step_by(block) {
            for offset in 0..mask {
                let i = base | offset;
                apply(self, i, i | mask);
            }
        }
    }

    fn for_each_one_mask_block(&mut self, mask: usize, mut apply: impl FnMut(&mut Self, usize)) {
        let block = mask << 1;
        for base in (0..self.len()).step_by(block) {
            for offset in 0..mask {
                apply(self, base | mask | offset);
            }
        }
    }

    fn for_each_both_masks_block(
        &mut self,
        mask_a: usize,
        mask_b: usize,
        mut apply: impl FnMut(&mut Self, usize),
    ) {
        let (low_mask, high_mask) = if mask_a < mask_b {
            (mask_a, mask_b)
        } else {
            (mask_b, mask_a)
        };
        let low_block = low_mask << 1;
        let high_block = high_mask << 1;

        for high_base in (0..self.len()).step_by(high_block) {
            for mid_base in (0..high_mask).step_by(low_block) {
                for offset in 0..low_mask {
                    apply(self, high_base | high_mask | mid_base | low_mask | offset);
                }
            }
        }
    }

    fn for_each_low_zero_high_one_pair_block(
        &mut self,
        mask_a: usize,
        mask_b: usize,
        mut apply: impl FnMut(&mut Self, usize, usize),
    ) {
        let (low_mask, high_mask) = if mask_a < mask_b {
            (mask_a, mask_b)
        } else {
            (mask_b, mask_a)
        };
        let low_block = low_mask << 1;
        let high_block = high_mask << 1;

        for high_base in (0..self.len()).step_by(high_block) {
            for mid_base in (0..high_mask).step_by(low_block) {
                for offset in 0..low_mask {
                    let i = high_base | high_mask | mid_base | offset;
                    let j = (i | low_mask) & !high_mask;
                    apply(self, i, j);
                }
            }
        }
    }

    fn swap_amplitudes(&mut self, i: usize, j: usize) {
        self.reals.swap(i, j);
        self.imags.swap(i, j);
    }

    fn validate_qubit(&self, qubit: usize) -> QscResult<()> {
        if qubit >= self.num_qubits {
            return Err(QscError::invalid("qubit index is out of range"));
        }
        Ok(())
    }

    fn validate_distinct_qubits(&self, a: usize, b: usize) -> QscResult<()> {
        self.validate_qubit(a)?;
        self.validate_qubit(b)?;
        if a == b {
            return Err(QscError::invalid("qubit indices must be distinct"));
        }
        Ok(())
    }
}

fn state_len(num_qubits: usize) -> QscResult<usize> {
    1usize
        .checked_shl(num_qubits as u32)
        .ok_or_else(|| QscError::invalid("num_qubits is too large for this platform"))
}

fn bit_mask(qubit: usize) -> usize {
    1usize << qubit
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-12,
            "expected {expected}, got {actual}"
        );
    }

    fn assert_complex_close(state: &State, idx: usize, expected_re: f64, expected_im: f64) {
        assert_close(state.reals()[idx], expected_re);
        assert_close(state.imags()[idx], expected_im);
    }

    #[test]
    fn zero_state_uses_q0_as_lowest_bit() {
        let mut state = State::new_zero(2).unwrap();
        state.apply_x(0).unwrap();
        assert_eq!(state.reals(), &[0.0, 1.0, 0.0, 0.0]);
        state.apply_x(1).unwrap();
        assert_eq!(state.reals(), &[0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn h_gate_creates_equal_superposition() {
        let mut state = State::new_zero(1).unwrap();
        state.apply_h(0).unwrap();
        assert_close(state.reals()[0], std::f64::consts::FRAC_1_SQRT_2);
        assert_close(state.reals()[1], std::f64::consts::FRAC_1_SQRT_2);
    }

    #[test]
    fn rz_applies_opposite_phases_to_target_branches() {
        let mut state = State::new_zero(1).unwrap();
        state.apply_h(0).unwrap();
        state.apply_rz(0, std::f64::consts::FRAC_PI_2).unwrap();

        assert_close(state.reals()[0], 0.5);
        assert_close(state.imags()[0], -0.5);
        assert_close(state.reals()[1], 0.5);
        assert_close(state.imags()[1], 0.5);
    }

    #[test]
    fn cx_flips_target_when_control_is_one() {
        let mut state = State::new_zero(2).unwrap();
        state.apply_x(0).unwrap();
        state.apply_cx(0, 1).unwrap();
        assert_eq!(state.reals(), &[0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn cx_supports_control_above_target() {
        let mut state = State::new_zero(2).unwrap();
        state.apply_x(1).unwrap();
        state.apply_cx(1, 0).unwrap();
        assert_eq!(state.reals(), &[0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn matrix1_matches_x_gate() {
        let mut state = State::new_zero(1).unwrap();
        let x = [
            Complex::new(0.0, 0.0),
            Complex::new(1.0, 0.0),
            Complex::new(1.0, 0.0),
            Complex::new(0.0, 0.0),
        ];
        state.apply_matrix1(0, &x).unwrap();
        assert_eq!(state.reals(), &[0.0, 1.0]);
    }

    #[test]
    fn matrix2_matches_cx_gate() {
        let mut state = State::new_zero(2).unwrap();
        state.apply_x(0).unwrap();
        let cx = [
            Complex::new(1.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(1.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(1.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(1.0, 0.0),
            Complex::new(0.0, 0.0),
            Complex::new(0.0, 0.0),
        ];
        state.apply_matrix2(0, 1, &cx).unwrap();
        assert_eq!(state.reals(), &[0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn probabilities_and_collapse_are_deterministic_given_u() {
        let mut state = State::new_zero(1).unwrap();
        state.apply_h(0).unwrap();
        let mut probs = [0.0; 2];
        state.probabilities_into(&mut probs).unwrap();
        assert_close(probs[0], 0.5);
        assert_close(probs[1], 0.5);

        let result = state.collapse_qubit(0, 0.75).unwrap();
        assert_eq!(result.outcome, 1);
        assert_close(result.probability, 0.5);
        assert_eq!(state.reals()[0], 0.0);
        assert_close(state.reals()[1], 1.0);
    }

    #[test]
    fn cz_gate_only_flips_both_one_branch() {
        let inv = 0.5;
        let reals = [inv, inv, inv, inv];
        let imags = [0.0; 4];
        let mut state = State::from_buffers_copy(2, &reals, &imags, true).unwrap();

        state.apply_cz(0, 1).unwrap();

        assert_complex_close(&state, 0, 0.5, 0.0);
        assert_complex_close(&state, 1, 0.5, 0.0);
        assert_complex_close(&state, 2, 0.5, 0.0);
        assert_complex_close(&state, 3, -0.5, 0.0);
    }

    #[test]
    fn cz_gate_is_symmetric_for_control_and_target_order() {
        let inv = 0.5;
        let reals = [inv, inv, inv, inv];
        let imags = [0.0; 4];
        let mut state = State::from_buffers_copy(2, &reals, &imags, true).unwrap();

        state.apply_cz(1, 0).unwrap();

        assert_complex_close(&state, 0, 0.5, 0.0);
        assert_complex_close(&state, 1, 0.5, 0.0);
        assert_complex_close(&state, 2, 0.5, 0.0);
        assert_complex_close(&state, 3, -0.5, 0.0);
    }

    #[test]
    fn cz_gate_supports_non_adjacent_qubits() {
        let amp = std::f64::consts::FRAC_1_SQRT_2 / 2.0;
        let reals = [amp; 8];
        let imags = [0.0; 8];
        let mut state = State::from_buffers_copy(3, &reals, &imags, true).unwrap();

        state.apply_cz(0, 2).unwrap();

        for idx in 0..8 {
            let expected = if idx == 5 || idx == 7 { -amp } else { amp };
            assert_complex_close(&state, idx, expected, 0.0);
        }
    }

    #[test]
    fn y_gate_flips_and_adds_phase() {
        let mut state = State::new_zero(1).unwrap();
        state.apply_y(0).unwrap();
        assert_close(state.reals()[0], 0.0);
        assert_close(state.imags()[0], 0.0);
        assert_close(state.reals()[1], 0.0);
        assert_close(state.imags()[1], 1.0);
    }

    #[test]
    fn z_gate_flips_phase_of_one() {
        let mut state = State::new_zero(1).unwrap();
        state.apply_x(0).unwrap();
        state.apply_z(0).unwrap();
        assert_close(state.reals()[1], -1.0);
    }

    #[test]
    fn s_gate_adds_quarter_phase() {
        let mut state = State::new_zero(1).unwrap();
        state.apply_x(0).unwrap();
        state.apply_gate(&Gate::S { target: 0 }).unwrap();
        assert_close(state.reals()[1], 0.0);
        assert_close(state.imags()[1], 1.0);
    }

    #[test]
    fn t_gate_adds_eighth_phase() {
        let mut state = State::new_zero(1).unwrap();
        state.apply_x(0).unwrap();
        state.apply_gate(&Gate::T { target: 0 }).unwrap();
        let inv = std::f64::consts::FRAC_1_SQRT_2;
        assert_close(state.reals()[1], inv);
        assert_close(state.imags()[1], inv);
    }

    #[test]
    fn z_gate_only_flips_target_one_branch() {
        let inv = 0.5;
        let reals = [inv, inv, inv, inv];
        let imags = [0.0; 4];
        let mut state = State::from_buffers_copy(2, &reals, &imags, true).unwrap();

        state.apply_z(1).unwrap();

        assert_complex_close(&state, 0, 0.5, 0.0);
        assert_complex_close(&state, 1, 0.5, 0.0);
        assert_complex_close(&state, 2, -0.5, 0.0);
        assert_complex_close(&state, 3, -0.5, 0.0);
    }

    #[test]
    fn s_gate_only_rotates_target_one_branch() {
        let inv = 0.5;
        let reals = [inv, inv, inv, inv];
        let imags = [0.0; 4];
        let mut state = State::from_buffers_copy(2, &reals, &imags, true).unwrap();

        state.apply_gate(&Gate::S { target: 1 }).unwrap();

        assert_complex_close(&state, 0, 0.5, 0.0);
        assert_complex_close(&state, 1, 0.5, 0.0);
        assert_complex_close(&state, 2, 0.0, 0.5);
        assert_complex_close(&state, 3, 0.0, 0.5);
    }

    #[test]
    fn t_gate_only_rotates_target_one_branch() {
        let inv = 0.5;
        let reals = [inv, inv, inv, inv];
        let imags = [0.0; 4];
        let mut state = State::from_buffers_copy(2, &reals, &imags, true).unwrap();

        state.apply_gate(&Gate::T { target: 1 }).unwrap();

        let phase = std::f64::consts::FRAC_1_SQRT_2 * 0.5;
        assert_complex_close(&state, 0, 0.5, 0.0);
        assert_complex_close(&state, 1, 0.5, 0.0);
        assert_complex_close(&state, 2, phase, phase);
        assert_complex_close(&state, 3, phase, phase);
    }

    #[test]
    fn rx_produces_superposition() {
        let mut state = State::new_zero(1).unwrap();
        state.apply_rx(0, std::f64::consts::FRAC_PI_2).unwrap();
        let inv = std::f64::consts::FRAC_1_SQRT_2;
        assert_close(state.reals()[0], inv);
        assert_close(state.imags()[0], 0.0);
        assert_close(state.reals()[1], 0.0);
        assert_close(state.imags()[1], -inv);
    }

    #[test]
    fn ry_produces_superposition() {
        let mut state = State::new_zero(1).unwrap();
        state.apply_ry(0, std::f64::consts::FRAC_PI_2).unwrap();
        let inv = std::f64::consts::FRAC_1_SQRT_2;
        assert_close(state.reals()[0], inv);
        assert_close(state.reals()[1], inv);
    }

    #[test]
    fn swap_gate_exchanges_adjacent_qubit_branches() {
        let reals = [0.0, 1.0, 2.0, 3.0];
        let imags = [0.0; 4];
        let mut state = State::from_buffers_copy(2, &reals, &imags, false).unwrap();

        state.apply_swap(0, 1).unwrap();

        assert_eq!(state.reals(), &[0.0, 2.0, 1.0, 3.0]);
        assert_eq!(state.imags(), &[0.0; 4]);
    }

    #[test]
    fn swap_gate_is_symmetric_for_qubit_order() {
        let reals = [0.0, 1.0, 2.0, 3.0];
        let imags = [0.0; 4];
        let mut state = State::from_buffers_copy(2, &reals, &imags, false).unwrap();

        state.apply_swap(1, 0).unwrap();

        assert_eq!(state.reals(), &[0.0, 2.0, 1.0, 3.0]);
        assert_eq!(state.imags(), &[0.0; 4]);
    }

    #[test]
    fn swap_gate_supports_non_adjacent_qubits() {
        let reals = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0];
        let imags = [0.0; 8];
        let mut state = State::from_buffers_copy(3, &reals, &imags, false).unwrap();

        state.apply_swap(0, 2).unwrap();

        assert_eq!(
            state.reals(),
            &[0.0, 4.0, 2.0, 6.0, 1.0, 5.0, 3.0, 7.0]
        );
        assert_eq!(state.imags(), &[0.0; 8]);
    }

    #[test]
    fn swap_exchanges_qubits() {
        let mut state = State::new_zero(2).unwrap();
        state.apply_x(0).unwrap();
        state.apply_swap(0, 1).unwrap();
        assert_close(state.reals()[2], 1.0);
    }

    #[test]
    fn out_of_range_qubit_is_rejected() {
        let mut state = State::new_zero(1).unwrap();
        let err = state.apply_x(1).unwrap_err();
        assert!(err.to_string().contains("out of range"));
    }

    #[test]
    fn identical_qubits_rejected_for_two_qubit_gate() {
        let mut state = State::new_zero(2).unwrap();
        let err = state.apply_cx(0, 0).unwrap_err();
        assert!(err.to_string().contains("distinct"));
    }

    #[test]
    fn collapse_rejects_out_of_range_qubit() {
        let mut state = State::new_zero(1).unwrap();
        let err = state.collapse_qubit(2, 0.5).unwrap_err();
        assert!(err.to_string().contains("out of range"));
    }

    #[test]
    fn collapse_rejects_invalid_u() {
        let mut state = State::new_zero(1).unwrap();
        let err = state.collapse_qubit(0, 1.0).unwrap_err();
        assert!(err.to_string().contains("0 <= u < 1"));
    }

    #[test]
    fn import_can_validate_norm() {
        let err = State::from_buffers_copy(1, &[1.0, 1.0], &[0.0, 0.0], true).unwrap_err();
        assert!(err.to_string().contains("not normalized"));
    }
}
