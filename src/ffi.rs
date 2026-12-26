use std::cell::RefCell;
use std::ffi::c_char;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use crate::{Circuit, Complex, Gate, QscError, QscResult, State, estimate_memory_usage};

pub const QSC_STATUS_OK: i32 = 0;
pub const QSC_STATUS_NULL_POINTER: i32 = 1;
pub const QSC_STATUS_INVALID_ARGUMENT: i32 = 2;
pub const QSC_STATUS_ALLOCATION_FAILED: i32 = 3;
pub const QSC_STATUS_PANIC: i32 = 4;

pub const QSC_GATE_X: u8 = 1;
pub const QSC_GATE_Y: u8 = 2;
pub const QSC_GATE_Z: u8 = 3;
pub const QSC_GATE_H: u8 = 4;
pub const QSC_GATE_S: u8 = 5;
pub const QSC_GATE_SD: u8 = 6;
pub const QSC_GATE_T: u8 = 7;
pub const QSC_GATE_TD: u8 = 8;
pub const QSC_GATE_RX: u8 = 9;
pub const QSC_GATE_RY: u8 = 10;
pub const QSC_GATE_RZ: u8 = 11;
pub const QSC_GATE_CX: u8 = 12;
pub const QSC_GATE_CY: u8 = 13;
pub const QSC_GATE_CZ: u8 = 14;
pub const QSC_GATE_SWAP: u8 = 15;
pub const QSC_GATE_CCX: u8 = 16;
pub const QSC_GATE_CSWAP: u8 = 17;
pub const QSC_GATE_MATRIX1: u8 = 18;
pub const QSC_GATE_MATRIX2: u8 = 19;
pub const QSC_GATE_SX: u8 = 20;
pub const QSC_GATE_SY: u8 = 21;
pub const QSC_GATE_I: u8 = 22;
pub const QSC_GATE_CH: u8 = 23;
pub const QSC_GATE_CCZ: u8 = 24;

/// ABI gate encoding — variant-for-variant image of `Gate`, self-contained
/// (no pointers, so callers never manage lifetimes).
///
/// - `qubits`: 1q → target; CX/CY/CZ → control, target; Swap → a, b;
///   CCX → control_a, control_b, target; CSWAP → control, a, b;
///   Matrix2 → q0, q1.
/// - `params[0]`: theta for Rx/Ry/Rz.
/// - `matrix_re`/`matrix_im`: Matrix1 uses the first 4 entries, Matrix2 all
///   16; unused elsewhere.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct QscGate {
    pub kind: u8,
    pub qubits: [u8; 3],
    pub params: [f64; 2],
    pub matrix_re: [f64; 16],
    pub matrix_im: [f64; 16],
}

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

