/* C ABI smoke test: header constants 20..24, qsc_compile with the new gate
 * kinds, direct apply calls, and recoverable construction failure followed by
 * a legal call. Build against the qsim_core shared/static library. */

#include <limits.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "qsim_core.h"

static int failures = 0;

#define CHECK(cond, msg)                                                       \
    do {                                                                       \
        if (!(cond)) {                                                         \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, msg);      \
            failures++;                                                        \
        }                                                                      \
    } while (0)

static QscGate make_gate(uint8_t kind) {
    QscGate gate;
    memset(&gate, 0, sizeof(gate));
    gate.kind = kind;
    return gate;
}

static void test_gate_constants(void) {
    CHECK(QSC_GATE_SX == 20, "QSC_GATE_SX must be 20");
    CHECK(QSC_GATE_SY == 21, "QSC_GATE_SY must be 21");
    CHECK(QSC_GATE_I == 22, "QSC_GATE_I must be 22");
    CHECK(QSC_GATE_CH == 23, "QSC_GATE_CH must be 23");
    CHECK(QSC_GATE_CCZ == 24, "QSC_GATE_CCZ must be 24");
}

static void test_compile_new_gates(void) {
    QscGate in[5] = {
        make_gate(QSC_GATE_SX),
        make_gate(QSC_GATE_SY),
        make_gate(QSC_GATE_I),
        make_gate(QSC_GATE_CH),
        make_gate(QSC_GATE_CCZ),
    };
    in[0].qubits[0] = 0;
    in[1].qubits[0] = 1;
    in[2].qubits[0] = 2;
    in[3].qubits[0] = 0;
    in[3].qubits[1] = 1;
    in[4].qubits[0] = 0;
    in[4].qubits[1] = 1;
    in[4].qubits[2] = 2;

    size_t out_len = 99;
    int status = qsc_compile(3, in, 5, NULL, &out_len);
    CHECK(status == QSC_STATUS_OK, "qsc_compile query mode failed");
    CHECK(out_len == 5, "query mode must report 5 compiled gates");

    QscGate out[5];
    memset(out, 0, sizeof(out));
    status = qsc_compile(3, in, 5, out, &out_len);
    CHECK(status == QSC_STATUS_OK, "qsc_compile output mode failed");
    CHECK(out_len == 5, "compiled gate count changed");
    if (out_len == 5) {
        CHECK(out[0].kind == QSC_GATE_SX && out[0].qubits[0] == 0,
              "sx round trip mismatch");
        CHECK(out[1].kind == QSC_GATE_SY && out[1].qubits[0] == 1,
              "sy round trip mismatch");
        CHECK(out[2].kind == QSC_GATE_I && out[2].qubits[0] == 2,
              "i round trip mismatch");
        CHECK(out[3].kind == QSC_GATE_CH && out[3].qubits[0] == 0 &&
                  out[3].qubits[1] == 1,
              "ch round trip mismatch");
        CHECK(out[4].kind == QSC_GATE_CCZ && out[4].qubits[0] == 0 &&
                  out[4].qubits[1] == 1 && out[4].qubits[2] == 2,
              "ccz round trip mismatch");
    }

    /* Out-of-range qubit on a new gate kind must be rejected. */
    QscGate bad = make_gate(QSC_GATE_CCZ);
    bad.qubits[0] = 0;
    bad.qubits[1] = 1;
    bad.qubits[2] = 9;
    status = qsc_compile(3, &bad, 1, out, &out_len);
    CHECK(status == QSC_STATUS_INVALID_ARGUMENT,
          "out-of-range ccz must be INVALID_ARGUMENT");
}

static void test_apply_new_gates(void) {
    QscState *state = NULL;
    CHECK(qsc_state_new_zero(3, &state) == QSC_STATUS_OK,
          "state creation failed");
    if (state == NULL) {
        return;
    }
    CHECK(qsc_apply_sx(state, 0) == QSC_STATUS_OK, "apply_sx failed");
    CHECK(qsc_apply_sy(state, 1) == QSC_STATUS_OK, "apply_sy failed");
    CHECK(qsc_apply_i(state, 2) == QSC_STATUS_OK, "apply_i failed");
    CHECK(qsc_apply_ch(state, 0, 1) == QSC_STATUS_OK, "apply_ch failed");
    CHECK(qsc_apply_ccz(state, 0, 1, 2) == QSC_STATUS_OK, "apply_ccz failed");

    double probs[8] = {0};
    CHECK(qsc_probabilities_into(state, probs, 8) == QSC_STATUS_OK,
          "probabilities_into failed");
    const double expected[8] = {0.25, 0.5, 0.25, 0.0, 0.0, 0.0, 0.0, 0.0};
    for (int i = 0; i < 8; i++) {
        CHECK(fabs(probs[i] - expected[i]) < 1e-12, "unexpected probability");
    }
    qsc_state_free(state);

    /* CCZ must flip the sign of |111> (all three qubits set). */
    CHECK(qsc_state_new_zero(3, &state) == QSC_STATUS_OK,
          "state creation failed");
    if (state == NULL) {
        return;
    }
    CHECK(qsc_apply_x(state, 0) == QSC_STATUS_OK, "apply_x(0) failed");
    CHECK(qsc_apply_x(state, 1) == QSC_STATUS_OK, "apply_x(1) failed");
    CHECK(qsc_apply_x(state, 2) == QSC_STATUS_OK, "apply_x(2) failed");
    CHECK(qsc_apply_ccz(state, 0, 1, 2) == QSC_STATUS_OK, "apply_ccz failed");
    double re[8] = {0};
    double im[8] = {0};
    CHECK(qsc_copy_state_into(state, re, im, 8) == QSC_STATUS_OK,
          "copy_state_into failed");
    CHECK(fabs(re[7] + 1.0) < 1e-12 && fabs(im[7]) < 1e-12,
          "ccz did not apply -1 phase to |111>");
    qsc_state_free(state);
}

static void test_construction_failure_recovery(void) {
    QscState *state = NULL;
    const size_t max_qubits = sizeof(size_t) * CHAR_BIT - 1;
    int status = qsc_state_new_zero(max_qubits, &state);
    CHECK(status == QSC_STATUS_ALLOCATION_FAILED,
          "largest representable state must fail with ALLOCATION_FAILED");
    CHECK(state == NULL, "failed construction must not write out_state");

    char err[256] = {0};
    size_t err_len = qsc_last_error(err, sizeof(err));
    CHECK(err_len > 0 && err[0] != '\0',
          "failed construction must record last_error");

    /* A subsequent legal call must still succeed. */
    CHECK(qsc_state_new_zero(1, &state) == QSC_STATUS_OK,
          "legal construction after failure failed");
    if (state == NULL) {
        return;
    }
    CHECK(qsc_apply_h(state, 0) == QSC_STATUS_OK, "apply_h failed");
    double probs[2] = {0};
    CHECK(qsc_probabilities_into(state, probs, 2) == QSC_STATUS_OK,
          "probabilities_into failed");
    CHECK(fabs(probs[0] - 0.5) < 1e-12 && fabs(probs[1] - 0.5) < 1e-12,
          "unexpected H probabilities");
    qsc_state_free(state);
}

int main(void) {
    test_gate_constants();
    test_compile_new_gates();
    test_apply_new_gates();
    test_construction_failure_recovery();
    if (failures != 0) {
        fprintf(stderr, "%d C ABI check(s) failed\n", failures);
        return 1;
    }
    printf("C ABI smoke tests passed\n");
    return 0;
}
