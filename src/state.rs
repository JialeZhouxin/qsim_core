use crate::alloc::StateBuffer;
use crate::{Complex, Gate, QscError, QscResult};

#[cfg(not(target_arch = "wasm32"))]
use rayon::prelude::*;

const NORMALIZATION_TOLERANCE: f64 = 1e-9;
const PARALLEL_MIN_BLOCKS: usize = 8;

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    num_qubits: usize,
    reals: StateBuffer,
    imags: StateBuffer,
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
        let (mut reals, imags) = crate::alloc::allocate_state(len)?;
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
            let mut norm = 0.0;
            for (&re, &im) in reals.iter().zip(imags.iter()) {
                if !re.is_finite() || !im.is_finite() {
                    return Err(QscError::invalid(
                        "state buffers must contain only finite amplitudes",
                    ));
                }
                norm += re * re + im * im;
            }
            if !norm.is_finite() || (norm - 1.0).abs() > NORMALIZATION_TOLERANCE {
                return Err(QscError::invalid("state buffers are not normalized"));
            }
        }
        let (mut reals_buf, mut imags_buf) = crate::alloc::allocate_state(len)?;
        reals_buf.copy_from_slice(reals);
        imags_buf.copy_from_slice(imags);
        Ok(Self {
            num_qubits,
            reals: reals_buf,
            imags: imags_buf,
        })
    }

    /// Clone the state, reporting allocation failure as `QscError` instead of
    /// panicking as the `Clone` implementation must.
    pub fn try_clone(&self) -> QscResult<Self> {
        Ok(Self {
            num_qubits: self.num_qubits,
            reals: self.reals.try_clone()?,
            imags: self.imags.try_clone()?,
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

    /// True when the state buffers are backed by OS huge pages.
    pub fn is_huge(&self) -> bool {
        self.reals.is_huge()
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
            Gate::S { target } => self.apply_s(*target),
            Gate::T { target } => self.apply_t(*target),
            Gate::Sd { target } => self.apply_sd(*target),
            Gate::Td { target } => self.apply_td(*target),
            Gate::Sx { target } => self.apply_sx(*target),
            Gate::Sy { target } => self.apply_sy(*target),
            Gate::I { target } => self.apply_i(*target),
            Gate::CH { control, target } => self.apply_ch(*control, *target),
            Gate::CCZ { control_a, control_b, target } => self.apply_ccz(*control_a, *control_b, *target),
            Gate::Rx { target, theta } => self.apply_rx(*target, *theta),
            Gate::Ry { target, theta } => self.apply_ry(*target, *theta),
            Gate::Rz { target, theta } => self.apply_rz(*target, *theta),
            Gate::CX { control, target } => self.apply_cx(*control, *target),
            Gate::CZ { control, target } => self.apply_cz(*control, *target),
            Gate::CY { control, target } => self.apply_cy(*control, *target),
            Gate::Swap { a, b } => self.apply_swap(*a, *b),
            Gate::CCX {
                control_a,
                control_b,
                target,
            } => self.apply_ccx(*control_a, *control_b, *target),
            Gate::CSWAP { control, a, b } => self.apply_cswap(*control, *a, *b),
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
        // Accumulate both branch masses directly. Deriving one branch as
        // `1 - prob_one` turns rounding error near probability 1 into a tiny
        // positive mass on the empty branch, which `u = 0` would select.
        let mut mass_zero = 0.0;
        let mut mass_one = 0.0;
        for idx in 0..self.len() {
            let mass = self.reals[idx] * self.reals[idx] + self.imags[idx] * self.imags[idx];
            if idx & mask != 0 {
                mass_one += mass;
            } else {
                mass_zero += mass;
            }
        }
        let total = mass_zero + mass_one;
        if !total.is_finite() || total <= 0.0 {
            return Err(QscError::invalid(
                "state total probability is not positive and finite",
            ));
        }
        let prob_zero = mass_zero / total;
        let (outcome, keep_one, selected_mass, probability) = if u < prob_zero {
            (0, false, mass_zero, prob_zero)
        } else {
            (1, true, mass_one, mass_one / total)
        };
        if !(selected_mass > 0.0) || !(probability > 0.0) {
            return Err(QscError::invalid(
                "cannot collapse to an outcome with zero probability",
            ));
        }
        // Normalize by the selected branch's actual mass so the post-measurement
        // state has unit total probability even if the input was unnormalized.
        let scale = 1.0 / selected_mass.sqrt();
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
        if self.should_parallelize(target) {
            Self::par_iter_pairs(
                &mut self.reals,
                &mut self.imags,
                target,
                |re, im, base, i, j| {
                    re.swap(i, j);
                    im.swap(i, j);
                },
            );
        } else {
            self.for_each_zero_target_pair_block(target, |state, i, j| state.swap_amplitudes(i, j));
        }
        Ok(())
    }

    pub fn apply_y(&mut self, target: usize) -> QscResult<()> {
        self.validate_qubit(target)?;
        if self.should_parallelize(target) {
            Self::par_iter_pairs(
                &mut self.reals,
                &mut self.imags,
                target,
                |re, im, base, i, j| {
                    let re0 = re[i];
                    let im0 = im[i];
                    let re1 = re[j];
                    let im1 = im[j];
                    re[i] = im1;
                    im[i] = -re1;
                    re[j] = -im0;
                    im[j] = re0;
                },
            );
        } else {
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
        }
        Ok(())
    }

    pub fn apply_z(&mut self, target: usize) -> QscResult<()> {
        self.validate_qubit(target)?;
        if self.should_parallelize(target) {
            Self::par_iter_one_mask(&mut self.reals, &mut self.imags, target, |re, im, idx| {
                re[idx] = -re[idx];
                im[idx] = -im[idx];
            });
        } else {
            let mask = bit_mask(target);
            self.for_each_one_mask_block(mask, |state, idx| {
                state.reals[idx] = -state.reals[idx];
                state.imags[idx] = -state.imags[idx];
            });
        }
        Ok(())
    }

    pub fn apply_h(&mut self, target: usize) -> QscResult<()> {
        self.validate_qubit(target)?;
        const INV_SQRT_2: f64 = std::f64::consts::FRAC_1_SQRT_2;
        if self.should_parallelize(target) {
            Self::par_iter_pairs(
                &mut self.reals,
                &mut self.imags,
                target,
                |re, im, base, i, j| {
                    let re0 = re[i];
                    let im0 = im[i];
                    let re1 = re[j];
                    let im1 = im[j];
                    re[i] = (re0 + re1) * INV_SQRT_2;
                    im[i] = (im0 + im1) * INV_SQRT_2;
                    re[j] = (re0 - re1) * INV_SQRT_2;
                    im[j] = (im0 - im1) * INV_SQRT_2;
                },
            );
        } else {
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
        }
        Ok(())
    }

    pub fn apply_i(&mut self, target: usize) -> QscResult<()> {
        self.validate_qubit(target)?;
        Ok(())
    }

    pub fn apply_sx(&mut self, target: usize) -> QscResult<()> {
        const HALF: f64 = 0.5;
        self.apply_matrix1(
            target,
            &[
                Complex::new(HALF, HALF),
                Complex::new(HALF, -HALF),
                Complex::new(HALF, -HALF),
                Complex::new(HALF, HALF),
            ],
        )
    }

    pub fn apply_sy(&mut self, target: usize) -> QscResult<()> {
        self.apply_ry(target, std::f64::consts::FRAC_PI_2)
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
        if self.should_parallelize(target) {
            Self::par_iter_pairs(
                &mut self.reals,
                &mut self.imags,
                target,
                |re, im, base, i, j| {
                    let re0 = re[i];
                    let im0 = im[i];
                    let re1 = re[j];
                    let im1 = im[j];
                    re[i] = re0 * c + im0 * s;
                    im[i] = im0 * c - re0 * s;
                    re[j] = re1 * c - im1 * s;
                    im[j] = re1 * s + im1 * c;
                },
            );
        } else {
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
        }
        Ok(())
    }

    pub fn apply_cx(&mut self, control: usize, target: usize) -> QscResult<()> {
        self.validate_distinct_qubits(control, target)?;
        let control_mask = bit_mask(control);
        if self.should_parallelize(target) {
            Self::par_iter_pairs(
                &mut self.reals,
                &mut self.imags,
                target,
                |re, im, base, i, j| {
                    if (base | i) & control_mask != 0 {
                        re.swap(i, j);
                        im.swap(i, j);
                    }
                },
            );
        } else {
            self.for_each_zero_target_pair_block(target, |state, i, j| {
                if i & control_mask != 0 {
                    state.swap_amplitudes(i, j);
                }
            });
        }
        Ok(())
    }

    pub fn apply_cz(&mut self, control: usize, target: usize) -> QscResult<()> {
        self.validate_distinct_qubits(control, target)?;
        let control_mask = bit_mask(control);
        let target_mask = bit_mask(target);
        let num_high = self.len() / ((usize::max(control_mask, target_mask)) << 1);
        if self.num_qubits >= 18 && num_high >= PARALLEL_MIN_BLOCKS {
            Self::par_iter_both_masks(
                &mut self.reals,
                &mut self.imags,
                control_mask,
                target_mask,
                |re, im, idx| {
                    re[idx] = -re[idx];
                    im[idx] = -im[idx];
                },
            );
        } else {
            self.for_each_both_masks_block(control_mask, target_mask, |state, idx| {
                state.reals[idx] = -state.reals[idx];
                state.imags[idx] = -state.imags[idx];
            });
        }
        Ok(())
    }

    pub fn apply_cy(&mut self, control: usize, target: usize) -> QscResult<()> {
        self.validate_distinct_qubits(control, target)?;
        let control_mask = bit_mask(control);
        if self.should_parallelize(target) {
            Self::par_iter_pairs(
                &mut self.reals,
                &mut self.imags,
                target,
                |re, im, base, i, j| {
                    if (base | i) & control_mask != 0 {
                        let re_i = re[i];
                        let im_i = im[i];
                        let re_j = re[j];
                        let im_j = im[j];
                        re[i] = im_j;
                        im[i] = -re_j;
                        re[j] = -im_i;
                        im[j] = re_i;
                    }
                },
            );
        } else {
            self.for_each_zero_target_pair_block(target, |state, i, j| {
                if i & control_mask != 0 {
                    let re0 = state.reals[i];
                    let im0 = state.imags[i];
                    let re1 = state.reals[j];
                    let im1 = state.imags[j];
                    state.reals[i] = im1;
                    state.imags[i] = -re1;
                    state.reals[j] = -im0;
                    state.imags[j] = re0;
                }
            });
        }
        Ok(())
    }

    pub fn apply_ch(&mut self, control: usize, target: usize) -> QscResult<()> {
        self.validate_distinct_qubits(control, target)?;
        const INV_SQRT_2: f64 = std::f64::consts::FRAC_1_SQRT_2;
        let control_mask = bit_mask(control);
        if self.should_parallelize(target) {
            Self::par_iter_pairs(&mut self.reals, &mut self.imags, target, |re, im, base, i, j| {
                if (base | i) & control_mask != 0 {
                    let re0 = re[i]; let im0 = im[i];
                    let re1 = re[j]; let im1 = im[j];
                    re[i] = (re0 + re1) * INV_SQRT_2;
                    im[i] = (im0 + im1) * INV_SQRT_2;
                    re[j] = (re0 - re1) * INV_SQRT_2;
                    im[j] = (im0 - im1) * INV_SQRT_2;
                }
            });
        } else {
            self.for_each_zero_target_pair_block(target, |state, i, j| {
                if i & control_mask != 0 {
                    let re0 = state.reals[i];
                    let im0 = state.imags[i];
                    let re1 = state.reals[j];
                    let im1 = state.imags[j];
                    state.reals[i] = (re0 + re1) * INV_SQRT_2;
                    state.imags[i] = (im0 + im1) * INV_SQRT_2;
                    state.reals[j] = (re0 - re1) * INV_SQRT_2;
                    state.imags[j] = (im0 - im1) * INV_SQRT_2;
                }
            });
        }
        Ok(())
    }

    pub fn apply_swap(&mut self, a: usize, b: usize) -> QscResult<()> {
        self.validate_distinct_qubits(a, b)?;
        let a_mask = bit_mask(a);
        let b_mask = bit_mask(b);
        let high_mask = usize::max(a_mask, b_mask);
        let num_high = self.len() / (high_mask << 1);
        if self.num_qubits >= 18 && num_high >= PARALLEL_MIN_BLOCKS {
            Self::par_iter_low_zero_high_one_pairs(
                &mut self.reals,
                &mut self.imags,
                a_mask,
                b_mask,
                |re, im, i, j| {
                    re.swap(i, j);
                    im.swap(i, j);
                },
            );
        } else {
            self.for_each_low_zero_high_one_pair_block(a_mask, b_mask, |state, i, j| {
                state.swap_amplitudes(i, j);
            });
        }
        Ok(())
    }

    pub fn apply_ccx(
        &mut self,
        control_a: usize,
        control_b: usize,
        target: usize,
    ) -> QscResult<()> {
        self.validate_distinct_three_qubits(control_a, control_b, target)?;
        let mask_a = bit_mask(control_a);
        let mask_b = bit_mask(control_b);
        let mask_t = bit_mask(target);
        let high = 1 << usize::max(control_a, usize::max(control_b, target));
        let num_high = self.len() / (high << 1);
        if self.num_qubits >= 18 && num_high >= PARALLEL_MIN_BLOCKS {
            Self::par_iter_three_masks_pair(
                &mut self.reals,
                &mut self.imags,
                mask_a,
                mask_b,
                mask_t,
                |re, im, i, j| {
                    re.swap(i, j);
                    im.swap(i, j);
                },
            );
        } else {
            self.for_each_three_masks_pair_block(mask_a, mask_b, mask_t, |state, i, j| {
                state.swap_amplitudes(i, j);
            });
        }
        Ok(())
    }

    pub fn apply_cswap(&mut self, control: usize, a: usize, b: usize) -> QscResult<()> {
        self.validate_distinct_three_qubits(control, a, b)?;
        let ctrl_mask = bit_mask(control);
        let (low_mask, high_mask) = if a < b {
            (bit_mask(a), bit_mask(b))
        } else {
            (bit_mask(b), bit_mask(a))
        };
        let high = usize::max(control, usize::max(a, b));
        let num_high = self.len() / ((1 << high) << 1);
        if self.num_qubits >= 18 && num_high >= PARALLEL_MIN_BLOCKS {
            Self::par_iter_low_zero_high_one_pairs(
                &mut self.reals,
                &mut self.imags,
                low_mask,
                high_mask,
                |re, im, i, j| {
                    if i & ctrl_mask != 0 {
                        re.swap(i, j);
                        im.swap(i, j);
                    }
                },
            );
        } else {
            self.for_each_low_zero_high_one_pair_block(low_mask, high_mask, |state, i, j| {
                if i & ctrl_mask != 0 {
                    state.swap_amplitudes(i, j);
                }
            });
        }
        Ok(())
    }

    pub fn apply_ccz(&mut self, control_a: usize, control_b: usize, target: usize) -> QscResult<()> {
        self.validate_distinct_three_qubits(control_a, control_b, target)?;
        self.apply_h(target)?;
        self.apply_ccx(control_a, control_b, target)?;
        self.apply_h(target)?;
        Ok(())
    }

    pub fn apply_matrix1(&mut self, target: usize, matrix: &[Complex; 4]) -> QscResult<()> {
        self.validate_qubit(target)?;
        if self.should_parallelize(target) {
            let m0 = matrix[0];
            let m1 = matrix[1];
            let m2 = matrix[2];
            let m3 = matrix[3];
            Self::par_iter_pairs(
                &mut self.reals,
                &mut self.imags,
                target,
                |re, im, base, i, j| {
                    let a0 = Complex::new(re[i], im[i]);
                    let a1 = Complex::new(re[j], im[j]);
                    let out0 = m0.mul(a0).add(m1.mul(a1));
                    let out1 = m2.mul(a0).add(m3.mul(a1));
                    re[i] = out0.re;
                    im[i] = out0.im;
                    re[j] = out1.re;
                    im[j] = out1.im;
                },
            );
        } else {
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
        }
        Ok(())
    }

    pub fn apply_matrix2(&mut self, q0: usize, q1: usize, matrix: &[Complex; 16]) -> QscResult<()> {
        self.validate_distinct_qubits(q0, q1)?;
        let q0_mask = bit_mask(q0);
        let q1_mask = bit_mask(q1);
        let len = self.len();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let num_bases = len / 4;
            if self.num_qubits >= 18 && num_bases >= PARALLEL_MIN_BLOCKS {
                let m0 = matrix[0];
                let m1 = matrix[1];
                let m2 = matrix[2];
                let m3 = matrix[3];
                let m4 = matrix[4];
                let m5 = matrix[5];
                let m6 = matrix[6];
                let m7 = matrix[7];
                let m8 = matrix[8];
                let m9 = matrix[9];
                let m10 = matrix[10];
                let m11 = matrix[11];
                let m12 = matrix[12];
                let m13 = matrix[13];
                let m14 = matrix[14];
                let m15 = matrix[15];
                let re_ptr = self.reals.as_mut_ptr() as usize;
                let im_ptr = self.imags.as_mut_ptr() as usize;
                (0..num_bases).into_par_iter().for_each(move |dense| {
                    let base = matrix2_base_index(dense, q0, q1);
                    let indices = [
                        base,
                        base | q0_mask,
                        base | q1_mask,
                        base | q0_mask | q1_mask,
                    ];
                    // SAFETY: `matrix2_base_index` is a bijection from
                    // 0..len/4 onto bases with q0 and q1 zero, so every
                    // quadruple is disjoint from all others.
                    unsafe {
                        let re_p = re_ptr as *mut f64;
                        let im_p = im_ptr as *mut f64;
                        let input = [
                            Complex::new(*re_p.add(indices[0]), *im_p.add(indices[0])),
                            Complex::new(*re_p.add(indices[1]), *im_p.add(indices[1])),
                            Complex::new(*re_p.add(indices[2]), *im_p.add(indices[2])),
                            Complex::new(*re_p.add(indices[3]), *im_p.add(indices[3])),
                        ];
                        let mut output = [Complex::new(0.0, 0.0); 4];
                        output[0] = m0
                            .mul(input[0])
                            .add(m1.mul(input[1]))
                            .add(m2.mul(input[2]))
                            .add(m3.mul(input[3]));
                        output[1] = m4
                            .mul(input[0])
                            .add(m5.mul(input[1]))
                            .add(m6.mul(input[2]))
                            .add(m7.mul(input[3]));
                        output[2] = m8
                            .mul(input[0])
                            .add(m9.mul(input[1]))
                            .add(m10.mul(input[2]))
                            .add(m11.mul(input[3]));
                        output[3] = m12
                            .mul(input[0])
                            .add(m13.mul(input[1]))
                            .add(m14.mul(input[2]))
                            .add(m15.mul(input[3]));
                        *re_p.add(indices[0]) = output[0].re;
                        *im_p.add(indices[0]) = output[0].im;
                        *re_p.add(indices[1]) = output[1].re;
                        *im_p.add(indices[1]) = output[1].im;
                        *re_p.add(indices[2]) = output[2].re;
                        *im_p.add(indices[2]) = output[2].im;
                        *re_p.add(indices[3]) = output[3].re;
                        *im_p.add(indices[3]) = output[3].im;
                    }
                });
                return Ok(());
            }
        }
        for base in 0..len {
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

    pub fn apply_s(&mut self, target: usize) -> QscResult<()> {
        self.apply_phase_quarter(target, false)
    }

    pub fn apply_sd(&mut self, target: usize) -> QscResult<()> {
        self.apply_phase_quarter(target, true)
    }

    fn apply_phase_quarter(&mut self, target: usize, inverse: bool) -> QscResult<()> {
        self.validate_qubit(target)?;
        if inverse {
            if self.should_parallelize(target) {
                Self::par_iter_one_mask(&mut self.reals, &mut self.imags, target, |re, im, idx| {
                    let re_v = re[idx];
                    let im_v = im[idx];
                    re[idx] = im_v;
                    im[idx] = -re_v;
                });
            } else {
                let mask = bit_mask(target);
                self.for_each_one_mask_block(mask, |state, idx| {
                    let re = state.reals[idx];
                    let im = state.imags[idx];
                    state.reals[idx] = im;
                    state.imags[idx] = -re;
                });
            }
        } else {
            if self.should_parallelize(target) {
                Self::par_iter_one_mask(&mut self.reals, &mut self.imags, target, |re, im, idx| {
                    let re_v = re[idx];
                    let im_v = im[idx];
                    re[idx] = -im_v;
                    im[idx] = re_v;
                });
            } else {
                let mask = bit_mask(target);
                self.for_each_one_mask_block(mask, |state, idx| {
                    let re = state.reals[idx];
                    let im = state.imags[idx];
                    state.reals[idx] = -im;
                    state.imags[idx] = re;
                });
            }
        }
        Ok(())
    }

    pub fn apply_t(&mut self, target: usize) -> QscResult<()> {
        self.apply_t_impl(target, false)
    }

    pub fn apply_td(&mut self, target: usize) -> QscResult<()> {
        self.apply_t_impl(target, true)
    }

    fn apply_t_impl(&mut self, target: usize, inverse: bool) -> QscResult<()> {
        self.validate_qubit(target)?;
        let phase = std::f64::consts::FRAC_1_SQRT_2;
        if inverse {
            // T†: diag(1, (1-i)/√2)  →  on |1⟩: re' = (re+im)/√2, im' = (-re+im)/√2
            if self.should_parallelize(target) {
                Self::par_iter_one_mask(&mut self.reals, &mut self.imags, target, |re, im, idx| {
                    let re_v = re[idx];
                    let im_v = im[idx];
                    re[idx] = phase * (re_v + im_v);
                    im[idx] = phase * (-re_v + im_v);
                });
            } else {
                let mask = bit_mask(target);
                self.for_each_one_mask_block(mask, |state, idx| {
                    let re = state.reals[idx];
                    let im = state.imags[idx];
                    state.reals[idx] = phase * (re + im);
                    state.imags[idx] = phase * (-re + im);
                });
            }
        } else {
            // T: diag(1, (1+i)/√2)  →  on |1⟩: re' = (re-im)/√2, im' = (re+im)/√2
            if self.should_parallelize(target) {
                Self::par_iter_one_mask(&mut self.reals, &mut self.imags, target, |re, im, idx| {
                    let re_v = re[idx];
                    let im_v = im[idx];
                    re[idx] = phase * (re_v - im_v);
                    im[idx] = phase * (re_v + im_v);
                });
            } else {
                let mask = bit_mask(target);
                self.for_each_one_mask_block(mask, |state, idx| {
                    let re = state.reals[idx];
                    let im = state.imags[idx];
                    state.reals[idx] = phase * (re - im);
                    state.imags[idx] = phase * (re + im);
                });
            }
        }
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

    /// 3-mask paired iteration: yields (i, i ^ mask_t) for every index where
    /// mask_a, mask_b, AND mask_t are all set to 1.
    fn for_each_three_masks_pair_block(
        &mut self,
        mask_a: usize,
        mask_b: usize,
        mask_t: usize,
        mut apply: impl FnMut(&mut Self, usize, usize),
    ) {
        let mut masks = [mask_a, mask_b, mask_t];
        masks.sort_unstable();
        let [low, mid, high] = masks;
        let low_block = low << 1;
        let mid_block = mid << 1;
        let high_block = high << 1;

        for hb in (0..self.len()).step_by(high_block) {
            for mb in (0..high).step_by(mid_block) {
                for lb in (0..mid).step_by(low_block) {
                    for offset in 0..low {
                        let both_one = hb | high | mb | mid | lb | low | offset;
                        let zero_target = both_one ^ mask_t;
                        apply(self, zero_target, both_one);
                    }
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

    fn validate_distinct_three_qubits(&self, a: usize, b: usize, c: usize) -> QscResult<()> {
        self.validate_qubit(a)?;
        self.validate_qubit(b)?;
        self.validate_qubit(c)?;
        if a == b || a == c || b == c {
            return Err(QscError::invalid("qubit indices must be distinct"));
        }
        Ok(())
    }

    /// Returns true if the target qubit has enough blocks for profitable parallelization.
    fn should_parallelize(&self, target: usize) -> bool {
        let block = (1 << target) << 1;
        let num_blocks = self.len() / block;
        num_blocks >= PARALLEL_MIN_BLOCKS
    }

    /// Parallel iteration over all pairs (i, j) where bit(target) = 0 / 1.
    #[inline]
    fn par_iter_pairs(
        reals: &mut [f64],
        imags: &mut [f64],
        target: usize,
        // (re, im, base, i, j): `i`/`j` are offsets within the block at
        // `base`; the global index of `i` is `base | i`. Callers that
        // inspect other qubit bits (e.g. controls) must use `base | i`.
        map_pair: impl Fn(&mut [f64], &mut [f64], usize, usize, usize) + Send + Sync,
    ) {
        let mask = 1 << target;
        let block = mask << 1;
        let len = reals.len();

        #[cfg(not(target_arch = "wasm32"))]
        {
            let num_blocks = len / block;
            if num_blocks >= PARALLEL_MIN_BLOCKS {
                // SAFETY: Each block [base, base+block) is disjoint – the loop steps by `block`.
                let re_ptr = reals.as_mut_ptr() as usize;
                let im_ptr = imags.as_mut_ptr() as usize;

                // Group blocks into ~64 KiB tasks: with a low target the
                // per-block work is a few f64s, and handing rayon millions
                // of micro-tasks costs more than the work itself.
                let chunk_blocks = (1usize << 16).div_ceil(block * 8).max(1);
                let num_chunks = num_blocks.div_ceil(chunk_blocks);
                (0..num_chunks).into_par_iter().for_each(move |ch| {
                    let first = ch * chunk_blocks;
                    let last = (first + chunk_blocks).min(num_blocks);
                    for b in first..last {
                        let base = b * block;
                        let re = unsafe {
                            std::slice::from_raw_parts_mut((re_ptr as *mut f64).add(base), block)
                        };
                        let im = unsafe {
                            std::slice::from_raw_parts_mut((im_ptr as *mut f64).add(base), block)
                        };
                        for offset in 0..mask {
                            map_pair(re, im, base, offset, offset | mask);
                        }
                    }
                });
                return;
            }
        }

        for base in (0..len).step_by(block) {
            let (re, im) = (
                &mut reals[base..base + block],
                &mut imags[base..base + block],
            );
            for offset in 0..mask {
                map_pair(re, im, base, offset, offset | mask);
            }
        }
    }

    /// Parallel iteration over all indices where bit(target) = 1.
    #[inline]
    fn par_iter_one_mask(
        reals: &mut [f64],
        imags: &mut [f64],
        target: usize,
        map_one: impl Fn(&mut [f64], &mut [f64], usize) + Send + Sync,
    ) {
        let mask = 1 << target;
        let block = mask << 1;
        let len = reals.len();

        #[cfg(not(target_arch = "wasm32"))]
        {
            let num_blocks = len / block;
            if num_blocks >= PARALLEL_MIN_BLOCKS {
                let re_ptr = reals.as_mut_ptr() as usize;
                let im_ptr = imags.as_mut_ptr() as usize;

                (0..num_blocks).into_par_iter().for_each(move |b| {
                    let base = b * block;
                    let re = unsafe {
                        std::slice::from_raw_parts_mut((re_ptr as *mut f64).add(base), block)
                    };
                    let im = unsafe {
                        std::slice::from_raw_parts_mut((im_ptr as *mut f64).add(base), block)
                    };
                    for offset in 0..mask {
                        map_one(re, im, mask | offset);
                    }
                });
                return;
            }
        }

        for base in (0..len).step_by(block) {
            let (re, im) = (
                &mut reals[base..base + block],
                &mut imags[base..base + block],
            );
            for offset in 0..mask {
                map_one(re, im, mask | offset);
            }
        }
    }

    /// Parallel iteration over indices where BOTH mask_a and mask_b are 1.
    #[inline]
    fn par_iter_both_masks(
        reals: &mut [f64],
        imags: &mut [f64],
        mask_a: usize,
        mask_b: usize,
        map_one: impl Fn(&mut [f64], &mut [f64], usize) + Send + Sync,
    ) {
        let (low_mask, high_mask) = if mask_a < mask_b {
            (mask_a, mask_b)
        } else {
            (mask_b, mask_a)
        };
        let low_block = low_mask << 1;
        let high_block = high_mask << 1;
        let len = reals.len();

        #[cfg(not(target_arch = "wasm32"))]
        {
            let num_high = len / high_block;
            if num_high >= PARALLEL_MIN_BLOCKS {
                let re_ptr = reals.as_mut_ptr() as usize;
                let im_ptr = imags.as_mut_ptr() as usize;

                (0..num_high).into_par_iter().for_each(move |b| {
                    let high_base = b * high_block;
                    let re = unsafe {
                        std::slice::from_raw_parts_mut(
                            (re_ptr as *mut f64).add(high_base),
                            high_block,
                        )
                    };
                    let im = unsafe {
                        std::slice::from_raw_parts_mut(
                            (im_ptr as *mut f64).add(high_base),
                            high_block,
                        )
                    };
                    for mid_base in (0..high_mask).step_by(low_block) {
                        for offset in 0..low_mask {
                            let idx = high_mask | mid_base | low_mask | offset;
                            map_one(re, im, idx);
                        }
                    }
                });
                return;
            }
        }

        for high_base in (0..len).step_by(high_block) {
            for mid_base in (0..high_mask).step_by(low_block) {
                for offset in 0..low_mask {
                    let idx = high_base | high_mask | mid_base | low_mask | offset;
                    map_one(reals, imags, idx);
                }
            }
        }
    }

    /// Parallel iteration for the Swap-like low-zero-high-one pair pattern.
    #[inline]
    fn par_iter_low_zero_high_one_pairs(
        reals: &mut [f64],
        imags: &mut [f64],
        mask_a: usize,
        mask_b: usize,
        map_pair: impl Fn(&mut [f64], &mut [f64], usize, usize) + Send + Sync,
    ) {
        let (low_mask, high_mask) = if mask_a < mask_b {
            (mask_a, mask_b)
        } else {
            (mask_b, mask_a)
        };
        let low_block = low_mask << 1;
        let high_block = high_mask << 1;
        let len = reals.len();

        #[cfg(not(target_arch = "wasm32"))]
        {
            let num_high = len / high_block;
            if num_high >= PARALLEL_MIN_BLOCKS {
                let re_ptr = reals.as_mut_ptr() as usize;
                let im_ptr = imags.as_mut_ptr() as usize;

                (0..num_high).into_par_iter().for_each(move |b| {
                    let high_base = b * high_block;
                    let re = unsafe {
                        std::slice::from_raw_parts_mut(
                            (re_ptr as *mut f64).add(high_base),
                            high_block,
                        )
                    };
                    let im = unsafe {
                        std::slice::from_raw_parts_mut(
                            (im_ptr as *mut f64).add(high_base),
                            high_block,
                        )
                    };
                    for mid_base in (0..high_mask).step_by(low_block) {
                        for offset in 0..low_mask {
                            let i = high_mask | mid_base | offset;
                            let j = (i | low_mask) & !high_mask;
                            map_pair(re, im, i, j);
                        }
                    }
                });
                return;
            }
        }

        for high_base in (0..len).step_by(high_block) {
            let (re, im) = (
                &mut reals[high_base..high_base + high_block],
                &mut imags[high_base..high_base + high_block],
            );
            for mid_base in (0..high_mask).step_by(low_block) {
                for offset in 0..low_mask {
                    let i = high_mask | mid_base | offset;
                    let j = (i | low_mask) & !high_mask;
                    map_pair(re, im, i, j);
                }
            }
        }
    }

    /// Parallel 3-mask paired iteration: yields (i, i ^ mask_t) for every index
    /// where mask_a, mask_b, AND mask_t are all set to 1.
    #[inline]
    fn par_iter_three_masks_pair(
        reals: &mut [f64],
        imags: &mut [f64],
        mask_a: usize,
        mask_b: usize,
        mask_t: usize,
        map_pair: impl Fn(&mut [f64], &mut [f64], usize, usize) + Send + Sync,
    ) {
        let mut masks = [mask_a, mask_b, mask_t];
        masks.sort_unstable();
        let [low, mid, high] = masks;
        let low_block = low << 1;
        let mid_block = mid << 1;
        let high_block = high << 1;
        let len = reals.len();

        #[cfg(not(target_arch = "wasm32"))]
        {
            let num_high = len / high_block;
            if num_high >= PARALLEL_MIN_BLOCKS {
                let re_ptr = reals.as_mut_ptr() as usize;
                let im_ptr = imags.as_mut_ptr() as usize;

                (0..num_high).into_par_iter().for_each(move |b| {
                    let hb = b * high_block;
                    let re = unsafe {
                        std::slice::from_raw_parts_mut((re_ptr as *mut f64).add(hb), high_block)
                    };
                    let im = unsafe {
                        std::slice::from_raw_parts_mut((im_ptr as *mut f64).add(hb), high_block)
                    };
                    for mb in (0..high).step_by(mid_block) {
                        for lb in (0..mid).step_by(low_block) {
                            for offset in 0..low {
                                let both_one = high | mb | mid | lb | low | offset;
                                let zero_target = both_one ^ mask_t;
                                map_pair(re, im, zero_target, both_one);
                            }
                        }
                    }
                });
                return;
            }
        }

        for hb in (0..len).step_by(high_block) {
            let (re, im) = (
                &mut reals[hb..hb + high_block],
                &mut imags[hb..hb + high_block],
            );
            for mb in (0..high).step_by(mid_block) {
                for lb in (0..mid).step_by(low_block) {
                    for offset in 0..low {
                        let both_one = high | mb | mid | lb | low | offset;
                        let zero_target = both_one ^ mask_t;
                        map_pair(re, im, zero_target, both_one);
                    }
                }
            }
        }
    }
}

fn state_len(num_qubits: usize) -> QscResult<usize> {
    if num_qubits >= usize::BITS as usize {
        return Err(QscError::invalid(
            "num_qubits is too large for this platform",
        ));
    }
    1usize
        .checked_shl(num_qubits as u32)
        .ok_or_else(|| QscError::invalid("num_qubits is too large for this platform"))
}

/// Expand a dense index in `0..2^(n-2)` onto the qubit positions that are not
/// `q0` or `q1`, leaving both target bits zero. This lets the parallel
/// `apply_matrix2` path enumerate disjoint quadruples directly without
/// allocating an intermediate Vec of bases.
#[cfg(not(target_arch = "wasm32"))]
#[inline]
fn matrix2_base_index(index: usize, q0: usize, q1: usize) -> usize {
    let (lo, hi) = if q0 < q1 { (q0, q1) } else { (q1, q0) };
    let low_mask = (1usize << lo) - 1;
    let mid_width = hi - lo - 1;
    let mid_mask = (1usize << mid_width) - 1;
    let low = index & low_mask;
    let mid = (index >> lo) & mid_mask;
    let high = index >> (lo + mid_width);
    low | (mid << (lo + 1)) | (high << (hi + 1))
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

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn matrix2_base_index_enumerates_disjoint_quadruples() {
        for num_qubits in 2..=8 {
            let len = 1usize << num_qubits;
            for q0 in 0..num_qubits {
                for q1 in 0..num_qubits {
                    if q0 == q1 {
                        continue;
                    }
                    let mask = bit_mask(q0) | bit_mask(q1);
                    let mut covered = vec![false; len];
                    for dense in 0..len / 4 {
                        let base = matrix2_base_index(dense, q0, q1);
                        assert_eq!(base & mask, 0, "q0={q0} q1={q1} base={base}");
                        let indices = [base, base | bit_mask(q0), base | bit_mask(q1), base | mask];
                        for index in indices {
                            assert!(!covered[index], "duplicate index {index}");
                            covered[index] = true;
                        }
                    }
                    assert!(covered.iter().all(|&v| v));
                }
            }
        }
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

        assert_eq!(state.reals(), &[0.0, 4.0, 2.0, 6.0, 1.0, 5.0, 3.0, 7.0]);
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

    // ── New gate tests: CY, public apply_s/apply_t, Sd, Td ──

    #[test]
    fn cy_gate_flips_target_when_control_one() {
        let mut state = State::new_zero(2).unwrap();
        state.apply_x(0).unwrap(); // |10⟩
        state.apply_cy(0, 1).unwrap(); // Y on target when control=1
        // Y|0⟩ = i|1⟩ → index 2 (|10⟩) should become index 3 (|11⟩) with phase i
        assert_complex_close(&state, 3, 0.0, 1.0);
    }

    #[test]
    fn cy_gate_supports_control_above_target() {
        let mut state = State::new_zero(2).unwrap();
        state.apply_x(1).unwrap(); // |01⟩ → control=1, target=0
        state.apply_cy(1, 0).unwrap(); // Y on target(0) when control(1)=1
        // |01⟩: q0=0, q1=1 → amplitude at index 2 (binary 10)
        // After CY(1,0): Y on q0 when q1=1 → index 2 becomes index 3 with phase i
        assert_complex_close(&state, 3, 0.0, 1.0);
    }

    #[test]
    fn cy_gate_supports_non_adjacent_qubits() {
        // Use a simple 3-qubit test: put q0=1, then CY(0,2) should apply Y on q2
        let mut state = State::new_zero(3).unwrap();
        state.apply_x(0).unwrap(); // |000⟩ → |001⟩ (q0=1)
        state.apply_cy(0, 2).unwrap(); // Y on q2 when q0=1
        // Starting state: index 1 = 1.0 (|001⟩ → q0=1, q1=0, q2=0)
        // CY(0=control, 2=target): Y|0⟩ = i|1⟩ on q2
        // |001⟩ → |101⟩ (index 5), with phase i
        assert_complex_close(&state, 5, 0.0, 1.0);
    }

    #[test]
    fn cy_gate_does_nothing_when_control_zero() {
        let mut state = State::new_zero(2).unwrap();
        state.apply_cy(0, 1).unwrap();
        // control=0 → no change, should still be |00⟩
        assert_close(state.reals()[0], 1.0);
    }

    #[test]
    fn identical_qubits_rejected_for_cy() {
        let mut state = State::new_zero(2).unwrap();
        let err = state.apply_cy(0, 0).unwrap_err();
        assert!(err.to_string().contains("distinct"));
    }

    #[test]
    fn s_gate_public_method_matches_gate_enum() {
        let mut state1 = State::new_zero(1).unwrap();
        state1.apply_x(0).unwrap();
        state1.apply_s(0).unwrap();
        let mut state2 = State::new_zero(1).unwrap();
        state2.apply_x(0).unwrap();
        state2.apply_gate(&Gate::S { target: 0 }).unwrap();
        assert_eq!(state1.reals(), state2.reals());
        assert_eq!(state1.imags(), state2.imags());
    }

    #[test]
    fn t_gate_public_method_matches_gate_enum() {
        let mut state1 = State::new_zero(1).unwrap();
        state1.apply_x(0).unwrap();
        state1.apply_t(0).unwrap();
        let mut state2 = State::new_zero(1).unwrap();
        state2.apply_x(0).unwrap();
        state2.apply_gate(&Gate::T { target: 0 }).unwrap();
        assert_eq!(state1.reals(), state2.reals());
        assert_eq!(state1.imags(), state2.imags());
    }

    #[test]
    fn sd_gate_applies_inverse_s_phase() {
        // S† = diag(1, -i)  → on |1⟩: re' = 0, im' = -1
        let mut state = State::new_zero(1).unwrap();
        state.apply_x(0).unwrap();
        state.apply_sd(0).unwrap();
        assert_close(state.reals()[1], 0.0);
        assert_close(state.imags()[1], -1.0);
    }

    #[test]
    fn td_gate_applies_inverse_t_phase() {
        // T† = diag(1, (1-i)/√2)  → on |1⟩: re' = 1/√2, im' = -1/√2
        let mut state = State::new_zero(1).unwrap();
        state.apply_x(0).unwrap();
        state.apply_td(0).unwrap();
        let inv = std::f64::consts::FRAC_1_SQRT_2;
        assert_close(state.reals()[1], inv);
        assert_close(state.imags()[1], -inv);
    }

    #[test]
    fn sd_gate_on_multi_qubit_only_affects_target_one_branch() {
        let inv = 0.5;
        let reals = [inv, inv, inv, inv];
        let imags = [0.0; 4];
        let mut state = State::from_buffers_copy(2, &reals, &imags, true).unwrap();
        state.apply_sd(1).unwrap();
        // S†: diag(1, -i) on q1. q1=1 at indices 2,3.
        // |10⟩ → -i|10⟩, |11⟩ → -i|11⟩
        assert_complex_close(&state, 0, 0.5, 0.0);
        assert_complex_close(&state, 1, 0.5, 0.0);
        assert_complex_close(&state, 2, 0.0, -0.5);
        assert_complex_close(&state, 3, 0.0, -0.5);
    }

    #[test]
    fn td_gate_on_multi_qubit_only_affects_target_one_branch() {
        let inv = 0.5;
        let reals = [inv, inv, inv, inv];
        let imags = [0.0; 4];
        let mut state = State::from_buffers_copy(2, &reals, &imags, true).unwrap();
        state.apply_td(1).unwrap();
        let phase = std::f64::consts::FRAC_1_SQRT_2 * 0.5;
        assert_complex_close(&state, 0, 0.5, 0.0);
        assert_complex_close(&state, 1, 0.5, 0.0);
        assert_complex_close(&state, 2, phase, -phase);
        assert_complex_close(&state, 3, phase, -phase);
    }

    #[test]
    fn s_and_sd_are_inverses() {
        let mut state = State::new_zero(1).unwrap();
        state.apply_h(0).unwrap();
        let orig_re = state.reals().to_vec();
        let orig_im = state.imags().to_vec();
        state.apply_s(0).unwrap();
        state.apply_sd(0).unwrap();
        for i in 0..state.len() {
            assert_close(state.reals()[i], orig_re[i]);
            assert_close(state.imags()[i], orig_im[i]);
        }
    }

    #[test]
    fn t_and_td_are_inverses() {
        let mut state = State::new_zero(1).unwrap();
        state.apply_h(0).unwrap();
        let orig_re = state.reals().to_vec();
        let orig_im = state.imags().to_vec();
        state.apply_t(0).unwrap();
        state.apply_td(0).unwrap();
        for i in 0..state.len() {
            assert_close(state.reals()[i], orig_re[i]);
            assert_close(state.imags()[i], orig_im[i]);
        }
    }

    // ── 3-qubit gates: CCX (Toffoli) and CSWAP (Fredkin) ──

    #[test]
    fn ccx_flips_target_when_both_controls_one() {
        let mut state = State::new_zero(3).unwrap();
        state.apply_x(0).unwrap(); // |001⟩ — q0=1
        state.apply_x(1).unwrap(); // |011⟩ — q0=1, q1=1
        state.apply_ccx(0, 1, 2).unwrap(); // CCX: flip q2 when q0=1 AND q1=1
        // Expected: |111⟩ = index 7
        assert_close(state.reals()[7], 1.0);
    }

    #[test]
    fn ccx_supports_all_qubit_orderings() {
        // Test control_a > target, control_b < target, etc.
        // Use non-adjacent qubits: control_a=2, control_b=0, target=1
        let mut state = State::new_zero(3).unwrap();
        state.apply_x(0).unwrap(); // q0=1
        state.apply_x(2).unwrap(); // q2=1
        state.apply_ccx(2, 0, 1).unwrap(); // flip q1 when q2=1 AND q0=1
        // q2=1, q0=1, q1 should flip from 0 to 1
        // Expected: |111⟩ = index 7
        assert_close(state.reals()[7], 1.0);
    }

    #[test]
    fn ccx_supports_non_adjacent_qubits() {
        // 4 qubits: control_a=0, control_b=3, target=1
        let mut state = State::new_zero(4).unwrap();
        state.apply_x(0).unwrap(); // q0=1
        state.apply_x(3).unwrap(); // q3=1
        state.apply_ccx(0, 3, 1).unwrap(); // flip q1 when q0=1 AND q3=1
        // Expected: index 11 (binary 1011: q3=1,q2=0,q1=1,q0=1)
        assert_close(state.reals()[11], 1.0);
    }

    #[test]
    fn ccx_does_nothing_when_only_one_control_one() {
        let mut state = State::new_zero(3).unwrap();
        state.apply_x(0).unwrap(); // |001⟩ — only q0=1
        state.apply_ccx(0, 1, 2).unwrap();
        // Should remain |001⟩ = index 1
        assert_close(state.reals()[1], 1.0);
        assert_close(state.reals()[0], 0.0);
    }

    #[test]
    fn ccx_does_nothing_when_no_controls_one() {
        let mut state = State::new_zero(3).unwrap();
        state.apply_ccx(0, 1, 2).unwrap();
        // Should remain |000⟩ = index 0
        assert_close(state.reals()[0], 1.0);
    }

    #[test]
    fn ccx_rejects_duplicate_qubits() {
        let mut state = State::new_zero(3).unwrap();
        let err = state.apply_ccx(0, 0, 1).unwrap_err();
        assert!(err.to_string().contains("distinct"));
        let err = state.apply_ccx(0, 1, 0).unwrap_err();
        assert!(err.to_string().contains("distinct"));
        let err = state.apply_ccx(1, 0, 0).unwrap_err();
        assert!(err.to_string().contains("distinct"));
    }

    #[test]
    fn cswap_swaps_when_control_one() {
        let mut state = State::new_zero(3).unwrap();
        state.apply_x(0).unwrap(); // |001⟩ — q0=1
        state.apply_x(2).unwrap(); // |101⟩ — q0=1, q2=1
        state.apply_cswap(0, 1, 2).unwrap(); // swap q1 and q2 when q0=1
        // q1=0, q2=1 → swap → q1=1, q2=0
        // Expected: |110⟩ → q0=1,q1=1,q2=0 = index 3
        assert_close(state.reals()[3], 1.0);
        assert_close(state.reals()[5], 0.0); // |101⟩ should be gone
    }

    #[test]
    fn cswap_supports_non_adjacent_qubits() {
        // 4 qubits: control=0, a=2, b=3
        let mut state = State::new_zero(4).unwrap();
        state.apply_x(0).unwrap(); // q0=1
        state.apply_x(2).unwrap(); // q2=1
        // state: |0101⟩? Wait, q0=1 (bit0), q2=1 (bit2)
        // index = 1 + 4 = 5 (binary 0101)
        state.apply_cswap(0, 2, 3).unwrap(); // swap q2 and q3 when q0=1
        // q2=1, q3=0 → swap → q2=0, q3=1
        // Expected: index = 1 + 8 = 9 (binary 1001: q0=1,q1=0,q2=0,q3=1)
        assert_close(state.reals()[9], 1.0);
        assert_close(state.reals()[5], 0.0);
    }

    #[test]
    fn cswap_does_nothing_when_control_zero() {
        let mut state = State::new_zero(3).unwrap();
        state.apply_x(2).unwrap(); // |100⟩
        state.apply_cswap(1, 0, 2).unwrap(); // control=1 → 0, so no swap
        // Should remain |100⟩ = index 4
        assert_close(state.reals()[4], 1.0);
    }

    #[test]
    fn cswap_rejects_duplicate_qubits() {
        let mut state = State::new_zero(3).unwrap();
        let err = state.apply_cswap(0, 0, 1).unwrap_err();
        assert!(err.to_string().contains("distinct"));
        let err = state.apply_cswap(0, 1, 0).unwrap_err();
        assert!(err.to_string().contains("distinct"));
        let err = state.apply_cswap(0, 1, 1).unwrap_err();
        assert!(err.to_string().contains("distinct"));
    }

    #[test]
    fn ccx_and_cswap_dont_affect_unrelated_qubits() {
        // Verify that a 3-qubit gate on qubits 0,1,2 doesn't touch qubit 3
        let mut state = State::new_zero(4).unwrap();
        state.apply_x(0).unwrap(); // q0=1
        state.apply_x(1).unwrap(); // q1=1
        state.apply_x(3).unwrap(); // q3=1
        // state: q3=1,q2=0,q1=1,q0=1 → index 11 (1011)
        state.apply_ccx(0, 1, 2).unwrap(); // flip q2
        // Expected: q3=1,q2=1,q1=1,q0=1 → index 15 (1111)
        assert_close(state.reals()[15], 1.0);
        assert_close(state.reals()[11], 0.0);
        // q3 should remain untouched
    }
}

#[test]
fn allocate_state_succeeds_and_is_truthful() {
    // AC1: allocation succeeds on any machine (fallback), is_huge truthful.
    let (reals, imags) = crate::alloc::allocate_state(16).unwrap();
    assert_eq!(reals.len(), 16);
    assert_eq!(imags.len(), 16);
    assert!(reals.iter().all(|v| *v == 0.0));
    assert!(imags.iter().all(|v| *v == 0.0));
    let huge = reals.is_huge();
    assert_eq!(huge, imags.is_huge());
    // huge flag must be truthful: both buffers allocated via the same path.
    assert_eq!(reals.is_huge(), imags.is_huge());
    // write/read through the buffer to prove ownership works.
    let mut r = reals;
    r[3] = 0.5;
    assert_eq!(r[3], 0.5);
    // clone + compare (State derives PartialEq via StateBuffer eq).
    let s = State::new_zero(4).unwrap();
    let s2 = s.clone();
    assert_eq!(s, s2);
}

#[test]
fn state_uses_allocate_state_backing() {
    // R2 integration: new_zero goes through alloc::allocate_state.
    let s = State::new_zero(4).unwrap();
    assert_eq!(s.reals.len(), 16);
    assert_eq!(s.reals[0], 1.0);
}
