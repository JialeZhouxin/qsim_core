// Smoke test: C ABI compile exposure (AC1).
// Compile QAOA-style 4q via qsc_compile; compiled count <= original; applying
// original vs compiled sequences yields identical state (phase-exact).
#include "qsim_core.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>

static int fail_rc(int rc, const char *what) {
    if (rc == QSC_STATUS_OK)
        return 0;
    char buf[256];
    qsc_last_error(buf, sizeof buf);
    fprintf(stderr, "%s: rc=%d (%s)\n", what, rc, buf);
    return 1;
}

static void set_gate(QscGate *g, int kind, int q0, int q1, int q2, double theta) {
    g->kind = (uint8_t)kind;
    g->qubits[0] = (uint8_t)q0;
    g->qubits[1] = (uint8_t)q1;
    g->qubits[2] = (uint8_t)q2;
    g->params[0] = theta;
}

int main(void) {
    const size_t n = 4;
    /* QAOA-style: H all -> CX ladder -> RZ layer -> CX ladder -> RX layer */
    QscGate original[18] = {0};
    size_t i = 0;
    for (int q = 0; q < 4; q++) set_gate(&original[i++], QSC_GATE_H, q, 0, 0, 0.0);
    for (int q = 0; q < 3; q++) set_gate(&original[i++], QSC_GATE_CX, q, q + 1, 0, 0.0);
    const double rz[] = {0.7, 1.2, 0.5, 0.9};
    for (int q = 0; q < 4; q++) set_gate(&original[i++], QSC_GATE_RZ, q, 0, 0, rz[q]);
    for (int q = 0; q < 3; q++) set_gate(&original[i++], QSC_GATE_CX, q, q + 1, 0, 0.0);
    const double rx[] = {0.3, 0.6, 0.2, 1.1};
    for (int q = 0; q < 4; q++) set_gate(&original[i++], QSC_GATE_RX, q, 0, 0, rx[q]);
    const size_t len = i;

    /* query mode: size only */
    size_t out_len = 0;
    if (fail_rc(qsc_compile(n, original, len, NULL, &out_len), "qsc_compile query"))
        return 1;
    if (out_len > len) {
        fprintf(stderr, "compiled (%zu) longer than original (%zu)\n", out_len, len);
        return 1;
    }
    QscGate *compiled = (QscGate *)malloc(out_len * sizeof(QscGate));
    if (!compiled)
        return 1;
    if (fail_rc(qsc_compile(n, original, len, compiled, &out_len), "qsc_compile"))
        return 1;
    printf("compile: %zu gates -> %zu gates\n", len, out_len);

    /* apply original vs compiled, compare state vectors */
    QscState *s1 = NULL, *s2 = NULL;
    if (fail_rc(qsc_state_new_zero(n, &s1), "new_zero s1") ||
        fail_rc(qsc_state_new_zero(n, &s2), "new_zero s2"))
        return 1;
    const size_t dim = (size_t)1 << n;
    double re1[16] = {0}, im1[16] = {0}, re2[16] = {0}, im2[16] = {0};

    for (i = 0; i < len; i++) {
        const QscGate *g = &original[i];
        int rc = QSC_STATUS_OK;
        switch (g->kind) {
        case QSC_GATE_H: rc = qsc_apply_h(s1, g->qubits[0]); break;
        case QSC_GATE_CX: rc = qsc_apply_cx(s1, g->qubits[0], g->qubits[1]); break;
        case QSC_GATE_RZ: rc = qsc_apply_rz(s1, g->qubits[0], g->params[0]); break;
        case QSC_GATE_RX: rc = qsc_apply_rx(s1, g->qubits[0], g->params[0]); break;
        default: fprintf(stderr, "unexpected kind %d\n", g->kind); return 1;
        }
        if (fail_rc(rc, "apply original"))
            return 1;
    }
    for (i = 0; i < out_len; i++) {
        const QscGate *g = &compiled[i];
        int rc = QSC_STATUS_OK;
        switch (g->kind) {
        case QSC_GATE_H: rc = qsc_apply_h(s2, g->qubits[0]); break;
        case QSC_GATE_CX: rc = qsc_apply_cx(s2, g->qubits[0], g->qubits[1]); break;
        case QSC_GATE_RZ: rc = qsc_apply_rz(s2, g->qubits[0], g->params[0]); break;
        case QSC_GATE_RX: rc = qsc_apply_rx(s2, g->qubits[0], g->params[0]); break;
        case QSC_GATE_MATRIX1: rc = qsc_apply_matrix1(s2, g->qubits[0], g->matrix_re, g->matrix_im, 4); break;
        case QSC_GATE_MATRIX2: rc = qsc_apply_matrix2(s2, g->qubits[0], g->qubits[1], g->matrix_re, g->matrix_im, 16); break;
        default: fprintf(stderr, "unexpected kind %d\n", g->kind); return 1;
        }
        if (fail_rc(rc, "apply compiled"))
            return 1;
    }
    if (fail_rc(qsc_copy_state_into(s1, re1, im1, dim), "copy s1") ||
        fail_rc(qsc_copy_state_into(s2, re2, im2, dim), "copy s2"))
        return 1;
    for (i = 0; i < dim; i++) {
        if (fabs(re1[i] - re2[i]) > 1e-12 || fabs(im1[i] - im2[i]) > 1e-12) {
            fprintf(stderr, "state mismatch at %zu: (%f,%f) vs (%f,%f)\n",
                    i, re1[i], im1[i], re2[i], im2[i]);
            return 1;
        }
    }
    printf("phase-exact: original vs compiled states match (%zu amplitudes)\n", dim);
    printf("\nAll C compile smoke tests passed.\n");
    qsc_state_free(s1);
    qsc_state_free(s2);
    free(compiled);
    return 0;
}
