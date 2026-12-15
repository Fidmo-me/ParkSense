# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Leave-One-Subject-Out splitting and detection metrics.

Splitting uses ``sklearn.model_selection.LeaveOneGroupOut`` with the per-window subject ids as
groups (see ``windowing.WindowSet.subject_ids``). Every fold is additionally checked with
``assert_no_subject_leak``, so a mistake in how the groups were built (or a later change of
splitter) fails loudly instead of leaking a subject into training.

Metrics work on binary labels; use ``binarize`` to turn multi-class labels into
event / no-event first. Inputs may be lists or numpy arrays.

Notes for the students:
* Window-level false alarms overcount when windows overlap (one real alarm fires on several
  consecutive windows). ``count_alarm_events`` merges runs of positives into events.
* ``false_alarms_per_hour`` divides by the time covered by the negative windows, which is
  ``n_negative_windows * step_s`` for a sliding window of step ``step_s``.
"""

from __future__ import annotations

import math
from collections.abc import Collection, Hashable, Iterator
from dataclasses import dataclass

import numpy as np
from numpy.typing import ArrayLike, NDArray
from sklearn.model_selection import LeaveOneGroupOut


class LeakageError(ValueError):
    """A subject appears on both sides of a train/test split."""


def normalize_subject_id(subject: Hashable) -> Hashable:
    """Canonical form of a subject id: strings lose edge whitespace and become upper case.

    Team decision 2026-12-15 (``docs/decisions.md``): ``"SA01"``, ``"sa01"`` and ``" SA01"``
    are the same person. Other values (e.g. integers) are returned unchanged. Spaces inside an
    id are kept (``"SA 01"`` stays different from ``"SA01"``).
    """
    return subject.strip().upper() if isinstance(subject, str) else subject


def _is_missing(subject: object) -> bool:
    return (
        subject is None
        or (isinstance(subject, float) and math.isnan(subject))
        or (isinstance(subject, str) and not subject)
    )


def _as_ids(subject_ids: ArrayLike) -> NDArray[np.object_]:
    """Subject ids as a 1-D object array, normalised with ``normalize_subject_id``."""
    ids = np.asarray(subject_ids, dtype=object)
    if ids.ndim != 1:
        raise ValueError(f"subject_ids must be 1-D, got shape {ids.shape}")
    return np.array([normalize_subject_id(s) for s in ids.tolist()], dtype=object).reshape(-1)


def _as_indices(idx: ArrayLike, n: int, name: str) -> NDArray[np.intp]:
    arr = np.asarray(idx)
    if arr.ndim != 1 or arr.size == 0:
        raise LeakageError("train and test must both be non-empty 1-D index arrays")
    if not np.issubdtype(arr.dtype, np.integer):
        raise LeakageError(f"{name} must hold integer indices (not a mask), got {arr.dtype}")
    bad = arr[(arr < 0) | (arr >= n)]
    if bad.size:
        raise LeakageError(f"{name} contains out-of-range indices, e.g. {bad[0]}")
    return arr


def assert_no_subject_leak(
    subject_ids: ArrayLike, train_idx: ArrayLike, test_idx: ArrayLike
) -> None:
    """Raise ``LeakageError`` if any subject has windows in both train and test.

    Also rejects overlapping indices, out-of-range or non-integer indices and empty sides.
    """
    ids = _as_ids(subject_ids)
    train = _as_indices(train_idx, ids.size, "train")
    test = _as_indices(test_idx, ids.size, "test")
    if np.intersect1d(train, test).size:
        raise LeakageError("train and test share window indices")
    shared = set(ids[train].tolist()) & set(ids[test].tolist())
    if shared:
        raise LeakageError(f"subjects present in both train and test: {sorted(shared, key=str)}")


def loso_splits(
    subject_ids: ArrayLike,
) -> Iterator[tuple[Hashable, NDArray[np.intp], NDArray[np.intp]]]:
    """Yield ``(held_out_subject, train_idx, test_idx)``, one fold per subject.

    Folds follow the SORTED order of the distinct subject ids (``LeaveOneGroupOut``
    behaviour), so the ids must be mutually comparable (all str or all int). Index arrays are
    ascending. Each fold is checked with ``assert_no_subject_leak`` before it is yielded.
    Subject id ``None``, NaN (e.g. a missing value from pandas) or a blank string is rejected.
    Ids are normalised first (``normalize_subject_id``), and the yielded held-out id is the
    normalised one.
    """
    ids = _as_ids(subject_ids)
    if any(_is_missing(s) for s in ids):
        raise ValueError("subject id None/NaN is not allowed (unknown subjects cause leakage)")
    if len(set(ids.tolist())) < 2:
        raise ValueError("LOSO needs at least two distinct subjects")
    for train_idx, test_idx in LeaveOneGroupOut().split(np.zeros((ids.size, 1)), groups=ids):
        assert_no_subject_leak(ids, train_idx, test_idx)
        yield ids[test_idx[0]], train_idx, test_idx


def binarize(labels: ArrayLike, positive: Collection[int] = (1,)) -> NDArray[np.int64]:
    """1 where the label is in ``positive``, else 0."""
    return np.isin(np.asarray(labels), list(positive)).astype(np.int64)


@dataclass(frozen=True)
class Confusion:
    """Confusion counts for a binary problem (positive = event)."""

    tp: int = 0
    fp: int = 0
    tn: int = 0
    fn: int = 0

    @property
    def sensitivity(self) -> float:
        """tp / (tp + fn); NaN if there are no positives."""
        pos = self.tp + self.fn
        return self.tp / pos if pos else math.nan

    @property
    def specificity(self) -> float:
        """tn / (tn + fp); NaN if there are no negatives."""
        neg = self.tn + self.fp
        return self.tn / neg if neg else math.nan

    @property
    def n_negative(self) -> int:
        return self.tn + self.fp

    def __add__(self, other: Confusion) -> Confusion:
        return Confusion(
            self.tp + other.tp, self.fp + other.fp, self.tn + other.tn, self.fn + other.fn
        )


def _as_binary(y: ArrayLike, name: str) -> NDArray[np.bool_]:
    arr = np.asarray(y)
    if arr.ndim != 1:
        raise ValueError(f"{name} must be 1-D")
    if not np.isin(arr, (0, 1)).all():
        raise ValueError(f"{name}: labels must be 0 or 1 (use binarize for multi-class)")
    return arr.astype(bool)


def confusion_counts(y_true: ArrayLike, y_pred: ArrayLike) -> Confusion:
    """Count tp/fp/tn/fn for binary 0/1 sequences of equal length."""
    t, p = _as_binary(y_true, "y_true"), _as_binary(y_pred, "y_pred")
    if t.shape != p.shape:
        raise ValueError("y_true and y_pred must have the same length")
    return Confusion(
        tp=int(np.count_nonzero(t & p)),
        fp=int(np.count_nonzero(~t & p)),
        tn=int(np.count_nonzero(~t & ~p)),
        fn=int(np.count_nonzero(t & ~p)),
    )


def false_alarms_per_hour(false_positives: int, n_negative_windows: int, step_s: float) -> float:
    """False alarms per hour of event-free data.

    Time is ``n_negative_windows * step_s`` seconds (sliding windows advance by ``step_s``).
    Returns NaN if there is no negative data.
    """
    if step_s <= 0:
        raise ValueError("step_s must be positive")
    if false_positives < 0 or n_negative_windows < 0:
        raise ValueError("counts must be non-negative")
    hours = n_negative_windows * step_s / 3600.0
    return false_positives / hours if hours > 0 else math.nan


def count_alarm_events(y_pred: ArrayLike, min_gap: int = 1) -> int:
    """Number of alarm events: runs of positive windows separated by >= ``min_gap`` negatives.

    ``y_pred`` must be in time order (one recording, consecutive windows).
    """
    if min_gap < 1:
        raise ValueError("min_gap must be >= 1")
    pos = np.flatnonzero(np.asarray(y_pred))
    if pos.size == 0:
        return 0
    gaps = np.diff(pos) - 1  # negatives between consecutive positive windows
    return 1 + int(np.count_nonzero(gaps >= min_gap))


def per_subject_confusions(
    subject_ids: ArrayLike, y_true: ArrayLike, y_pred: ArrayLike
) -> dict[Hashable, Confusion]:
    """Confusion counts per subject (typically the held-out subject of each LOSO fold).

    Keys follow the order in which subjects first appear.
    """
    ids = _as_ids(subject_ids)
    t, p = np.asarray(y_true), np.asarray(y_pred)
    if not ids.shape == t.shape == p.shape:
        raise ValueError("subject_ids, y_true and y_pred must have the same length")
    out: dict[Hashable, Confusion] = {}
    for subj in dict.fromkeys(ids.tolist()):
        mask = ids == subj
        out[subj] = confusion_counts(t[mask], p[mask])
    return out


def pooled(confusions: Collection[Confusion]) -> Confusion:
    """Sum of confusion counts (pooled over folds)."""
    total = Confusion()
    for c in confusions:
        total = total + c
    return total


@dataclass(frozen=True)
class EventCounts:
    """Event-level counts for one time-ordered sequence of windows (or a sum of them).

    * ``n_events``: runs of consecutive positive TRUE windows;
    * ``n_detected``: events with at least one positive predicted window inside them;
    * ``n_false_alarms``: alarm runs (positive predictions merged like ``count_alarm_events``)
      that contain no true positive window.
    """

    n_events: int = 0
    n_detected: int = 0
    n_false_alarms: int = 0

    @property
    def sensitivity(self) -> float:
        """n_detected / n_events; NaN if there are no events."""
        return self.n_detected / self.n_events if self.n_events else math.nan

    def __add__(self, other: EventCounts) -> EventCounts:
        return EventCounts(
            self.n_events + other.n_events,
            self.n_detected + other.n_detected,
            self.n_false_alarms + other.n_false_alarms,
        )


def _runs(mask: NDArray[np.bool_], min_gap: int) -> list[tuple[int, int]]:
    """``[start, stop)`` index ranges of positives, merged across gaps shorter than min_gap."""
    pos = np.flatnonzero(mask)
    if pos.size == 0:
        return []
    breaks = np.flatnonzero(np.diff(pos) - 1 >= min_gap)
    starts = np.concatenate(([pos[0]], pos[breaks + 1]))
    stops = np.concatenate((pos[breaks], [pos[-1]])) + 1
    return list(zip(starts.tolist(), stops.tolist(), strict=True))


def event_counts(y_true: ArrayLike, y_pred: ArrayLike, min_gap: int = 1) -> EventCounts:
    """Count events and alarm events in ONE recording, windows in time order.

    True events are runs of consecutive positive windows. Predicted alarms are merged into
    runs exactly as in ``count_alarm_events`` (``min_gap`` negatives end a run). An event is
    detected if any positive prediction falls inside it; an alarm run is false if it covers no
    true positive window. With whole-trial labels (decision 18) every fall trial is one event.
    """
    if min_gap < 1:
        raise ValueError("min_gap must be >= 1")
    t, p = _as_binary(y_true, "y_true"), _as_binary(y_pred, "y_pred")
    if t.shape != p.shape:
        raise ValueError("y_true and y_pred must have the same length")
    events = _runs(t, 1)
    detected = sum(bool(p[a:b].any()) for a, b in events)
    false_alarms = sum(not t[a:b].any() for a, b in _runs(p, min_gap))
    return EventCounts(len(events), int(detected), int(false_alarms))


def detection_delays(y_true: ArrayLike, y_pred: ArrayLike) -> list[int]:
    """For each DETECTED event in one time-ordered recording: window steps from the event's
    first window to the first positive prediction inside the event.

    Missed events are left out. Alarms that start before an event do not count for it.
    ``evaluate.py`` turns steps into seconds as ``steps * step_s + window_s`` (the alarm is
    known when its window ends); see ``docs/test-protocols/02-fog-model.md`` for the bias.
    """
    t, p = _as_binary(y_true, "y_true"), _as_binary(y_pred, "y_pred")
    if t.shape != p.shape:
        raise ValueError("y_true and y_pred must have the same length")
    out = []
    for a, b in _runs(t, 1):
        hits = np.flatnonzero(p[a:b])
        if hits.size:
            out.append(int(hits[0]))
    return out
