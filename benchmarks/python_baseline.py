from __future__ import annotations

import argparse
import csv
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

import numpy as np


@dataclass
class BenchResult:
    backend: str
    benchmark: str
    qubits: int
    depth: int
    gates: int
    elapsed_ms: float

    @property
    def throughput(self) -> float:
        return self.gates / (self.elapsed_ms / 1_000.0)


def main() -> None:
    args = parse_args()
    sizes = args.sizes
    if args.heavy and 24 not in sizes:
        sizes.append(24)

    results: list[BenchResult] = []
    for num_qubits in sizes:
        results.extend(run_micro_benchmarks(num_qubits, args.micro_depth))
        results.append(run_macro_benchmark(num_qubits, args.depth))

    print_results(results)
    if args.csv:
        write_csv(args.csv, results)
        print(f"\nwrote csv: {args.csv}")


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="NumPy baseline benchmarks for qsim_core")
    parser.add_argument("--sizes", default="12,16,20")
    parser.add_argument("--depth", type=int, default=20)
    parser.add_argument("--micro-depth", type=int, default=20)
    parser.add_argument("--heavy", action="store_true")
    parser.add_argument("--csv", type=Path)
    parsed = parser.parse_args()
    parsed.sizes = [int(value) for value in parsed.sizes.split(",") if value]
    return parsed


def run_micro_benchmarks(num_qubits: int, depth: int) -> list[BenchResult]:
    return [
        bench_1q_gate("x", num_qubits, depth, apply_x),
        bench_1q_gate("h", num_qubits, depth, apply_h),
        bench_1q_gate("rz", num_qubits, depth, lambda state, n, target: apply_rz(state, n, target, 0.125)),
        bench_2q_gate("cx", num_qubits, depth, apply_cx),
        bench_1q_gate("matrix1_h", num_qubits, depth, lambda state, n, target: apply_matrix1(state, n, target, h_matrix())),
        bench_2q_gate("matrix2_cx", num_qubits, depth, lambda state, n, control, target: apply_matrix2(state, n, control, target, cx_matrix())),
    ]


def bench_1q_gate(
    benchmark: str,
    num_qubits: int,
    depth: int,
    apply: Callable[[np.ndarray, int, int], None],
) -> BenchResult:
    state = zero_state(num_qubits)
    start = time.perf_counter()
    for _ in range(depth):
        for target in range(num_qubits):
            apply(state, num_qubits, target)
    elapsed_ms = (time.perf_counter() - start) * 1_000.0
    return BenchResult("numpy", benchmark, num_qubits, depth, depth * num_qubits, elapsed_ms)


def bench_2q_gate(
    benchmark: str,
    num_qubits: int,
    depth: int,
    apply: Callable[[np.ndarray, int, int, int], None],
) -> BenchResult:
    state = zero_state(num_qubits)
    start = time.perf_counter()
    for _ in range(depth):
        for control in range(num_qubits - 1):
            apply(state, num_qubits, control, control + 1)
    elapsed_ms = (time.perf_counter() - start) * 1_000.0
    return BenchResult("numpy", benchmark, num_qubits, depth, depth * (num_qubits - 1), elapsed_ms)


def run_macro_benchmark(num_qubits: int, depth: int) -> BenchResult:
    state = zero_state(num_qubits)
    start = time.perf_counter()
    for _ in range(depth):
        for target in range(num_qubits):
            apply_h(state, num_qubits, target)
            apply_rz(state, num_qubits, target, 0.125)
        for control in range(num_qubits - 1):
            apply_cx(state, num_qubits, control, control + 1)
    elapsed_ms = (time.perf_counter() - start) * 1_000.0
    gates = depth * ((2 * num_qubits) + (num_qubits - 1))
    return BenchResult("numpy", "macro_h_rz_cx", num_qubits, depth, gates, elapsed_ms)


def zero_state(num_qubits: int) -> np.ndarray:
    state = np.zeros(1 << num_qubits, dtype=np.complex128)
    state[0] = 1.0
    return state


