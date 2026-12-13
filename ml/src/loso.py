# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Leave-One-Subject-Out splitting and detection metrics (stdlib-only).

Splits work on a list of per-window subject ids (see ``windowing.WindowSet.subject_ids``).
Metrics work on binary labels; use ``binarize`` to turn multi-class labels into
event / no-event first.

Notes for the students:
* Window-level false alarms overcount when windows overlap (one real alarm fires on several
  consecutive windows). ``count_alarm_events`` merges runs of positives into events.
* ``false_alarms_per_hour`` divides by the time covered by the negative windows, which is
  ``n_negative_windows * step_s`` for a sliding window of step ``step_s``.
"""

from __future__ import annotations

import math
from collections.abc import Collection, Hashable, Iterator, Sequence
from dataclasses import dataclass


class LeakageError(ValueError):
    """A subject appears on both sides of a train/test split."""


def assert_no_subject_leak(
    subject_ids: Sequence[Hashable], train_idx: Collection[int], test_idx: Collection[int]
) -> None:
    """Raise ``LeakageError`` if any subject has windows in both train and test.

    Also rejects overlapping indices, out-of-range indices and empty sides.
    """
    n = len(subject_ids)
    if not train_idx or not test_idx:
        raise LeakageError("train and test must both be non-empty")
    for name, idx in (("train", train_idx), ("test", test_idx)):
        bad = [i for i in idx if not 0 <= i < n]
        if bad:
            raise LeakageError(f"{name} contains out-of-range indices, e.g. {bad[0]}")
    if set(train_idx) & set(test_idx):
        raise LeakageError("train and test share window indices")
    shared = {subject_ids[i] for i in train_idx} & {subject_ids[i] for i in test_idx}
    if shared:
        raise LeakageError(f"subjects present in both train and test: {sorted(shared, key=str)}")


def loso_splits(
    subject_ids: Sequence[Hashable],
) -> Iterator[tuple[Hashable, list[int], list[int]]]:
    """Yield ``(held_out_subject, train_idx, test_idx)``, one fold per subject.

    Folds follow the order in which subjects first appear. Index lists are ascending.
    Each fold is checked with ``assert_no_subject_leak`` before it is yielded.
    """
    if any(s is None for s in subject_ids):
        raise ValueError("subject id None is not allowed (unknown subjects cause leakage)")
    order = list(dict.fromkeys(subject_ids))
    if len(order) < 2:
        raise ValueError("LOSO needs at least two distinct subjects")
    for held_out in order:
        test_idx = [i for i, s in enumerate(subject_ids) if s == held_out]
        train_idx = [i for i, s in enumerate(subject_ids) if s != held_out]
        assert_no_subject_leak(subject_ids, train_idx, test_idx)
        yield held_out, train_idx, test_idx


def binarize(labels: Sequence[int], positive: Collection[int] = (1,)) -> list[int]:
    """1 where the label is in ``positive``, else 0."""
    pos = set(positive)
    return [1 if lab in pos else 0 for lab in labels]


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


def confusion_counts(y_true: Sequence[int], y_pred: Sequence[int]) -> Confusion:
    """Count tp/fp/tn/fn for binary 0/1 sequences of equal length."""
    if len(y_true) != len(y_pred):
        raise ValueError("y_true and y_pred must have the same length")
    tp = fp = tn = fn = 0
    for t, p in zip(y_true, y_pred, strict=True):
        if t not in (0, 1) or p not in (0, 1):
            raise ValueError("labels must be 0 or 1 (use binarize for multi-class)")
        if t and p:
            tp += 1
        elif p:
            fp += 1
        elif t:
            fn += 1
        else:
            tn += 1
    return Confusion(tp, fp, tn, fn)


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


def count_alarm_events(y_pred: Sequence[int], min_gap: int = 1) -> int:
    """Number of alarm events: runs of positive windows separated by >= ``min_gap`` negatives."""
    if min_gap < 1:
        raise ValueError("min_gap must be >= 1")
    events = 0
    gap = min_gap  # start as if a long quiet period came before
    for p in y_pred:
        if p:
            if gap >= min_gap:
                events += 1
            gap = 0
        else:
            gap += 1
    return events


def per_subject_confusions(
    subject_ids: Sequence[Hashable], y_true: Sequence[int], y_pred: Sequence[int]
) -> dict[Hashable, Confusion]:
    """Confusion counts per subject (typically the held-out subject of each LOSO fold)."""
    if not len(subject_ids) == len(y_true) == len(y_pred):
        raise ValueError("subject_ids, y_true and y_pred must have the same length")
    out: dict[Hashable, Confusion] = {}
    for subj in dict.fromkeys(subject_ids):
        idx = [i for i, s in enumerate(subject_ids) if s == subj]
        out[subj] = confusion_counts([y_true[i] for i in idx], [y_pred[i] for i in idx])
    return out


def pooled(confusions: Collection[Confusion]) -> Confusion:
    """Sum of confusion counts (pooled over folds)."""
    total = Confusion()
    for c in confusions:
        total = total + c
    return total
