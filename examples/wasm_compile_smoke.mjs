// Smoke test: WASM compile exposure (AC2).
// Round-trip gates → compile → gates; count never grows; applying original vs
// compiled sequences yields identical state (phase-exact).
import { initSync, QsimState, QsimGate, compile } from '../pkg/qsim_core.js';
import assert from 'assert';
import { readFileSync } from 'fs';
import { fileURLToPath } from 'url';
import { dirname, join } from 'path';

const __dirname = dirname(fileURLToPath(import.meta.url));
initSync({ module: readFileSync(join(__dirname, '..', 'pkg', 'qsim_core_bg.wasm')) });

// QAOA-style 4q: H on all → CX ladder → RZ layer → CX ladder → RX layer.
const gate = (kind, targets, params = []) =>
    new QsimGate(kind, targets, params, [], []);
const original = [
    gate('h', [0]), gate('h', [1]), gate('h', [2]), gate('h', [3]),
    gate('cx', [0, 1]), gate('cx', [1, 2]), gate('cx', [2, 3]),
    gate('rz', [0], [0.7]), gate('rz', [1], [1.2]), gate('rz', [2], [0.5]), gate('rz', [3], [0.9]),
    gate('cx', [0, 1]), gate('cx', [1, 2]), gate('cx', [2, 3]),
    gate('rx', [0], [0.3]), gate('rx', [1], [0.6]), gate('rx', [2], [0.2]), gate('rx', [3], [1.1]),
];

const s0 = new QsimState(4);
applyAll(s0, original);
const compiled = compile(4, original);
assert.ok(
    compiled.length <= original.length,
    `compiled (${compiled.length}) longer than original (${original.length})`
);
console.log(`compile: ${original.length} gates -> ${compiled.length} gates`);

// Round-trip sanity: every compiled gate has a kind and targets.
for (const g of compiled) {
    assert.ok(typeof g.kind === 'string' && g.kind.length > 0, 'missing kind');
    assert.ok(g.targets.length >= 1, `missing targets for ${g.kind}`);
}

// Apply original vs compiled → state vectors must match exactly.
// NOTE: compile() consumes its input gates (wasm-bindgen moves ownership),
// so the original sequence must be applied BEFORE compiling.
function applyAll(state, gates) {
    for (const g of gates) {
        const [a, b, c] = g.targets;
        const params = g.params ?? [];
        switch (g.kind) {
            case 'h': state.apply_h(a); break;
            case 'rx': state.apply_rx(a, params[0]); break;
            case 'rz': state.apply_rz(a, params[0]); break;
            case 'cx': state.apply_cx(a, b); break;
            case 'matrix1': state.apply_matrix1(a, g.matrix_re ?? [], g.matrix_im ?? []); break;
            case 'matrix2': state.apply_matrix2(a, b, g.matrix_re ?? [], g.matrix_im ?? []); break;
            default: throw new Error(`unexpected kind ${g.kind}`);
        }
    }
}
const s2 = new QsimState(4);
applyAll(s2, compiled);
const re1 = s0.state_reals(), im1 = s0.state_imags();
const re2 = s2.state_reals(), im2 = s2.state_imags();
for (let i = 0; i < re1.length; i++) {
    assert.ok(Math.abs(re1[i] - re2[i]) < 1e-12, `re[${i}] ${re1[i]} != ${re2[i]}`);
    assert.ok(Math.abs(im1[i] - im2[i]) < 1e-12, `im[${i}] ${im1[i]} != ${im2[i]}`);
}
console.log('phase-exact: original vs compiled states match (16 amplitudes)');
console.log('\nAll WASM compile smoke tests passed.');
