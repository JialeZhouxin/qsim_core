from __future__ import annotations

import ctypes
import os
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable, Sequence


class QsimCoreError(RuntimeError):
    pass


def _library_names() -> list[str]:
    if sys.platform.startswith("win"):
        return ["qsim_core.dll"]
    if sys.platform == "darwin":
        return ["libqsim_core.dylib"]
    return ["libqsim_core.so"]


def _load_library() -> ctypes.CDLL:
    explicit = os.environ.get("QSIM_CORE_LIB")
    if explicit:
        return ctypes.CDLL(explicit)

    here = Path(__file__).resolve()
    candidates: list[Path] = []
    for parent in [here.parent, *here.parents]:
        for name in _library_names():
            candidates.append(parent / name)
            candidates.append(parent / "target" / "debug" / name)
            candidates.append(parent / "target" / "release" / name)

    for candidate in candidates:
        if candidate.exists():
            return ctypes.CDLL(str(candidate))

    names = ", ".join(_library_names())
    raise QsimCoreError(
        f"could not find qsim_core shared library ({names}); set QSIM_CORE_LIB"
    )


_lib = _load_library()

_OK = 0

_lib.qsc_last_error.argtypes = [ctypes.c_char_p, ctypes.c_size_t]
_lib.qsc_last_error.restype = ctypes.c_size_t
_lib.qsc_estimate_memory_usage.argtypes = [ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
_lib.qsc_estimate_memory_usage.restype = ctypes.c_int
_lib.qsc_state_new_zero.argtypes = [ctypes.c_size_t, ctypes.POINTER(ctypes.c_void_p)]
_lib.qsc_state_new_zero.restype = ctypes.c_int
_lib.qsc_state_from_buffers_copy.argtypes = [
    ctypes.c_size_t,
    ctypes.POINTER(ctypes.c_double),
    ctypes.POINTER(ctypes.c_double),
    ctypes.c_size_t,
    ctypes.c_bool,
    ctypes.POINTER(ctypes.c_void_p),
]
_lib.qsc_state_from_buffers_copy.restype = ctypes.c_int
_lib.qsc_state_free.argtypes = [ctypes.c_void_p]
_lib.qsc_state_free.restype = None

for _name in ("x", "y", "z", "h", "s", "t"):
    fn = getattr(_lib, f"qsc_apply_{_name}")
    fn.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
    fn.restype = ctypes.c_int

for _name in ("sx", "sy", "i"):
    fn = getattr(_lib, f"qsc_apply_{_name}")
    fn.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
    fn.restype = ctypes.c_int

for _name in ("rx", "ry", "rz"):
    fn = getattr(_lib, f"qsc_apply_{_name}")
    fn.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_double]
    fn.restype = ctypes.c_int

fn = getattr(_lib, "qsc_apply_ch")
fn.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_size_t]
fn.restype = ctypes.c_int

for _name in ("ccx", "cswap"):
    fn = getattr(_lib, f"qsc_apply_{_name}")
    fn.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_size_t, ctypes.c_size_t]
    fn.restype = ctypes.c_int

for _name in ("cx", "cz", "swap"):
    fn = getattr(_lib, f"qsc_apply_{_name}")
    fn.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_size_t]
    fn.restype = ctypes.c_int

fn = getattr(_lib, "qsc_apply_ccz")
fn.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_size_t, ctypes.c_size_t]
fn.restype = ctypes.c_int

_lib.qsc_apply_matrix1.argtypes = [
    ctypes.c_void_p,
    ctypes.c_size_t,
    ctypes.POINTER(ctypes.c_double),
    ctypes.POINTER(ctypes.c_double),
    ctypes.c_size_t,
]
_lib.qsc_apply_matrix1.restype = ctypes.c_int
_lib.qsc_apply_matrix2.argtypes = [
    ctypes.c_void_p,
    ctypes.c_size_t,
    ctypes.c_size_t,
    ctypes.POINTER(ctypes.c_double),
    ctypes.POINTER(ctypes.c_double),
    ctypes.c_size_t,
]
_lib.qsc_apply_matrix2.restype = ctypes.c_int
_lib.qsc_probabilities_into.argtypes = [
    ctypes.c_void_p,
    ctypes.POINTER(ctypes.c_double),
    ctypes.c_size_t,
]
_lib.qsc_probabilities_into.restype = ctypes.c_int
_lib.qsc_copy_state_into.argtypes = [
    ctypes.c_void_p,
    ctypes.POINTER(ctypes.c_double),
    ctypes.POINTER(ctypes.c_double),
    ctypes.c_size_t,
]
_lib.qsc_copy_state_into.restype = ctypes.c_int
_lib.qsc_collapse_qubit.argtypes = [
    ctypes.c_void_p,
    ctypes.c_size_t,
    ctypes.c_double,
    ctypes.POINTER(ctypes.c_uint8),
    ctypes.POINTER(ctypes.c_double),
]
_lib.qsc_collapse_qubit.restype = ctypes.c_int


