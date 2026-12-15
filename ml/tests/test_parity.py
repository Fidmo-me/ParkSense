# AI-DRAFT: tests written by an AI assistant. Review and understand them before use (rule A3.3).
"""The window parity file shared with the Rust firmware must match what Python produces."""

from __future__ import annotations

from pathlib import Path

import numpy as np
import pytest

from parity import CASES, VECTORS_PATH, parse_window_vectors, window_vectors_text
from windowing import sliding_windows


def test_committed_vectors_match_the_python_windowing():
    committed = VECTORS_PATH.read_text(encoding="utf-8").replace("\r\n", "\n")
    assert committed == window_vectors_text(), (
        "firmware/core/testdata/window_vectors.txt is stale: run `python src/parity.py` in ml/"
    )


def test_generation_is_deterministic():
    assert window_vectors_text() == window_vectors_text()


def test_parsed_cases_reproduce_sliding_windows():
    cases = parse_window_vectors(window_vectors_text())
    assert [(c.length, c.channels, c.step, len(c.samples)) for c in cases] == list(CASES)
    for c in cases:
        expected = sliding_windows(np.array(c.samples, dtype=np.float32), c.length, c.step)
        np.testing.assert_array_equal(
            np.array(c.windows, dtype=np.float32).reshape(expected.shape), expected
        )


def test_cases_cover_the_edge_cases():
    shapes = {(length, step, n) for length, _, step, n in CASES}
    assert any(n < length for length, step, n in shapes), "a recording shorter than a window"
    assert any(step == 1 for _, step, _ in shapes), "step of one sample"
    assert any(step == length for length, step, _ in shapes), "windows that just touch"
    assert any(step > length for length, step, _ in shapes), "gaps between windows"
    assert any((n - length) % step for length, step, n in shapes if n >= length), "tail dropped"


def test_values_round_trip_through_the_text_exactly():
    cases = parse_window_vectors(window_vectors_text())
    text_again = window_vectors_text()
    assert parse_window_vectors(text_again) == cases


def test_parser_rejects_a_truncated_file():
    text = window_vectors_text()
    with pytest.raises(ValueError):
        parse_window_vectors(text[: len(text) // 2].rsplit("\n", 2)[0] + "\n")


def test_vectors_path_points_into_the_rust_crate():
    assert VECTORS_PATH.parts[-4:] == ("firmware", "core", "testdata", "window_vectors.txt")
    assert (VECTORS_PATH.parents[1] / "Cargo.toml").exists()
    assert isinstance(VECTORS_PATH, Path)


# ---- PSML golden file for the Rust reader (added 2026-12-16) -----------------------------------


def test_committed_psml_golden_matches_export_py():
    from export import dumps
    from parity import PSML_GOLDEN_PATH, psml_golden_model

    assert PSML_GOLDEN_PATH.read_bytes() == dumps(psml_golden_model()), (
        "firmware/core/testdata/psml_golden.bin is stale: run `python src/parity.py` in ml/"
    )


def test_psml_golden_model_covers_the_format():
    from export import DTYPE_INT8, DTYPE_INT32, dumps, loads
    from parity import psml_golden_model

    m = loads(dumps(psml_golden_model()))
    assert {t.dtype for t in m.tensors} == {DTYPE_INT8, DTYPE_INT32}
    assert {len(t.shape) for t in m.tensors} >= {1, 2, 4}
    assert any(t.zero_point != 0 for t in m.tensors)
    assert any(len(v.input) % 4 for v in m.vectors), "a vector that needs padding"
    values = [x for t in m.tensors for x in t.data]
    assert min(values) == -(2**31) and max(values) == 2**31 - 1  # int32 extremes
    assert -128 in values and 127 in values  # int8 extremes


def _tampered(change) -> bytes:
    import zlib

    from export import dumps
    from parity import psml_golden_model

    b = bytearray(dumps(psml_golden_model()))
    change(b)
    b[-4:] = (zlib.crc32(bytes(b[:-4])) & 0xFFFFFFFF).to_bytes(4, "little")
    return bytes(b)


def _set_f32(b: bytearray, at: int, value: float) -> None:
    import struct

    b[at : at + 4] = struct.pack("<f", value)


_E0, _E1, _E2 = 24, 24 + 52, 24 + 104
# The same tampering as the Rust tests in firmware/core/src/psml.rs: both readers must reject.
TAMPERED = {
    "magic": lambda b: b.__setitem__(0, ord("X")),
    "version": lambda b: b.__setitem__(4, 2),
    "flags": lambda b: b.__setitem__(6, 1),
    "vectors_offset unaligned": lambda b: b.__setitem__(16, b[16] + 1),
    "too many tensors": lambda b: b.__setitem__(8, 200),
    "dtype": lambda b: b.__setitem__(_E0 + 16, 7),
    "ndim 0": lambda b: b.__setitem__(_E0 + 17, 0),
    "ndim 5": lambda b: b.__setitem__(_E0 + 17, 5),
    "reserved": lambda b: b.__setitem__(_E0 + 18, 1),
    "unused dim": lambda b: b.__setitem__(_E0 + 28, 1),
    "zero dim": lambda b: b.__setitem__(_E0 + 20, 0),
    "scale 0": lambda b: _set_f32(b, _E0 + 36, 0.0),
    "scale NaN": lambda b: _set_f32(b, _E0 + 36, float("nan")),
    "data_len": lambda b: b.__setitem__(_E0 + 48, 7),
    "offset": lambda b: b.__setitem__(_E1 + 44, b[_E1 + 44] + 4),
    "empty name": lambda b: b.__setitem__(slice(_E0, _E0 + 16), bytes(16)),
    "NUL in name": lambda b: b.__setitem__(_E0 + 2, 0),
    "non-ASCII name": lambda b: b.__setitem__(_E0, 0xC3),
    "duplicate name": lambda b: b.__setitem__(slice(_E2, _E2 + 16), b"conv1.w".ljust(16, b"\0")),
    "vector scale 0": lambda b: _set_f32(b, 200, 0.0),
    "vector in_len": lambda b: b.__setitem__(200 + 16, 250),
    "trailing vector": lambda b: b.__setitem__(12, 1),
    "data end": lambda b: (b.__setitem__(_E2 + 32, 5), b.__setitem__(_E2 + 48, 5)),
}


@pytest.mark.parametrize("case", sorted(TAMPERED))
def test_python_reader_rejects_the_same_tampered_files_as_rust(case):
    from export import ExportFormatError, loads

    with pytest.raises(ExportFormatError):
        loads(_tampered(TAMPERED[case]))


def test_vectors_offset_of_the_golden_file_is_200():
    import struct

    from export import dumps
    from parity import psml_golden_model

    assert struct.unpack_from("<I", dumps(psml_golden_model()), 16)[0] == 200


def test_tampering_helper_alone_keeps_the_file_valid():
    from export import loads

    assert len(loads(_tampered(lambda b: None)).tensors) == 3  # control for the cases above
