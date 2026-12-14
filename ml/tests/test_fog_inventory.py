# AI-DRAFT: tests written by an AI assistant. Review before relying on them (rule A3.3).
"""Tests for the descriptive FoG inventory (counts only, no detection logic)."""

from __future__ import annotations

import numpy as np

from fog_inventory import SubjectTotals, summarize_columns, totals_by_subject


def _cols(start, turn, walk, valid=None):
    n = len(start)
    cols = {
        "Time": np.arange(n, dtype=np.int64),
        "StartHesitation": np.array(start, dtype=np.int64),
        "Turn": np.array(turn, dtype=np.int64),
        "Walking": np.array(walk, dtype=np.int64),
    }
    if valid is not None:
        cols["Valid"] = np.array(valid, dtype=np.bool_)
    return cols


def test_counts_rows_per_class_and_rows_with_any_class() -> None:
    cols = _cols(start=[1, 0, 0, 0], turn=[0, 1, 1, 0], walk=[0, 0, 1, 0])

    s = summarize_columns(cols)

    assert s.n_rows == 4
    assert s.class_rows == {"StartHesitation": 1, "Turn": 2, "Walking": 1}
    assert s.any_rows == 3  # row 2 has two classes at once and counts once


def test_without_valid_column_valid_counts_are_none() -> None:
    s = summarize_columns(_cols(start=[1], turn=[0], walk=[0]))

    assert s.valid_rows is None
    assert s.any_valid_rows is None


def test_valid_column_restricts_the_valid_counts() -> None:
    cols = _cols(
        start=[1, 1, 0, 0],
        turn=[0, 0, 0, 0],
        walk=[0, 0, 0, 0],
        valid=[True, False, True, False],
    )

    s = summarize_columns(cols)

    assert s.valid_rows == 2
    assert s.any_valid_rows == 1
    assert s.any_rows == 2  # all rows, valid or not


def test_totals_by_subject_adds_files_of_one_subject() -> None:
    a = summarize_columns(_cols(start=[1, 0], turn=[0, 0], walk=[0, 0]))
    b = summarize_columns(_cols(start=[0, 0, 0], turn=[0, 1, 0], walk=[0, 0, 0]))
    c = summarize_columns(_cols(start=[0], turn=[0], walk=[0]))
    summaries = {"f1": a, "f2": b, "f3": c}
    subject_map = {"f1": "s1", "f2": "s1", "f3": "s2"}

    totals = totals_by_subject(summaries, subject_map)

    assert totals["s1"] == SubjectTotals(n_files=2, n_rows=5, any_rows=2, any_valid_rows=None)
    assert totals["s2"].n_files == 1
    assert totals["s2"].any_rows == 0


def test_file_without_subject_goes_to_unknown_group() -> None:
    s = summarize_columns(_cols(start=[0], turn=[0], walk=[0]))

    totals = totals_by_subject({"orphan": s}, {})

    assert list(totals) == ["<unknown>"]
