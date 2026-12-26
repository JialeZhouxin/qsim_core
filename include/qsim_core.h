#ifndef QSIM_CORE_H
#define QSIM_CORE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef _WIN32
#define QSIM_API __declspec(dllexport)
#else
#define QSIM_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

typedef struct QscState QscState;

enum {
    QSC_STATUS_OK = 0,
    QSC_STATUS_NULL_POINTER = 1,
    QSC_STATUS_INVALID_ARGUMENT = 2,
    QSC_STATUS_ALLOCATION_FAILED = 3,
    QSC_STATUS_PANIC = 4
};
/*
 * Error model:
 * - INVALID_ARGUMENT and ALLOCATION_FAILED are ordinary detectable failures
 *   (bad parameters, failed allocation). They are reported before a state
 *   operation mutates the state, and a failed constructor does not publish an
 *   output handle; the process and library remain usable.
 * - PANIC (release builds use unwind) means a catchable Rust panic crossed
 *   the FFI boundary and was converted to status code 4. The panic may have
 *   interrupted an in-progress update, and the FFI boundary does not roll
 *   back: the affected QscState may be partially updated or inconsistent.
 *   Release it with qsc_state_free() and construct a fresh state before
 *   continuing; do not assume rollback after QSC_STATUS_PANIC.
 * - Process aborts, stack overflows, or allocation aborts that cannot unwind
 *   are system-level termination and are not recoverable through the ABI.
 * qsc_last_error() returns the message for the most recent failure.
 */

typedef struct QscGate {
    uint8_t kind;      /* QSC_GATE_* */
    uint8_t qubits[3]; /* 1..3 qubit indices per kind */
    double params[2];  /* theta for Rx/Ry/Rz; unused elsewhere */
    double matrix_re[16]; /* Matrix1: first 4 entries; Matrix2: all 16 */
    double matrix_im[16]; /* same */
} QscGate;

enum {
    QSC_GATE_X = 1,
    QSC_GATE_Y = 2,
    QSC_GATE_Z = 3,
    QSC_GATE_H = 4,
    QSC_GATE_S = 5,
    QSC_GATE_SD = 6,
    QSC_GATE_T = 7,
    QSC_GATE_TD = 8,
    QSC_GATE_RX = 9,
    QSC_GATE_RY = 10,
    QSC_GATE_RZ = 11,
    QSC_GATE_CX = 12,
    QSC_GATE_CY = 13,
    QSC_GATE_CZ = 14,
    QSC_GATE_SWAP = 15,
    QSC_GATE_CCX = 16,
    QSC_GATE_CSWAP = 17,
    QSC_GATE_MATRIX1 = 18,
    QSC_GATE_MATRIX2 = 19,
    QSC_GATE_SX = 20,
    QSC_GATE_SY = 21,
    QSC_GATE_I = 22,
    QSC_GATE_CH = 23,
    QSC_GATE_CCZ = 24
};

QSIM_API int qsc_compile(
    size_t num_qubits,
    const QscGate *gates,
    size_t len,
    QscGate *out_gates, /* capacity >= len; NULL = query mode */
    size_t *out_len);   /* out: actual compiled count */

QSIM_API size_t qsc_last_error(char *buffer, size_t buffer_len);

QSIM_API int qsc_estimate_memory_usage(size_t num_qubits, size_t *out_bytes);

QSIM_API int qsc_state_new_zero(size_t num_qubits, QscState **out_state);
QSIM_API int qsc_state_from_buffers_copy(
    size_t num_qubits,
    const double *reals,
    const double *imags,
    size_t len,
    bool validate_norm,
    QscState **out_state);
QSIM_API void qsc_state_free(QscState *state);

QSIM_API int qsc_apply_x(QscState *state, size_t target);
QSIM_API int qsc_apply_y(QscState *state, size_t target);
QSIM_API int qsc_apply_z(QscState *state, size_t target);
QSIM_API int qsc_apply_h(QscState *state, size_t target);
QSIM_API int qsc_apply_s(QscState *state, size_t target);
QSIM_API int qsc_apply_sd(QscState *state, size_t target);
QSIM_API int qsc_apply_t(QscState *state, size_t target);
QSIM_API int qsc_apply_td(QscState *state, size_t target);
QSIM_API int qsc_apply_sx(QscState *state, size_t target);
QSIM_API int qsc_apply_sy(QscState *state, size_t target);
QSIM_API int qsc_apply_i(QscState *state, size_t target);
QSIM_API int qsc_apply_rx(QscState *state, size_t target, double theta);
QSIM_API int qsc_apply_ry(QscState *state, size_t target, double theta);
QSIM_API int qsc_apply_rz(QscState *state, size_t target, double theta);
QSIM_API int qsc_apply_cx(QscState *state, size_t control, size_t target);
QSIM_API int qsc_apply_cz(QscState *state, size_t control, size_t target);
QSIM_API int qsc_apply_cy(QscState *state, size_t control, size_t target);
QSIM_API int qsc_apply_ch(QscState *state, size_t control, size_t target);
QSIM_API int qsc_apply_swap(QscState *state, size_t a, size_t b);
QSIM_API int qsc_apply_ccx(QscState *state, size_t control_a, size_t control_b, size_t target);
QSIM_API int qsc_apply_cswap(QscState *state, size_t control, size_t a, size_t b);
QSIM_API int qsc_apply_ccz(QscState *state, size_t control_a, size_t control_b, size_t target);
QSIM_API int qsc_apply_matrix1(
    QscState *state,
    size_t target,
    const double *matrix_re,
    const double *matrix_im,
    size_t len);
QSIM_API int qsc_apply_matrix2(
    QscState *state,
    size_t q0,
    size_t q1,
    const double *matrix_re,
    const double *matrix_im,
    size_t len);

QSIM_API int qsc_probabilities_into(const QscState *state, double *out, size_t len);
QSIM_API int qsc_copy_state_into(
    const QscState *state,
    double *re_out,
    double *im_out,
    size_t len);
QSIM_API int qsc_collapse_qubit(
    QscState *state,
    size_t qubit,
    double u,
    uint8_t *out_outcome,
    double *out_probability);

#ifdef __cplusplus
}
#endif

#endif