def _last_error() -> str:
    needed = _lib.qsc_last_error(None, 0)
    if needed == 0:
        return "qsim_core call failed"
    buffer = ctypes.create_string_buffer(needed + 1)
    _lib.qsc_last_error(buffer, len(buffer))
    return buffer.value.decode("utf-8", errors="replace")


def _check(status: int) -> None:
    if status != _OK:
        raise QsimCoreError(_last_error())


def estimate_memory_usage(num_qubits: int) -> int:
    out = ctypes.c_size_t()
    _check(_lib.qsc_estimate_memory_usage(num_qubits, ctypes.byref(out)))
    return int(out.value)


@dataclass(frozen=True)
class Gate:
    name: str
    targets: tuple[int, ...]
    theta: float | None = None
    matrix_re: tuple[float, ...] | None = None
    matrix_im: tuple[float, ...] | None = None

    @staticmethod
    def x(target: int) -> "Gate":
        return Gate("x", (target,))

    @staticmethod
    def y(target: int) -> "Gate":
        return Gate("y", (target,))

    @staticmethod
    def z(target: int) -> "Gate":
        return Gate("z", (target,))

    @staticmethod
    def h(target: int) -> "Gate":
        return Gate("h", (target,))

    @staticmethod
    def s(target: int) -> "Gate":
        return Gate("s", (target,))

    @staticmethod
    def sd(target: int) -> "Gate":
        return Gate("sd", (target,))

    @staticmethod
    def t(target: int) -> "Gate":
        return Gate("t", (target,))

    @staticmethod
    def td(target: int) -> "Gate":
        return Gate("td", (target,))

    @staticmethod
    def sx(target: int) -> "Gate":
        return Gate("sx", (target,))

    @staticmethod
    def sy(target: int) -> "Gate":
        return Gate("sy", (target,))

    @staticmethod
    def i(target: int) -> "Gate":
        return Gate("i", (target,))

    @staticmethod
    def ch(control: int, target: int) -> "Gate":
        return Gate("ch", (control, target))

    @staticmethod
    def ccz(control_a: int, control_b: int, target: int) -> "Gate":
        return Gate("ccz", (control_a, control_b, target))

    @staticmethod
    def rx(target: int, theta: float) -> "Gate":
        return Gate("rx", (target,), theta=theta)

    @staticmethod
    def ry(target: int, theta: float) -> "Gate":
        return Gate("ry", (target,), theta=theta)

    @staticmethod
    def rz(target: int, theta: float) -> "Gate":
        return Gate("rz", (target,), theta=theta)

    @staticmethod
    def cx(control: int, target: int) -> "Gate":
        return Gate("cx", (control, target))

    @staticmethod
    def cz(control: int, target: int) -> "Gate":
        return Gate("cz", (control, target))

    @staticmethod
    def cy(control: int, target: int) -> "Gate":
        return Gate("cy", (control, target))

    @staticmethod
    def swap(a: int, b: int) -> "Gate":
        return Gate("swap", (a, b))

    @staticmethod
    def ccx(control_a: int, control_b: int, target: int) -> "Gate":
        return Gate("ccx", (control_a, control_b, target))

    @staticmethod
    def cswap(control: int, a: int, b: int) -> "Gate":
        return Gate("cswap", (control, a, b))

    @staticmethod
    def matrix1(target: int, matrix: Sequence[complex]) -> "Gate":
        if len(matrix) != 4:
            raise ValueError("matrix1 expects 4 row-major complex values")
        return Gate(
            "matrix1",
            (target,),
            matrix_re=tuple(float(value.real) for value in matrix),
            matrix_im=tuple(float(value.imag) for value in matrix),
        )

    @staticmethod
    def matrix2(q0: int, q1: int, matrix: Sequence[complex]) -> "Gate":
        if len(matrix) != 16:
            raise ValueError("matrix2 expects 16 row-major complex values")
        return Gate(
            "matrix2",
            (q0, q1),
            matrix_re=tuple(float(value.real) for value in matrix),
            matrix_im=tuple(float(value.imag) for value in matrix),
        )


