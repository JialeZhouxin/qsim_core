import { initSync, QsimGate, QsimState, compile } from '../pkg/qsim_core.js';
import assert from 'assert';
import { readFileSync } from 'fs';
import { fileURLToPath } from 'url';
import { dirname, join } from 'path';

const __dirname = dirname(fileURLToPath(import.meta.url));
const wasmPath = join(__dirname, '..', 'pkg', 'qsim_core_bg.wasm');
const wasmBuffer = readFileSync(wasmPath);
initSync({ module: wasmBuffer });  // Node.js: load wasm synchronously (no fetch)

// SC2: Bell state probabilities (f64 tolerance)
const s = new QsimState(2);
s.apply_h(0);
s.apply_cx(0, 1);
const probs = s.probabilities();
const expectedProbs = [0.5, 0, 0, 0.5];
for (let i = 0; i < 4; i++) {
    assert.ok(
        Math.abs(probs[i] - expectedProbs[i]) < 1e-12,
        `probs[${i}] = ${probs[i]}, expected ${expectedProbs[i]}`
    );
}
console.log('SC2 pass: probabilities =', Array.from(probs));

// SC3: State vector SoA (f64 tolerance)
const re = s.state_reals();
const im = s.state_imags();
const sqrt2_inv = Math.SQRT1_2;
const expectedRe = [sqrt2_inv, 0, 0, sqrt2_inv];
const expectedIm = [0, 0, 0, 0];
for (let i = 0; i < 4; i++) {
    assert.ok(
        Math.abs(re[i] - expectedRe[i]) < 1e-12,
        `re[${i}] = ${re[i]}, expected ${expectedRe[i]}`
    );
    assert.ok(
        Math.abs(im[i] - expectedIm[i]) < 1e-12,
        `im[${i}] = ${im[i]}, expected ${expectedIm[i]}`
    );
}
console.log('SC3 pass: state_reals =', Array.from(re), 'state_imags =', Array.from(im));

// SC4: collapse_qubit returns {outcome, probability}
const result = s.collapse_qubit(0, 0.3);  // u < 0.5 → outcome 0
assert.equal(result.outcome, 0);
assert.ok(result.probability > 0 && result.probability <= 1, `probability = ${result.probability}`);
console.log('SC4 pass: collapse_qubit(0, 0.3) → outcome =', result.outcome, 'probability =', result.probability);

// SC5: error propagation — apply_h(10) on 2-qubit state throws
assert.throws(
    () => s.apply_h(10),
    /qubit index is out of range/
);
console.log('SC5 pass: apply_h(10) throws "qubit index is out of range"');

// SC6: five newer gates (Sx, Sy, I, CH, CCZ) on QsimState.
const g = new QsimState(3);
g.apply_sx(0);
g.apply_sy(1);
g.apply_i(2);
g.apply_ch(0, 1);
g.apply_ccz(0, 1, 2);
const gProbs = g.probabilities();
const expectedGProbs = [0.25, 0.5, 0.25, 0, 0, 0, 0, 0];
for (let i = 0; i < 8; i++) {
    assert.ok(
        Math.abs(gProbs[i] - expectedGProbs[i]) < 1e-12,
        `probs[${i}] = ${gProbs[i]}, expected ${expectedGProbs[i]}`
    );
}
console.log('SC6 pass: Sx/Sy/I/CH/CCZ probabilities =', Array.from(gProbs));

// SC6b: CCZ phase on |111>.
const ccz = new QsimState(3);
ccz.apply_x(0);
ccz.apply_x(1);
ccz.apply_x(2);
ccz.apply_ccz(0, 1, 2);
const cczRe = ccz.state_reals();
assert.ok(Math.abs(cczRe[7] + 1) < 1e-12, `CCZ |111> real = ${cczRe[7]}, expected -1`);
console.log('SC6b pass: CCZ |111> real =', cczRe[7]);

// SC7: five newer gates round-trip JS -> Rust -> compiled JS.
const compiled = compile(3, [
    new QsimGate('sx', [0], [], [], []),
    new QsimGate('sy', [1], [], [], []),
    new QsimGate('i', [2], [], [], []),
    new QsimGate('ch', [0, 1], [], [], []),
    new QsimGate('ccz', [0, 1, 2], [], [], []),
]);
assert.equal(compiled.length, 5, `compiled length = ${compiled.length}`);
const expectedKinds = ['sx', 'sy', 'i', 'ch', 'ccz'];
const expectedTargets = [[0], [1], [2], [0, 1], [0, 1, 2]];
for (let i = 0; i < expectedKinds.length; i++) {
    assert.equal(compiled[i].kind, expectedKinds[i], `gate ${i} kind`);
    assert.deepEqual(
        Array.from(compiled[i].targets),
        expectedTargets[i],
        `gate ${i} targets`
    );
}
console.log('SC7 pass: five gates round-tripped through compile =', compiled.map((x) => x.kind));

console.log('\nAll smoke tests passed.');
