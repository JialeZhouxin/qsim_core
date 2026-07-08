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