#[repr(C)]
pub struct QscState {
    state: State,
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_last_error(buffer: *mut c_char, buffer_len: usize) -> usize {
    LAST_ERROR.with(|slot| {
        let message = slot.borrow();
        let bytes = message.as_bytes();
        if buffer.is_null() || buffer_len == 0 {
            return bytes.len();
        }
        let copy_len = bytes.len().min(buffer_len.saturating_sub(1));
        unsafe {
            ptr::copy_nonoverlapping(bytes.as_ptr(), buffer.cast::<u8>(), copy_len);
            *buffer.add(copy_len) = 0;
        }
        bytes.len()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_estimate_memory_usage(num_qubits: usize, out_bytes: *mut usize) -> i32 {
    ffi_boundary(|| {
        if out_bytes.is_null() {
            return Err(QscError::invalid("out_bytes must not be null"));
        }
        let bytes = estimate_memory_usage(num_qubits)?;
        unsafe {
            *out_bytes = bytes;
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_state_new_zero(num_qubits: usize, out_state: *mut *mut QscState) -> i32 {
    ffi_boundary(|| {
        if out_state.is_null() {
            return Err(QscError::invalid("out_state must not be null"));
        }
        let state = State::new_zero(num_qubits)?;
        let handle = Box::new(QscState { state });
        unsafe {
            *out_state = Box::into_raw(handle);
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_state_from_buffers_copy(
    num_qubits: usize,
    reals: *const f64,
    imags: *const f64,
    len: usize,
    validate_norm: bool,
    out_state: *mut *mut QscState,
) -> i32 {
    ffi_boundary(|| {
        if reals.is_null() || imags.is_null() || out_state.is_null() {
            return Err(QscError::invalid(
                "input and output pointers must not be null",
            ));
        }
        let reals = unsafe { std::slice::from_raw_parts(reals, len) };
        let imags = unsafe { std::slice::from_raw_parts(imags, len) };
        let state = State::from_buffers_copy(num_qubits, reals, imags, validate_norm)?;
        let handle = Box::new(QscState { state });
        unsafe {
            *out_state = Box::into_raw(handle);
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_state_free(state: *mut QscState) {
    if !state.is_null() {
        unsafe {
            drop(Box::from_raw(state));
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_x(state: *mut QscState, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_x(target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_y(state: *mut QscState, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_y(target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_z(state: *mut QscState, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_z(target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_h(state: *mut QscState, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_h(target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_s(state: *mut QscState, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_s(target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_sd(state: *mut QscState, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_sd(target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_t(state: *mut QscState, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_t(target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_td(state: *mut QscState, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_td(target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_sx(state: *mut QscState, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_sx(target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_sy(state: *mut QscState, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_sy(target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_i(state: *mut QscState, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_i(target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_rx(state: *mut QscState, target: usize, theta: f64) -> i32 {
    with_state_mut(state, |state| state.apply_rx(target, theta))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_ry(state: *mut QscState, target: usize, theta: f64) -> i32 {
    with_state_mut(state, |state| state.apply_ry(target, theta))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_rz(state: *mut QscState, target: usize, theta: f64) -> i32 {
    with_state_mut(state, |state| state.apply_rz(target, theta))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_cx(state: *mut QscState, control: usize, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_cx(control, target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_cz(state: *mut QscState, control: usize, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_cz(control, target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_cy(state: *mut QscState, control: usize, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_cy(control, target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_ch(state: *mut QscState, control: usize, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_ch(control, target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_swap(state: *mut QscState, a: usize, b: usize) -> i32 {
    with_state_mut(state, |state| state.apply_swap(a, b))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_ccx(
    state: *mut QscState,
    control_a: usize,
    control_b: usize,
    target: usize,
) -> i32 {
    with_state_mut(state, |state| state.apply_ccx(control_a, control_b, target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_cswap(state: *mut QscState, control: usize, a: usize, b: usize) -> i32 {
    with_state_mut(state, |state| state.apply_cswap(control, a, b))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_ccz(state: *mut QscState, control_a: usize, control_b: usize, target: usize) -> i32 {
    with_state_mut(state, |state| state.apply_ccz(control_a, control_b, target))
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_matrix1(
    state: *mut QscState,
    target: usize,
    matrix_re: *const f64,
    matrix_im: *const f64,
    len: usize,
) -> i32 {
    with_matrix::<4>(matrix_re, matrix_im, len, |matrix| {
        with_state_mut(state, |state| state.apply_matrix1(target, &matrix))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_apply_matrix2(
    state: *mut QscState,
    q0: usize,
    q1: usize,
    matrix_re: *const f64,
    matrix_im: *const f64,
    len: usize,
) -> i32 {
    with_matrix::<16>(matrix_re, matrix_im, len, |matrix| {
        with_state_mut(state, |state| state.apply_matrix2(q0, q1, &matrix))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_probabilities_into(state: *const QscState, out: *mut f64, len: usize) -> i32 {
    with_state_ref(state, |state| {
        if out.is_null() {
            return Err(QscError::invalid("out must not be null"));
        }
        let out = unsafe { std::slice::from_raw_parts_mut(out, len) };
        state.probabilities_into(out)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_copy_state_into(
    state: *const QscState,
    re_out: *mut f64,
    im_out: *mut f64,
    len: usize,
) -> i32 {
    with_state_ref(state, |state| {
        if re_out.is_null() || im_out.is_null() {
            return Err(QscError::invalid("state output buffers must not be null"));
        }
        let re_out = unsafe { std::slice::from_raw_parts_mut(re_out, len) };
        let im_out = unsafe { std::slice::from_raw_parts_mut(im_out, len) };
        state.copy_state_into(re_out, im_out)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn qsc_collapse_qubit(
    state: *mut QscState,
    qubit: usize,
    u: f64,
    out_outcome: *mut u8,
    out_probability: *mut f64,
) -> i32 {
    with_state_mut(state, |state| {
        if out_outcome.is_null() || out_probability.is_null() {
            return Err(QscError::invalid(
                "collapse output pointers must not be null",
            ));
        }
        let result = state.collapse_qubit(qubit, u)?;
        unsafe {
            *out_outcome = result.outcome;
            *out_probability = result.probability;
        }
        Ok(())
    })
}

/// Compile a gate sequence through the gate-fusion compiler.
///
/// `out_gates` capacity must be >= `len` — the compiler never increases gate
/// count (each input gate emits at most one output). Actual count is written
/// to `*out_len`. Pass `out_gates == NULL` to query the compiled count only.
#[unsafe(no_mangle)]
pub extern "C" fn qsc_compile(
    num_qubits: usize,
    gates: *const QscGate,
    len: usize,
    out_gates: *mut QscGate,
    out_len: *mut usize,
) -> i32 {
    ffi_boundary(|| {
        if gates.is_null() || out_len.is_null() {
            return Err(QscError::invalid("gates and out_len must not be null"));
        }
        let gates = unsafe { std::slice::from_raw_parts(gates, len) };
        let gates: QscResult<Vec<Gate>> = gates.iter().map(gate_from_ffi).collect();
        let circuit = Circuit::from_gates(num_qubits, gates?)?;
        let result = circuit.compile();
        unsafe {
            *out_len = result.optimized_gates;
        }
        if !out_gates.is_null() {
            for (idx, gate) in result.circuit.gates().iter().enumerate() {
                unsafe {
                    *out_gates.add(idx) = gate_to_ffi(gate);
                }
            }
        }
        Ok(())
    })
}

/// `Gate` → `QscGate` (identity map on variants; matrices copied element-wise).
fn gate_to_ffi(gate: &Gate) -> QscGate {
    let mut out = QscGate {
        kind: 0,
        qubits: [0; 3],
        params: [0.0; 2],
        matrix_re: [0.0; 16],
        matrix_im: [0.0; 16],
    };
    match gate {
        Gate::X { target } => {
            out.kind = QSC_GATE_X;
            out.qubits[0] = *target as u8;
        }
        Gate::Y { target } => {
            out.kind = QSC_GATE_Y;
            out.qubits[0] = *target as u8;
        }
        Gate::Z { target } => {
            out.kind = QSC_GATE_Z;
            out.qubits[0] = *target as u8;
        }
        Gate::H { target } => {
            out.kind = QSC_GATE_H;
            out.qubits[0] = *target as u8;
        }
        Gate::S { target } => {
            out.kind = QSC_GATE_S;
            out.qubits[0] = *target as u8;
        }
        Gate::Sd { target } => {
            out.kind = QSC_GATE_SD;
            out.qubits[0] = *target as u8;
        }
        Gate::T { target } => {
            out.kind = QSC_GATE_T;
            out.qubits[0] = *target as u8;
        }
        Gate::Td { target } => {
            out.kind = QSC_GATE_TD;
            out.qubits[0] = *target as u8;
        }
        Gate::Sx { target } => {
            out.kind = QSC_GATE_SX;
            out.qubits[0] = *target as u8;
        }
        Gate::Sy { target } => {
            out.kind = QSC_GATE_SY;
            out.qubits[0] = *target as u8;
        }
        Gate::I { target } => {
            out.kind = QSC_GATE_I;
            out.qubits[0] = *target as u8;
        }
        Gate::Rx { target, theta } => {
            out.kind = QSC_GATE_RX;
            out.qubits[0] = *target as u8;
            out.params[0] = *theta;
        }
        Gate::Ry { target, theta } => {
            out.kind = QSC_GATE_RY;
            out.qubits[0] = *target as u8;
            out.params[0] = *theta;
        }
        Gate::Rz { target, theta } => {
            out.kind = QSC_GATE_RZ;
            out.qubits[0] = *target as u8;
            out.params[0] = *theta;
        }
        Gate::CX { control, target } => {
            out.kind = QSC_GATE_CX;
            out.qubits[0] = *control as u8;
            out.qubits[1] = *target as u8;
        }
        Gate::CY { control, target } => {
            out.kind = QSC_GATE_CY;
            out.qubits[0] = *control as u8;
            out.qubits[1] = *target as u8;
        }
        Gate::CZ { control, target } => {
            out.kind = QSC_GATE_CZ;
            out.qubits[0] = *control as u8;
            out.qubits[1] = *target as u8;
        }
        Gate::CH { control, target } => {
            out.kind = QSC_GATE_CH;
            out.qubits[0] = *control as u8;
            out.qubits[1] = *target as u8;
        }
        Gate::Swap { a, b } => {
            out.kind = QSC_GATE_SWAP;
            out.qubits[0] = *a as u8;
            out.qubits[1] = *b as u8;
        }
        Gate::CCX {
            control_a,
            control_b,
            target,
        } => {
            out.kind = QSC_GATE_CCX;
            out.qubits[0] = *control_a as u8;
            out.qubits[1] = *control_b as u8;
            out.qubits[2] = *target as u8;
        }
        Gate::CSWAP { control, a, b } => {
            out.kind = QSC_GATE_CSWAP;
            out.qubits[0] = *control as u8;
            out.qubits[1] = *a as u8;
            out.qubits[2] = *b as u8;
        }
        Gate::CCZ {
            control_a,
            control_b,
            target,
        } => {
            out.kind = QSC_GATE_CCZ;
            out.qubits[0] = *control_a as u8;
            out.qubits[1] = *control_b as u8;
            out.qubits[2] = *target as u8;
        }
        Gate::Matrix1 { target, matrix } => {
            out.kind = QSC_GATE_MATRIX1;
            out.qubits[0] = *target as u8;
            for idx in 0..4 {
                out.matrix_re[idx] = matrix[idx].re;
                out.matrix_im[idx] = matrix[idx].im;
            }
        }
        Gate::Matrix2 { q0, q1, matrix } => {
            out.kind = QSC_GATE_MATRIX2;
            out.qubits[0] = *q0 as u8;
            out.qubits[1] = *q1 as u8;
            for idx in 0..16 {
                out.matrix_re[idx] = matrix[idx].re;
                out.matrix_im[idx] = matrix[idx].im;
            }
        }
    }
    out
}

/// `QscGate` → `Gate`. Unknown kind → invalid argument.
fn gate_from_ffi(gate: &QscGate) -> QscResult<Gate> {
    let q = |idx: usize| gate.qubits[idx] as usize;
    Ok(match gate.kind {
        QSC_GATE_X => Gate::X { target: q(0) },
        QSC_GATE_Y => Gate::Y { target: q(0) },
        QSC_GATE_Z => Gate::Z { target: q(0) },
        QSC_GATE_H => Gate::H { target: q(0) },
        QSC_GATE_S => Gate::S { target: q(0) },
        QSC_GATE_SD => Gate::Sd { target: q(0) },
        QSC_GATE_T => Gate::T { target: q(0) },
        QSC_GATE_TD => Gate::Td { target: q(0) },
        QSC_GATE_SX => Gate::Sx { target: q(0) },
        QSC_GATE_SY => Gate::Sy { target: q(0) },
        QSC_GATE_I => Gate::I { target: q(0) },
        QSC_GATE_RX => Gate::Rx {
            target: q(0),
            theta: gate.params[0],
        },
        QSC_GATE_RY => Gate::Ry {
            target: q(0),
            theta: gate.params[0],
        },
        QSC_GATE_RZ => Gate::Rz {
            target: q(0),
            theta: gate.params[0],
        },
        QSC_GATE_CX => Gate::CX {
            control: q(0),
            target: q(1),
        },
        QSC_GATE_CY => Gate::CY {
            control: q(0),
            target: q(1),
        },
        QSC_GATE_CZ => Gate::CZ {
            control: q(0),
            target: q(1),
        },
        QSC_GATE_CH => Gate::CH {
            control: q(0),
            target: q(1),
        },
        QSC_GATE_SWAP => Gate::Swap { a: q(0), b: q(1) },
        QSC_GATE_CCX => Gate::CCX {
            control_a: q(0),
            control_b: q(1),
            target: q(2),
        },
        QSC_GATE_CSWAP => Gate::CSWAP {
            control: q(0),
            a: q(1),
            b: q(2),
        },
        QSC_GATE_CCZ => Gate::CCZ {
            control_a: q(0),
            control_b: q(1),
            target: q(2),
        },
        QSC_GATE_MATRIX1 => {
            let mut matrix = [Complex::new(0.0, 0.0); 4];
            for idx in 0..4 {
                matrix[idx] = Complex::new(gate.matrix_re[idx], gate.matrix_im[idx]);
            }
            Gate::Matrix1 {
                target: q(0),
                matrix,
            }
        }
        QSC_GATE_MATRIX2 => {
            let mut matrix = [Complex::new(0.0, 0.0); 16];
            for idx in 0..16 {
                matrix[idx] = Complex::new(gate.matrix_re[idx], gate.matrix_im[idx]);
            }
            Gate::Matrix2 {
                q0: q(0),
                q1: q(1),
                matrix,
            }
        }
        other => {
            return Err(QscError::invalid(format!("unknown gate kind: {other}")));
        }
    })
}

fn with_state_mut(state: *mut QscState, apply: impl FnOnce(&mut State) -> QscResult<()>) -> i32 {
    ffi_boundary(|| {
        if state.is_null() {
            return Err(QscError::invalid("state must not be null"));
        }
        apply(unsafe { &mut (*state).state })
    })
}

fn with_state_ref(state: *const QscState, apply: impl FnOnce(&State) -> QscResult<()>) -> i32 {
    ffi_boundary(|| {
        if state.is_null() {
            return Err(QscError::invalid("state must not be null"));
        }
        apply(unsafe { &(*state).state })
    })
}

fn with_matrix<const N: usize>(
    matrix_re: *const f64,
    matrix_im: *const f64,
    len: usize,
    apply: impl FnOnce([Complex; N]) -> i32,
) -> i32 {
    ffi_boundary(|| {
        if matrix_re.is_null() || matrix_im.is_null() {
            return Err(QscError::invalid("matrix pointers must not be null"));
        }
        if len != N {
            return Err(QscError::invalid("matrix length is invalid"));
        }
        Ok(())
    });
    if matrix_re.is_null() || matrix_im.is_null() || len != N {
        return QSC_STATUS_INVALID_ARGUMENT;
    }
    let re = unsafe { std::slice::from_raw_parts(matrix_re, N) };
    let im = unsafe { std::slice::from_raw_parts(matrix_im, N) };
    let mut matrix = [Complex::new(0.0, 0.0); N];
    for idx in 0..N {
        matrix[idx] = Complex::new(re[idx], im[idx]);
    }
    apply(matrix)
}

/// Run a C-ABI entry point, converting validation/allocation errors and
/// unwind-capable panics into status codes.
///
/// Release builds use `panic = "unwind"` (see Cargo.toml), so a recoverable
/// panic is caught here and reported as `QSC_STATUS_PANIC`; a system-level
/// termination (abort, stack overflow, non-unwinding allocator abort) still
/// terminates the process and is not recoverable through this boundary.
fn ffi_boundary(apply: impl FnOnce() -> QscResult<()>) -> i32 {
    clear_last_error();
    match catch_unwind(AssertUnwindSafe(apply)) {
        Ok(Ok(())) => QSC_STATUS_OK,
        Ok(Err(error)) => {
            set_last_error(error.to_string());
            match error {
                QscError::InvalidArgument(_) => QSC_STATUS_INVALID_ARGUMENT,
                QscError::AllocationFailed(_) => QSC_STATUS_ALLOCATION_FAILED,
            }
        }
        Err(_) => {
            set_last_error("panic crossed qsim_core FFI boundary");
            QSC_STATUS_PANIC
        }
    }
}

fn clear_last_error() {
    LAST_ERROR.with(|slot| slot.borrow_mut().clear());
}

fn set_last_error(message: impl Into<String>) {
    LAST_ERROR.with(|slot| *slot.borrow_mut() = message.into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_create_apply_and_export() {
        let mut handle = ptr::null_mut();
        assert_eq!(qsc_state_new_zero(2, &mut handle), QSC_STATUS_OK);
        assert!(!handle.is_null());
        assert_eq!(qsc_apply_x(handle, 0), QSC_STATUS_OK);
        assert_eq!(qsc_apply_cx(handle, 0, 1), QSC_STATUS_OK);

        let mut re = [0.0; 4];
        let mut im = [0.0; 4];
        assert_eq!(
            qsc_copy_state_into(handle, re.as_mut_ptr(), im.as_mut_ptr(), 4),
            QSC_STATUS_OK
        );
        assert_eq!(re, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(im, [0.0; 4]);
        qsc_state_free(handle);
    }

    #[test]
    fn ffi_reports_last_error() {
        let status = qsc_apply_x(ptr::null_mut(), 0);
        assert_eq!(status, QSC_STATUS_INVALID_ARGUMENT);
        let mut buffer = [0 as c_char; 128];
        let len = qsc_last_error(buffer.as_mut_ptr(), buffer.len());
        assert!(len > 0);
    }

    // ------------------------------------------------------------------
    // qsc_compile
    // ------------------------------------------------------------------

    fn compile_via_ffi(gates: &[Gate], n: usize) -> (i32, Vec<QscGate>) {
        let ffi_in: Vec<QscGate> = gates.iter().map(gate_to_ffi).collect();
        let mut out = vec![
            QscGate {
                kind: 0,
                qubits: [0; 3],
                params: [0.0; 2],
                matrix_re: [0.0; 16],
                matrix_im: [0.0; 16],
            };
            ffi_in.len()
        ];
        let mut out_len = 0usize;
        let status = qsc_compile(
            n,
            ffi_in.as_ptr(),
            ffi_in.len(),
            out.as_mut_ptr(),
            &mut out_len,
        );
        out.truncate(out_len);
        (status, out)
    }

    fn ffi_gate_round_trip(gate: &Gate) {
        let ffi = gate_to_ffi(gate);
        assert_eq!(gate_from_ffi(&ffi).expect("valid kind"), *gate);
    }

    #[test]
    fn ffi_gate_round_trip_all_kinds() {
        let matrix1 = [
            Complex::new(1.0, 0.0),
            Complex::new(0.0, 2.0),
            Complex::new(-3.0, 0.0),
            Complex::new(0.0, -4.0),
        ];
        let mut matrix2 = [Complex::new(0.0, 0.0); 16];
        for (i, m) in matrix2.iter_mut().enumerate() {
            *m = Complex::new(i as f64, -(i as f64));
        }
        let gates = [
            Gate::X { target: 0 },
            Gate::Y { target: 1 },
            Gate::Z { target: 2 },
            Gate::H { target: 3 },
            Gate::S { target: 0 },
            Gate::Sd { target: 1 },
            Gate::T { target: 2 },
            Gate::Td { target: 3 },
            Gate::Sx { target: 0 },
            Gate::Sy { target: 1 },
            Gate::I { target: 2 },
            Gate::CH {
                control: 1,
                target: 3,
            },
            Gate::CCZ {
                control_a: 0,
                control_b: 2,
                target: 3,
            },
            Gate::Rx {
                target: 0,
                theta: 0.1,
            },
            Gate::Ry {
                target: 1,
                theta: -0.2,
            },
            Gate::Rz {
                target: 2,
                theta: 3.5,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::CY {
                control: 2,
                target: 3,
            },
            Gate::CZ {
                control: 0,
                target: 3,
            },
            Gate::Swap { a: 1, b: 2 },
            Gate::CCX {
                control_a: 0,
                control_b: 1,
                target: 2,
            },
            Gate::CSWAP {
                control: 0,
                a: 1,
                b: 2,
            },
            Gate::Matrix1 {
                target: 1,
                matrix: matrix1,
            },
            Gate::Matrix2 {
                q0: 0,
                q1: 1,
                matrix: matrix2,
            },
        ];
        for gate in &gates {
            ffi_gate_round_trip(gate);
        }
        // Matrix1/Matrix2 matrices survive the round trip element-wise.
        let matrix2_gate = gates
            .iter()
            .find(|gate| matches!(gate, Gate::Matrix2 { .. }))
            .expect("Matrix2 present");
        let m2 = match gate_from_ffi(&gate_to_ffi(matrix2_gate)).expect("valid") {
            Gate::Matrix2 { matrix, .. } => matrix,
            _ => panic!("expected Matrix2"),
        };
        assert_eq!(m2, matrix2);
    }

    #[test]
    fn ffi_compile_preserves_new_gate_kinds() {
        let gates = [
            Gate::Sx { target: 0 },
            Gate::Sy { target: 1 },
            Gate::I { target: 2 },
            Gate::CH {
                control: 0,
                target: 1,
            },
            Gate::CCZ {
                control_a: 0,
                control_b: 1,
                target: 2,
            },
        ];
        let (status, compiled) = compile_via_ffi(&gates, 3);
        assert_eq!(status, QSC_STATUS_OK);
        assert_eq!(compiled.len(), gates.len());
        assert_eq!(compiled[0].kind, QSC_GATE_SX);
        assert_eq!(compiled[0].qubits[0], 0);
        assert_eq!(compiled[1].kind, QSC_GATE_SY);
        assert_eq!(compiled[1].qubits[0], 1);
        assert_eq!(compiled[2].kind, QSC_GATE_I);
        assert_eq!(compiled[2].qubits[0], 2);
        assert_eq!(compiled[3].kind, QSC_GATE_CH);
        assert_eq!(&compiled[3].qubits[..2], &[0, 1]);
        assert_eq!(compiled[4].kind, QSC_GATE_CCZ);
        assert_eq!(&compiled[4].qubits[..3], &[0, 1, 2]);
        for (input, output) in gates.iter().zip(&compiled) {
            assert_eq!(&gate_from_ffi(output).expect("valid compiled gate"), input);
        }
    }

    #[test]
    fn ffi_boundary_catches_panic_and_recovers() {
        let status = ffi_boundary(|| panic!("synthetic boundary panic"));
        assert_eq!(status, QSC_STATUS_PANIC);
        let mut buffer = [0 as c_char; 128];
        let len = qsc_last_error(buffer.as_mut_ptr(), buffer.len());
        assert!(len > 0);

        // The thread remains usable after a caught panic.
        let mut handle = ptr::null_mut();
        assert_eq!(qsc_state_new_zero(2, &mut handle), QSC_STATUS_OK);
        assert!(!handle.is_null());
        assert_eq!(qsc_apply_x(handle, 0), QSC_STATUS_OK);
        qsc_state_free(handle);
    }

    #[test]
    fn ffi_failed_construction_does_not_break_later_calls() {
        // Largest representable state length: byte-size computation overflows
        // usize on every target word width, so construction must fail cleanly
        // with ALLOCATION_FAILED and never hand back a bogus handle.
        let max_qubits = (usize::BITS - 1) as usize;
        let mut handle = ptr::null_mut();
        let status = qsc_state_new_zero(max_qubits, &mut handle);
        assert_eq!(status, QSC_STATUS_ALLOCATION_FAILED);
        assert!(handle.is_null());

        // Subsequent legal construction/apply/export still works.
        assert_eq!(qsc_state_new_zero(1, &mut handle), QSC_STATUS_OK);
        assert!(!handle.is_null());
        assert_eq!(qsc_apply_h(handle, 0), QSC_STATUS_OK);
        let mut probs = [0.0; 2];
        assert_eq!(
            qsc_probabilities_into(handle, probs.as_mut_ptr(), probs.len()),
            QSC_STATUS_OK
        );
        assert!((probs[0] - 0.5).abs() < 1e-12 && (probs[1] - 0.5).abs() < 1e-12);
        qsc_state_free(handle);
    }

    #[test]
    fn ffi_compile_cancels_and_is_phase_exact() {
        let gates = [
            Gate::H { target: 0 },
            Gate::H { target: 0 },
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::CX {
                control: 0,
                target: 1,
            },
            Gate::Rz {
                target: 0,
                theta: 0.3,
            },
            Gate::Rz {
                target: 0,
                theta: 0.5,
            },
            Gate::X { target: 3 },
        ];
        let (status, compiled) = compile_via_ffi(&gates, 4);
        assert_eq!(status, QSC_STATUS_OK);
        // H·H and CX·CX cancel; Rz·Rz → single matrix gate; X passes through.
        assert_eq!(compiled.len(), 2);
        assert_eq!(compiled[1].kind, QSC_GATE_X);

        // Phase-exactness across the boundary: applying the compiled sequence
        // must reproduce the original state (through the C state API).
        let mut s_orig = ptr::null_mut();
        let mut s_comp = ptr::null_mut();
        assert_eq!(qsc_state_new_zero(4, &mut s_orig), QSC_STATUS_OK);
        assert_eq!(qsc_state_new_zero(4, &mut s_comp), QSC_STATUS_OK);
        for gate in &gates {
            assert_eq!(apply_gate_via_ffi(s_orig, gate), QSC_STATUS_OK);
        }
        for gate in &compiled {
            assert_eq!(
                apply_gate_via_ffi(s_comp, &gate_from_ffi(gate).unwrap()),
                QSC_STATUS_OK
            );
        }
        let mut re_a = [0.0; 16];
        let mut im_a = [0.0; 16];
        let mut re_b = [0.0; 16];
        let mut im_b = [0.0; 16];
        assert_eq!(
            qsc_copy_state_into(s_orig, re_a.as_mut_ptr(), im_a.as_mut_ptr(), 16),
            QSC_STATUS_OK
        );
        assert_eq!(
            qsc_copy_state_into(s_comp, re_b.as_mut_ptr(), im_b.as_mut_ptr(), 16),
            QSC_STATUS_OK
        );
        for i in 0..16 {
            assert!(
                (re_a[i] - re_b[i]).abs() < 1e-9 && (im_a[i] - im_b[i]).abs() < 1e-9,
                "amplitude {i}: orig ({}, {}), compiled ({}, {})",
                re_a[i],
                im_a[i],
                re_b[i],
                im_b[i]
            );
        }
        qsc_state_free(s_orig);
        qsc_state_free(s_comp);
    }

    fn apply_gate_via_ffi(state: *mut QscState, gate: &Gate) -> i32 {
        match gate {
            Gate::X { target } => qsc_apply_x(state, *target),
            Gate::Y { target } => qsc_apply_y(state, *target),
            Gate::Z { target } => qsc_apply_z(state, *target),
            Gate::H { target } => qsc_apply_h(state, *target),
            Gate::S { target } => qsc_apply_s(state, *target),
            Gate::Sd { target } => qsc_apply_sd(state, *target),
            Gate::T { target } => qsc_apply_t(state, *target),
            Gate::Td { target } => qsc_apply_td(state, *target),
            Gate::Sx { target } => qsc_apply_sx(state, *target),
            Gate::Sy { target } => qsc_apply_sy(state, *target),
            Gate::I { target } => qsc_apply_i(state, *target),
            Gate::Rx { target, theta } => qsc_apply_rx(state, *target, *theta),
            Gate::Ry { target, theta } => qsc_apply_ry(state, *target, *theta),
            Gate::Rz { target, theta } => qsc_apply_rz(state, *target, *theta),
            Gate::CX { control, target } => qsc_apply_cx(state, *control, *target),
            Gate::CY { control, target } => qsc_apply_cy(state, *control, *target),
            Gate::CZ { control, target } => qsc_apply_cz(state, *control, *target),
            Gate::CH { control, target } => qsc_apply_ch(state, *control, *target),
            Gate::Swap { a, b } => qsc_apply_swap(state, *a, *b),
            Gate::CCX {
                control_a,
                control_b,
                target,
            } => qsc_apply_ccx(state, *control_a, *control_b, *target),
            Gate::CSWAP { control, a, b } => qsc_apply_cswap(state, *control, *a, *b),
            Gate::CCZ {
                control_a,
                control_b,
                target,
            } => qsc_apply_ccz(state, *control_a, *control_b, *target),
            Gate::Matrix1 { target, matrix } => {
                let re: Vec<f64> = matrix.iter().map(|c| c.re).collect();
                let im: Vec<f64> = matrix.iter().map(|c| c.im).collect();
                qsc_apply_matrix1(state, *target, re.as_ptr(), im.as_ptr(), 4)
            }
            Gate::Matrix2 { q0, q1, matrix } => {
                let re: Vec<f64> = matrix.iter().map(|c| c.re).collect();
                let im: Vec<f64> = matrix.iter().map(|c| c.im).collect();
                qsc_apply_matrix2(state, *q0, *q1, re.as_ptr(), im.as_ptr(), 16)
            }
        }
    }

    #[test]
    fn ffi_compile_query_and_error_modes() {
        let gates = [Gate::H { target: 0 }, Gate::H { target: 0 }];
        let ffi_in: Vec<QscGate> = gates.iter().map(gate_to_ffi).collect();

        // Query mode: NULL out_gates returns the count only.
        let mut out_len = 99usize;
        let status = qsc_compile(
            1,
            ffi_in.as_ptr(),
            ffi_in.len(),
            ptr::null_mut(),
            &mut out_len,
        );
        assert_eq!(status, QSC_STATUS_OK);
        assert_eq!(out_len, 0);

        // Null input pointers → INVALID_ARGUMENT.
        let status = qsc_compile(1, ptr::null(), 2, ptr::null_mut(), &mut out_len);
        assert_eq!(status, QSC_STATUS_INVALID_ARGUMENT);

        // Unknown kind → INVALID_ARGUMENT with a message.
        let mut bad = gate_to_ffi(&Gate::H { target: 0 });
        bad.kind = 200;
        let mut out = [bad; 1];
        let status = qsc_compile(1, &bad, 1, out.as_mut_ptr(), &mut out_len);
        assert_eq!(status, QSC_STATUS_INVALID_ARGUMENT);
        let mut buffer = [0 as c_char; 128];
        let len = qsc_last_error(buffer.as_mut_ptr(), buffer.len());
        assert!(len > 0);

        // Qubit out of range → INVALID_ARGUMENT (validated by Circuit).
        let status = qsc_compile(
            1,
            ffi_in.as_ptr(),
            ffi_in.len(),
            ptr::null_mut(),
            &mut out_len,
        );
        assert_eq!(status, QSC_STATUS_OK);
        let h = gate_to_ffi(&Gate::H { target: 5 });
        let status = qsc_compile(1, &h, 1, out.as_mut_ptr(), &mut out_len);
        assert_eq!(status, QSC_STATUS_INVALID_ARGUMENT);
    }
}
