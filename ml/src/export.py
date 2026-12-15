# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Writer and reader for the PSML binary format (int8-quantized weights + test vectors).

The byte-level specification is in ``ml/EXPORT_FORMAT.md``; keep both in sync. The Rust reader
is ``firmware/core/src/psml.rs``; ``ml/src/parity.py`` writes the golden file it is tested on.

Summary: little-endian, all offsets absolute from the file start, blobs 4-byte aligned,
CRC-32 (zlib / ISO-HDLC) of everything before the last 4 bytes stored in the last 4 bytes.

Quantization convention: ``real = scale * (q - zero_point)``, per-tensor. Scales are stored as
float32, so values are rounded to float32 on write (``f32`` below).
"""

from __future__ import annotations

import math
import struct
import zlib
from collections.abc import Sequence
from dataclasses import dataclass, field
from pathlib import Path

MAGIC = b"PSML"
VERSION = 1

DTYPE_INT8 = 0
DTYPE_INT32 = 1
_DTYPE_SIZE = {DTYPE_INT8: 1, DTYPE_INT32: 4}
_DTYPE_FMT = {DTYPE_INT8: "b", DTYPE_INT32: "i"}
_DTYPE_RANGE = {DTYPE_INT8: (-128, 127), DTYPE_INT32: (-(2**31), 2**31 - 1)}

NAME_LEN = 16
MAX_DIMS = 4

_HEADER = struct.Struct("<4sHHIIII")  # magic, version, flags, n_layers, n_vectors, vec_off, len
_LAYER = struct.Struct("<16sBBH4IfiII")  # name, dtype, ndim, reserved, dims[4], scale, zp, off, len
_VECTOR = struct.Struct("<fifiII")  # in_scale, in_zp, out_scale, out_zp, in_len, out_len
_FOOTER = struct.Struct("<I")

# Layer/vector entry sizes are part of the format; fail at import if the structs drift.
assert _HEADER.size == 24 and _LAYER.size == 52 and _VECTOR.size == 24


class ExportFormatError(ValueError):
    """The data does not follow the PSML format."""


def f32(x: float) -> float:
    """Round a Python float to the nearest float32 value."""
    return struct.unpack("<f", struct.pack("<f", x))[0]


@dataclass
class Tensor:
    """One quantized tensor (weights or bias). ``data`` is row-major, ints in dtype range."""

    name: str
    dtype: int
    shape: tuple[int, ...]
    scale: float
    zero_point: int
    data: list[int]


@dataclass
class TestVector:
    """Quantized model input and the expected quantized output (bit-exact reference)."""

    __test__ = False  # not a pytest class

    input: list[int]  # int8
    output: list[int]  # int8
    in_scale: float = 1.0
    in_zero_point: int = 0
    out_scale: float = 1.0
    out_zero_point: int = 0


@dataclass
class ModelFile:
    tensors: list[Tensor] = field(default_factory=list)
    vectors: list[TestVector] = field(default_factory=list)


# --------------------------------------------------------------------------- quantization


def quantize_symmetric(values: Sequence[float]) -> tuple[list[int], float]:
    """int8, zero_point 0, scale = max|x| / 127. Returns ``(q, scale)``."""
    peak = max((abs(v) for v in values), default=0.0)
    scale = f32(peak / 127.0) if peak > 0 else 1.0
    return [max(-127, min(127, round(v / scale))) for v in values], scale


def quantize_affine(values: Sequence[float]) -> tuple[list[int], float, int]:
    """int8 with zero point; the range always includes 0. Returns ``(q, scale, zero_point)``."""
    lo = min(min(values, default=0.0), 0.0)
    hi = max(max(values, default=0.0), 0.0)
    scale = f32((hi - lo) / 255.0) if hi > lo else 1.0
    zp = max(-128, min(127, round(-128 - lo / scale)))
    return [max(-128, min(127, round(v / scale) + zp)) for v in values], scale, zp


def dequantize(q: Sequence[int], scale: float, zero_point: int = 0) -> list[float]:
    """``real = scale * (q - zero_point)``."""
    return [scale * (v - zero_point) for v in q]


# --------------------------------------------------------------------------- helpers


def _pad4(n: int) -> int:
    return (n + 3) & ~3


def _pack_name(name: str) -> bytes:
    try:
        raw = name.encode("ascii")
    except UnicodeEncodeError as exc:
        raise ExportFormatError(f"tensor name {name!r} is not ASCII") from exc
    if not raw or len(raw) > NAME_LEN or b"\x00" in raw:
        raise ExportFormatError(f"tensor name {name!r} must be 1..{NAME_LEN} ASCII chars, no NUL")
    return raw.ljust(NAME_LEN, b"\x00")


def _check_i32(value: int, what: str) -> None:
    if not -(2**31) <= value < 2**31:
        raise ExportFormatError(f"{what} does not fit in i32")


def _check_scale(scale: float, what: str) -> None:
    try:
        ok = math.isfinite(scale) and f32(scale) > 0
    except OverflowError:
        ok = False
    if not ok:
        raise ExportFormatError(f"{what} must be a finite positive float32")


def _pack_ints(values: Sequence[int], dtype: int, what: str) -> bytes:
    lo, hi = _DTYPE_RANGE[dtype]
    for v in values:
        if not lo <= v <= hi:
            raise ExportFormatError(f"{what}: value {v} outside range {lo}..{hi}")
    return struct.pack(f"<{len(values)}{_DTYPE_FMT[dtype]}", *values)


def _numel(shape: Sequence[int]) -> int:
    n = 1
    for d in shape:
        n *= d
    return n


# --------------------------------------------------------------------------- writer


def dumps(model: ModelFile) -> bytes:
    """Serialize ``model`` to PSML bytes."""
    names = [t.name for t in model.tensors]
    if len(set(names)) != len(names):
        raise ExportFormatError("tensor names must be unique")

    data_start = _HEADER.size + _LAYER.size * len(model.tensors)
    table = bytearray()
    blobs = bytearray()
    for t in model.tensors:
        if t.dtype not in _DTYPE_SIZE:
            raise ExportFormatError(f"{t.name}: unknown dtype {t.dtype}")
        if not 1 <= len(t.shape) <= MAX_DIMS or any(d < 1 or d >= 2**32 for d in t.shape):
            raise ExportFormatError(f"{t.name}: shape must have 1..{MAX_DIMS} positive dims")
        if _numel(t.shape) != len(t.data):
            raise ExportFormatError(
                f"{t.name}: shape {t.shape} does not match {len(t.data)} values"
            )
        _check_scale(t.scale, f"{t.name}: scale")
        _check_i32(t.zero_point, f"{t.name}: zero_point")
        payload = _pack_ints(t.data, t.dtype, t.name)
        dims = list(t.shape) + [0] * (MAX_DIMS - len(t.shape))
        table += _LAYER.pack(
            _pack_name(t.name), t.dtype, len(t.shape), 0, *dims,
            f32(t.scale), t.zero_point, data_start + len(blobs), len(payload),
        )  # fmt: skip
        blobs += payload + b"\x00" * (_pad4(len(payload)) - len(payload))

    vec_off = data_start + len(blobs)
    vecs = bytearray()
    for i, v in enumerate(model.vectors):
        _check_scale(v.in_scale, f"vector {i}: in_scale")
        _check_scale(v.out_scale, f"vector {i}: out_scale")
        _check_i32(v.in_zero_point, f"vector {i}: in_zero_point")
        _check_i32(v.out_zero_point, f"vector {i}: out_zero_point")
        inp = _pack_ints(v.input, DTYPE_INT8, f"vector {i} input")
        out = _pack_ints(v.output, DTYPE_INT8, f"vector {i} output")
        vecs += _VECTOR.pack(
            f32(v.in_scale), v.in_zero_point, f32(v.out_scale), v.out_zero_point, len(inp), len(out)
        )
        vecs += inp + b"\x00" * (_pad4(len(inp)) - len(inp))
        vecs += out + b"\x00" * (_pad4(len(out)) - len(out))

    file_len = vec_off + len(vecs) + _FOOTER.size
    header = _HEADER.pack(
        MAGIC, VERSION, 0, len(model.tensors), len(model.vectors), vec_off, file_len
    )
    body = header + bytes(table) + bytes(blobs) + bytes(vecs)
    return body + _FOOTER.pack(zlib.crc32(body) & 0xFFFFFFFF)


# --------------------------------------------------------------------------- reader


def _need(buf: bytes, offset: int, size: int, what: str) -> None:
    if offset < 0 or offset + size > len(buf):
        raise ExportFormatError(f"{what}: truncated (needs bytes {offset}..{offset + size})")


def loads(buf: bytes) -> ModelFile:
    """Parse and fully validate PSML bytes; raises ``ExportFormatError`` on any violation."""
    if len(buf) < _HEADER.size + _FOOTER.size:
        raise ExportFormatError("file too short")
    magic, version, flags, n_layers, n_vectors, vec_off, file_len = _HEADER.unpack_from(buf, 0)
    if magic != MAGIC:
        raise ExportFormatError(f"bad magic {magic!r}")
    if version != VERSION:
        raise ExportFormatError(f"unsupported version {version}")
    if flags != 0:
        raise ExportFormatError(f"unknown flags 0x{flags:04x}")
    if file_len != len(buf):
        raise ExportFormatError(f"length field {file_len} != actual size {len(buf)}")
    (crc,) = _FOOTER.unpack_from(buf, len(buf) - _FOOTER.size)
    if crc != zlib.crc32(buf[: -_FOOTER.size]) & 0xFFFFFFFF:
        raise ExportFormatError("CRC mismatch")

    data_start = _HEADER.size + _LAYER.size * n_layers
    if data_start > vec_off or vec_off > len(buf) - _FOOTER.size or vec_off % 4:
        raise ExportFormatError("inconsistent section offsets")

    tensors: list[Tensor] = []
    expected_off = data_start
    for i in range(n_layers):
        pos = _HEADER.size + _LAYER.size * i
        raw_name, dtype, ndim, reserved, *rest = _LAYER.unpack_from(buf, pos)
        dims, (scale, zp, off, length) = rest[:MAX_DIMS], rest[MAX_DIMS:]
        if dtype not in _DTYPE_SIZE:
            raise ExportFormatError(f"layer {i}: unknown dtype {dtype}")
        if reserved != 0:
            raise ExportFormatError(f"layer {i}: reserved field is not 0")
        if not 1 <= ndim <= MAX_DIMS or any(d < 1 for d in dims[:ndim]) or any(dims[ndim:]):
            raise ExportFormatError(f"layer {i}: bad dims {dims} for ndim {ndim}")
        stripped = raw_name.rstrip(b"\x00")
        if not stripped or b"\x00" in stripped or any(c > 127 for c in stripped):
            raise ExportFormatError(f"layer {i}: bad name {raw_name!r}")
        name = stripped.decode("ascii")
        if not (math.isfinite(scale) and scale > 0):
            raise ExportFormatError(f"layer {name}: scale must be finite and positive")
        numel = _numel(dims[:ndim])
        if length != numel * _DTYPE_SIZE[dtype]:
            raise ExportFormatError(f"layer {name}: data_len {length} does not match shape")
        if off != expected_off:
            raise ExportFormatError(f"layer {name}: data offset {off}, expected {expected_off}")
        _need(buf, off, length, f"layer {name} data")
        values = list(struct.unpack_from(f"<{numel}{_DTYPE_FMT[dtype]}", buf, off))
        tensors.append(Tensor(name, dtype, tuple(dims[:ndim]), scale, zp, values))
        expected_off += _pad4(length)
    if expected_off != vec_off:
        raise ExportFormatError("data section does not end at vectors_offset")
    if len({t.name for t in tensors}) != len(tensors):
        raise ExportFormatError("duplicate tensor names")

    vectors: list[TestVector] = []
    pos = vec_off
    for i in range(n_vectors):
        _need(buf, pos, _VECTOR.size, f"vector {i} header")
        in_scale, in_zp, out_scale, out_zp, in_len, out_len = _VECTOR.unpack_from(buf, pos)
        pos += _VECTOR.size
        for s in (in_scale, out_scale):
            if not (math.isfinite(s) and s > 0):
                raise ExportFormatError(f"vector {i}: scale must be finite and positive")
        _need(buf, pos, _pad4(in_len) + _pad4(out_len), f"vector {i} data")
        inp = list(struct.unpack_from(f"<{in_len}b", buf, pos))
        pos += _pad4(in_len)
        out = list(struct.unpack_from(f"<{out_len}b", buf, pos))
        pos += _pad4(out_len)
        vectors.append(TestVector(inp, out, in_scale, in_zp, out_scale, out_zp))
    if pos != len(buf) - _FOOTER.size:
        raise ExportFormatError("unexpected bytes between vectors and CRC")
    return ModelFile(tensors, vectors)


def save(model: ModelFile, path: str | Path) -> None:
    Path(path).write_bytes(dumps(model))


def load(path: str | Path) -> ModelFile:
    return loads(Path(path).read_bytes())
