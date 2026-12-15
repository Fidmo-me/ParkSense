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