def axis_for(num_qubits: int, target: int) -> int:
    return num_qubits - 1 - target


def target_view(state: np.ndarray, num_qubits: int, target: int) -> np.ndarray:
    tensor = state.reshape((2,) * num_qubits)
    return np.moveaxis(tensor, axis_for(num_qubits, target), 0)


def apply_x(state: np.ndarray, num_qubits: int, target: int) -> None:
    view = target_view(state, num_qubits, target)
    zero = view[0].copy()
    view[0] = view[1]
    view[1] = zero


def apply_h(state: np.ndarray, num_qubits: int, target: int) -> None:
    view = target_view(state, num_qubits, target)
    zero = view[0].copy()
    one = view[1].copy()
    inv = 1.0 / np.sqrt(2.0)
    view[0] = (zero + one) * inv
    view[1] = (zero - one) * inv


def apply_rz(state: np.ndarray, num_qubits: int, target: int, theta: float) -> None:
    view = target_view(state, num_qubits, target)
    half = theta * 0.5
    view[0] *= np.cos(half) - 1j * np.sin(half)
    view[1] *= np.cos(half) + 1j * np.sin(half)


def apply_cx(state: np.ndarray, num_qubits: int, control: int, target: int) -> None:
    control_mask = 1 << control
    target_mask = 1 << target
    indices = np.arange(state.size)
    left = indices[(indices & control_mask != 0) & (indices & target_mask == 0)]
    right = left | target_mask
    tmp = state[left].copy()
    state[left] = state[right]
    state[right] = tmp


def apply_matrix1(state: np.ndarray, num_qubits: int, target: int, matrix: np.ndarray) -> None:
    view = target_view(state, num_qubits, target)
    zero = view[0].copy()
    one = view[1].copy()
    view[0] = matrix[0, 0] * zero + matrix[0, 1] * one
    view[1] = matrix[1, 0] * zero + matrix[1, 1] * one


def apply_matrix2(
    state: np.ndarray,
    _num_qubits: int,
    q0: int,
    q1: int,
    matrix: np.ndarray,
) -> None:
    q0_mask = 1 << q0
    q1_mask = 1 << q1
    indices = np.arange(state.size)
    base = indices[(indices & q0_mask == 0) & (indices & q1_mask == 0)]
    grouped = np.vstack([base, base | q0_mask, base | q1_mask, base | q0_mask | q1_mask])
    values = state[grouped]
    out = matrix @ values
    state[grouped] = out


def h_matrix() -> np.ndarray:
    inv = 1.0 / np.sqrt(2.0)
    return np.array([[inv, inv], [inv, -inv]], dtype=np.complex128)


def cx_matrix() -> np.ndarray:
    return np.array(
        [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
        ],
        dtype=np.complex128,
    )


def print_results(results: list[BenchResult]) -> None:
    print(
        f"{'backend':<8} {'benchmark':<14} {'qubits':>6} {'depth':>7} "
        f"{'gates':>8} {'elapsed_ms':>12} {'gates/sec':>14}"
    )
    for result in results:
        print(
            f"{result.backend:<8} {result.benchmark:<14} {result.qubits:>6} "
            f"{result.depth:>7} {result.gates:>8} {result.elapsed_ms:>12.3f} "
            f"{result.throughput:>14.2f}"
        )


def write_csv(path: Path, results: list[BenchResult]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", newline="") as handle:
        writer = csv.writer(handle)
        writer.writerow(
            [
                "backend",
                "benchmark",
                "qubits",
                "depth",
                "gates",
                "elapsed_ms",
                "throughput_gates_per_sec",
            ]
        )
        for result in results:
            writer.writerow(
                [
                    result.backend,
                    result.benchmark,
                    result.qubits,
                    result.depth,
                    result.gates,
                    f"{result.elapsed_ms:.6f}",
                    f"{result.throughput:.6f}",
                ]
            )


if __name__ == "__main__":
    main()