class State:
    def __init__(self, num_qubits: int):
        handle = ctypes.c_void_p()
        _check(_lib.qsc_state_new_zero(num_qubits, ctypes.byref(handle)))
        self._handle = handle
        self.num_qubits = num_qubits
        self.length = 1 << num_qubits

    @classmethod
    def from_buffers(
        cls,
        num_qubits: int,
        reals: Iterable[float],
        imags: Iterable[float],
        *,
        validate_norm: bool = False,
    ) -> "State":
        re_values = list(reals)
        im_values = list(imags)
        if len(re_values) != len(im_values):
            raise ValueError("reals and imags must have the same length")
        re_array = (ctypes.c_double * len(re_values))(*re_values)
        im_array = (ctypes.c_double * len(im_values))(*im_values)
        handle = ctypes.c_void_p()
        _check(
            _lib.qsc_state_from_buffers_copy(
                num_qubits,
                re_array,
                im_array,
                len(re_values),
                validate_norm,
                ctypes.byref(handle),
            )
        )
        instance = cls.__new__(cls)
        instance._handle = handle
        instance.num_qubits = num_qubits
        instance.length = 1 << num_qubits
        return instance

    def close(self) -> None:
        handle = getattr(self, "_handle", None)
        if handle:
            _lib.qsc_state_free(handle)
            self._handle = None

    def __del__(self) -> None:
        self.close()

    def __enter__(self) -> "State":
        return self

    def __exit__(self, *_exc: object) -> None:
        self.close()

    def apply_gate(self, gate: Gate) -> None:
        name = gate.name
        targets = gate.targets
        if name in {"x", "y", "z", "h", "s", "t", "sd", "td", "sx", "sy", "i"}:
            _check(getattr(_lib, f"qsc_apply_{name}")(self._require_handle(), targets[0]))
            return
        if name in {"rx", "ry", "rz"}:
            _check(
                getattr(_lib, f"qsc_apply_{name}")(
                    self._require_handle(), targets[0], float(gate.theta)
                )
            )
            return
        if name in {"cx", "cz", "cy", "swap", "ch"}:
            _check(
                getattr(_lib, f"qsc_apply_{name}")(
                    self._require_handle(), targets[0], targets[1]
                )
            )
            return
        if name in {"ccx", "cswap", "ccz"}:
            _check(
                getattr(_lib, f"qsc_apply_{name}")(
                    self._require_handle(), targets[0], targets[1], targets[2]
                )
            )
            return
        if name == "matrix1":
            re, im = _matrix_arrays(gate, 4)
            _check(_lib.qsc_apply_matrix1(self._require_handle(), targets[0], re, im, 4))
            return
        if name == "matrix2":
            re, im = _matrix_arrays(gate, 16)
            _check(
                _lib.qsc_apply_matrix2(self._require_handle(), targets[0], targets[1], re, im, 16)
            )
            return
        raise ValueError(f"unknown gate: {name}")

    def probabilities(self) -> list[float]:
        out = (ctypes.c_double * self.length)()
        _check(_lib.qsc_probabilities_into(self._require_handle(), out, self.length))
        return list(out)

    def state(self) -> tuple[list[float], list[float]]:
        re = (ctypes.c_double * self.length)()
        im = (ctypes.c_double * self.length)()
        _check(_lib.qsc_copy_state_into(self._require_handle(), re, im, self.length))
        return list(re), list(im)

    def collapse_qubit(self, qubit: int, u: float) -> tuple[int, float]:
        outcome = ctypes.c_uint8()
        probability = ctypes.c_double()
        _check(
            _lib.qsc_collapse_qubit(
                self._require_handle(),
                qubit,
                u,
                ctypes.byref(outcome),
                ctypes.byref(probability),
            )
        )
        return int(outcome.value), float(probability.value)

    def _require_handle(self) -> ctypes.c_void_p:
        if not self._handle:
            raise QsimCoreError("state is closed")
        return self._handle


def _matrix_arrays(
    gate: Gate, expected_len: int
) -> tuple[ctypes.Array[ctypes.c_double], ctypes.Array[ctypes.c_double]]:
    if gate.matrix_re is None or gate.matrix_im is None:
        raise ValueError("matrix gate is missing matrix values")
    if len(gate.matrix_re) != expected_len or len(gate.matrix_im) != expected_len:
        raise ValueError(f"matrix gate expects {expected_len} values")
    re = (ctypes.c_double * expected_len)(*gate.matrix_re)
    im = (ctypes.c_double * expected_len)(*gate.matrix_im)
    return re, im

