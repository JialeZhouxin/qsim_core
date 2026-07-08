use std::cell::RefCell;
use std::ffi::c_char;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use crate::{Complex, QscError, QscResult, State, estimate_memory_usage};

pub const QSC_STATUS_OK: i32 = 0;
pub const QSC_STATUS_NULL_POINTER: i32 = 1;
pub const QSC_STATUS_INVALID_ARGUMENT: i32 = 2;
pub const QSC_STATUS_ALLOCATION_FAILED: i32 = 3;
pub const QSC_STATUS_PANIC: i32 = 4;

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
pub extern "C" fn qsc_apply_ccx(state: *mut QscState, control_a: usize, control_b: usize, target: usize) -> i32 {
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
        let mut buffer = [0i8; 128];
        let len = qsc_last_error(buffer.as_mut_ptr(), buffer.len());
        assert!(len > 0);
    }
}
