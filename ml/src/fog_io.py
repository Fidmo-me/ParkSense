# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Read the Kaggle FoG data files (Zenodo copy) into numpy columns. Nothing more.

File-format plumbing only. It deliberately does NOT decide anything the team has to decide
(rule A3.3 and the TODOs in ``preprocess.py``):

* no unit conversion. The dataset's ``README.txt`` does not state units, so they were
  measured on 2026-12-14 (``docs/research/imu-axes.md``, section 3.5): the median length of
  the acceleration vector per file is about 9.7 in tdcsfog files (m/s^2) and about 1.0 in
  defog and notype files (g). Convert in the pipeline (tdcsfog / 9.80665 gives g), not here;
* no choice of channels, no axis mapping, no resampling (the two families have different
  rates), no windowing, no label merging, no handling of the ``Valid`` and ``Task`` flags.

Layout, checked on the real files on 2026-12-14: a header row and one row per sample.

* ``train/tdcsfog/<id>.csv``: ``Time,AccV,AccML,AccAP,StartHesitation,Turn,Walking``;
* ``train/defog/<id>.csv``: the same plus ``Valid,Task`` (text ``true`` / ``false``);
* ``train/notype/<id>.csv``: ``Time,AccV,AccML,AccAP,Event,Valid,Task``;
* ``tdcsfog_metadata.csv`` and ``defog_metadata.csv`` map a file id to a subject
  (``Id,Subject,Visit,...``). Use that map to build the subject ids for LOSO. Subjects may
  appear in both families, so decide whether ids are made unique across datasets
  (see ``WindowSet`` in ``windowing.py``).

The parser splits on commas and does not handle quoted cells; the real files have none.
"""

from __future__ import annotations

from pathlib import Path

import numpy as np
from numpy.typing import NDArray

Columns = dict[str, NDArray]


def _split_rows(text: str) -> tuple[list[str], list[tuple[int, list[str]]]]:
    """Return the header and the data rows as ``(line_number, cells)``; blank lines are skipped."""
    header: list[str] | None = None
    rows: list[tuple[int, list[str]]] = []
    for number, line in enumerate(text.splitlines(), start=1):
        line = line.strip()
        if not line:
            continue
        cells = line.split(",")
        if header is None:
            header = cells
            continue
        if len(cells) != len(header):
            raise ValueError(f"line {number}: expected {len(header)} cells, got {len(cells)}")
        rows.append((number, cells))
    if header is None:
        raise ValueError("empty file: no header row")
    return header, rows


def _convert(name: str, cells: list[str]) -> NDArray:
    if cells and all(cell in ("true", "false") for cell in cells):
        return np.array([cell == "true" for cell in cells], dtype=np.bool_)
    try:
        return np.array([int(cell) for cell in cells], dtype=np.int64)
    except ValueError:
        pass
    try:
        return np.array([float(cell) for cell in cells], dtype=np.float64)
    except ValueError:
        raise ValueError(
            f"column {name!r}: cells are not all true/false, integers or numbers"
        ) from None


def parse_fog_csv_text(text: str) -> Columns:
    """Parse one FoG time-series CSV into ``{column name: array}``, in file order.

    Each column becomes bool (all cells ``true``/``false``), int64 (all integers) or float64
    (all numbers); anything else is an error. A file with only a header gives empty arrays.
    """
    header, rows = _split_rows(text)
    return {name: _convert(name, [cells[j] for _, cells in rows]) for j, name in enumerate(header)}


def read_fog_csv(path: str | Path) -> Columns:
    """Read one FoG time-series CSV file."""
    return parse_fog_csv_text(Path(path).read_text(encoding="utf-8"))


def parse_subject_map_text(text: str) -> dict[str, str]:
    """Map file id to subject from a metadata CSV (needs ``Id`` and ``Subject`` columns).

    Other columns are ignored, empty cells in them are fine. One id with two different
    subjects is an error.
    """
    header, rows = _split_rows(text)
    if "Id" not in header or "Subject" not in header:
        raise ValueError(f"metadata needs 'Id' and 'Subject' columns, found {header}")
    i, s = header.index("Id"), header.index("Subject")
    mapping: dict[str, str] = {}
    for _, cells in rows:
        file_id, subject = cells[i], cells[s]
        if mapping.setdefault(file_id, subject) != subject:
            raise ValueError(f"id {file_id!r} has two subjects: {mapping[file_id]!r}, {subject!r}")
    return mapping


def read_subject_map(path: str | Path) -> dict[str, str]:
    """Read ``tdcsfog_metadata.csv`` or ``defog_metadata.csv`` into an id -> subject map."""
    return parse_subject_map_text(Path(path).read_text(encoding="utf-8"))
