# AI-DRAFT: tooling written by an AI assistant. Review and understand it before use (rule A3.3).
"""Descriptive counts over the Kaggle FoG files. No detection logic, no labels decisions.

Counts rows carrying any of the three annotation columns (``StartHesitation``, ``Turn``,
``Walking``) per file and per subject, so the team can see which leave-one-subject-out folds
have any annotated events at all. Whether these three columns are all "freezing" and how the
``Valid`` column should be used are the team's decisions (rule A3.3); this module only counts.
"""

from __future__ import annotations

from dataclasses import dataclass

import numpy as np

from fog_io import Columns

CLASSES = ("StartHesitation", "Turn", "Walking")
UNKNOWN = "<unknown>"


@dataclass(frozen=True)
class FileSummary:
    n_rows: int
    class_rows: dict[str, int]
    any_rows: int
    valid_rows: int | None
    any_valid_rows: int | None


@dataclass(frozen=True)
class SubjectTotals:
    n_files: int
    n_rows: int
    any_rows: int
    any_valid_rows: int | None


def summarize_columns(cols: Columns) -> FileSummary:
    """Count rows and annotated rows of one file (columns as returned by ``read_fog_csv``)."""
    n_rows = len(cols["Time"])
    marks = {name: np.asarray(cols[name]) != 0 for name in CLASSES}
    any_mask = np.zeros(n_rows, dtype=np.bool_)
    for mark in marks.values():
        any_mask |= mark
    valid_rows = any_valid_rows = None
    if "Valid" in cols:
        valid = np.asarray(cols["Valid"], dtype=np.bool_)
        valid_rows = int(valid.sum())
        any_valid_rows = int((any_mask & valid).sum())
    return FileSummary(
        n_rows=n_rows,
        class_rows={name: int(mark.sum()) for name, mark in marks.items()},
        any_rows=int(any_mask.sum()),
        valid_rows=valid_rows,
        any_valid_rows=any_valid_rows,
    )


def totals_by_subject(
    summaries: dict[str, FileSummary], subject_map: dict[str, str]
) -> dict[str, SubjectTotals]:
    """Add up file summaries per subject; files missing from the map go to ``<unknown>``."""
    acc: dict[str, list] = {}
    for file_id, summary in summaries.items():
        subject = subject_map.get(file_id, UNKNOWN)
        n_files, n_rows, any_rows, any_valid = acc.setdefault(subject, [0, 0, 0, None])
        acc[subject] = [
            n_files + 1,
            n_rows + summary.n_rows,
            any_rows + summary.any_rows,
            _add_optional(any_valid, summary.any_valid_rows),
        ]
    return {subject: SubjectTotals(*values) for subject, values in acc.items()}


def _add_optional(a: int | None, b: int | None) -> int | None:
    if b is None:
        return a
    return b if a is None else a + b
