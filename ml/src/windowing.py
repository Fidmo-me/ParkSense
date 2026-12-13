# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Sliding windows over a recording, with per-window labels and subject ids.

Window length and step are given in seconds and converted to whole samples. Windows never run
past the end of the recording (no padding): ``n_windows = (n - L) // S + 1`` for ``n >= L``,
else 0.

Label rule (``label_windows``): per-sample labels use ``background`` (default 0) for "nothing
happening" and positive ints for event classes (e.g. 1 = fall, 2 = freezing). A window gets the
event class with the largest overlap fraction (event samples in the window / window length) if
that fraction is >= ``min_overlap``; ties go to the smaller class id; otherwise ``background``.
The students may prefer another rule (e.g. "any event sample", or impact-centred windows);
change it here and record the choice.
"""

from __future__ import annotations

from collections.abc import Hashable, Sequence
from dataclasses import dataclass, field

Row = Sequence[float]


def window_params(rate_hz: float, window_s: float, step_s: float) -> tuple[int, int]:
    """Convert seconds to (length, step) in samples; both must come out as whole, positive."""
    if rate_hz <= 0 or window_s <= 0 or step_s <= 0:
        raise ValueError("rate_hz, window_s and step_s must be positive")
    length, step = round(window_s * rate_hz), round(step_s * rate_hz)
    if abs(length - window_s * rate_hz) > 1e-6 or abs(step - step_s * rate_hz) > 1e-6:
        raise ValueError("window_s and step_s must be whole numbers of samples at rate_hz")
    if length < 1 or step < 1:
        raise ValueError("window and step must be at least one sample")
    return length, step


def n_windows(n_samples: int, length: int, step: int) -> int:
    """Number of full windows in a recording of ``n_samples`` samples."""
    if n_samples < length:
        return 0
    return (n_samples - length) // step + 1


def window_starts(n_samples: int, length: int, step: int) -> list[int]:
    """Start sample index of every full window."""
    return [k * step for k in range(n_windows(n_samples, length, step))]


def label_windows(
    sample_labels: Sequence[int],
    starts: Sequence[int],
    length: int,
    min_overlap: float = 0.5,
    background: int = 0,
) -> list[int]:
    """Window label by the overlap rule described in the module docstring."""
    if not 0.0 < min_overlap <= 1.0:
        raise ValueError("min_overlap must be in (0, 1]")
    labels: list[int] = []
    for s in starts:
        if s < 0 or s + length > len(sample_labels):
            raise ValueError(f"window at {s} (length {length}) exceeds the label sequence")
        counts: dict[int, int] = {}
        for lab in sample_labels[s : s + length]:
            if lab != background:
                counts[lab] = counts.get(lab, 0) + 1
        best, best_frac = background, 0.0
        for lab in sorted(counts):
            frac = counts[lab] / length
            if frac >= min_overlap - 1e-12 and frac > best_frac:
                best, best_frac = lab, frac
        labels.append(best)
    return labels


@dataclass
class WindowSet:
    """Windows with aligned labels, subject ids and start sample (all lists of equal length)."""

    windows: list[list[list[float]]] = field(default_factory=list)  # [window][sample][channel]
    labels: list[int] = field(default_factory=list)
    subject_ids: list[Hashable] = field(default_factory=list)
    starts: list[int] = field(default_factory=list)  # start sample within its recording

    def __len__(self) -> int:
        return len(self.windows)

    def extend(self, other: WindowSet) -> None:
        """Append another set (e.g. one more recording)."""
        self.windows += other.windows
        self.labels += other.labels
        self.subject_ids += other.subject_ids
        self.starts += other.starts

    def as_numpy(self):  # type: ignore[no-untyped-def]
        """(X, y, subjects) as numpy arrays; numpy is imported lazily (optional dependency)."""
        import numpy as np

        return (
            np.asarray(self.windows, dtype=float),
            np.asarray(self.labels, dtype=int),
            np.asarray(self.subject_ids),
        )


def windows_from_recording(
    rows: Sequence[Row],
    sample_labels: Sequence[int],
    subject_id: Hashable,
    rate_hz: float,
    window_s: float,
    step_s: float,
    min_overlap: float = 0.5,
    background: int = 0,
) -> WindowSet:
    """Cut one recording into labelled windows tagged with ``subject_id``."""
    if len(rows) != len(sample_labels):
        raise ValueError("rows and sample_labels must have the same length")
    length, step = window_params(rate_hz, window_s, step_s)
    starts = window_starts(len(rows), length, step)
    return WindowSet(
        windows=[[list(r) for r in rows[s : s + length]] for s in starts],
        labels=label_windows(sample_labels, starts, length, min_overlap, background),
        subject_ids=[subject_id] * len(starts),
        starts=starts,
    )
