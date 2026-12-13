# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Tests for loso.py. All data here is SYNTHETIC; metric values are computed by hand."""

import math

import pytest

from loso import (
    Confusion,
    LeakageError,
    assert_no_subject_leak,
    binarize,
    confusion_counts,
    count_alarm_events,
    false_alarms_per_hour,
    loso_splits,
    per_subject_confusions,
    pooled,
)

SUBJECTS = ["A", "A", "B", "C", "B", "A", "C", "C", "C"]  # SYNTHETIC, interleaved on purpose


def test_loso_never_mixes_subjects_and_covers_everything():
    folds = list(loso_splits(SUBJECTS))
    assert [f[0] for f in folds] == ["A", "B", "C"]
    for held_out, train, test in folds:
        assert {SUBJECTS[i] for i in test} == {held_out}
        assert held_out not in {SUBJECTS[i] for i in train}
        assert set(train) | set(test) == set(range(len(SUBJECTS)))
        assert not set(train) & set(test)
        assert train == sorted(train) and test == sorted(test)
    # Every window is tested exactly once across the folds.
    all_test = sorted(i for _, _, test in folds for i in test)
    assert all_test == list(range(len(SUBJECTS)))


def test_loso_needs_two_subjects_and_known_ids():
    with pytest.raises(ValueError):
        list(loso_splits(["A", "A"]))
    with pytest.raises(ValueError):
        list(loso_splits(["A", None, "B"]))


def test_leak_checker_refuses_shared_subject():
    with pytest.raises(LeakageError):
        assert_no_subject_leak(SUBJECTS, train_idx=[0, 2, 3], test_idx=[1, 4])  # A on both sides
    with pytest.raises(LeakageError):
        assert_no_subject_leak(SUBJECTS, train_idx=[0, 1], test_idx=[1, 2])  # shared index
    with pytest.raises(LeakageError):
        assert_no_subject_leak(SUBJECTS, train_idx=[], test_idx=[1])
    with pytest.raises(LeakageError):
        assert_no_subject_leak(SUBJECTS, train_idx=[0, 99], test_idx=[2])
    assert_no_subject_leak(SUBJECTS, train_idx=[0, 1, 5], test_idx=[2, 4])  # A vs B is fine


def test_confusion_hand_computed():
    y_true = [1, 1, 1, 0, 0, 0, 0, 0]
    y_pred = [1, 1, 0, 1, 0, 0, 0, 0]
    c = confusion_counts(y_true, y_pred)
    assert (c.tp, c.fp, c.tn, c.fn) == (2, 1, 4, 1)
    assert c.sensitivity == pytest.approx(2 / 3)
    assert c.specificity == pytest.approx(4 / 5)


def test_confusion_degenerate_cases_and_validation():
    assert math.isnan(Confusion(tn=5, fp=1).sensitivity)
    assert math.isnan(Confusion(tp=5).specificity)
    with pytest.raises(ValueError):
        confusion_counts([1, 0], [1])
    with pytest.raises(ValueError):
        confusion_counts([2], [1])


def test_false_alarms_per_hour_uses_window_step():
    # 1 false alarm over 5 negative windows advancing 0.5 s = 2.5 s -> 1 / (2.5 / 3600) = 1440 / h
    assert false_alarms_per_hour(1, 5, 0.5) == pytest.approx(1440.0)
    # 7200 negative windows * 0.5 s = 1 hour exactly -> 3 false alarms = 3 per hour
    assert false_alarms_per_hour(3, 7200, 0.5) == pytest.approx(3.0)
    assert math.isnan(false_alarms_per_hour(0, 0, 0.5))
    with pytest.raises(ValueError):
        false_alarms_per_hour(1, 5, 0.0)


def test_count_alarm_events_merges_runs():
    assert count_alarm_events([0, 1, 1, 1, 0, 0, 1, 0, 1]) == 3
    assert count_alarm_events([1, 1, 1]) == 1
    assert count_alarm_events([]) == 0
    # With min_gap=2 the single quiet window between two runs does not split the event.
    assert count_alarm_events([1, 0, 1, 0, 0, 1], min_gap=2) == 2


def test_binarize_per_subject_and_pooled():
    assert binarize([0, 1, 2, 1, 0], positive=(1, 2)) == [0, 1, 1, 1, 0]
    subj = ["A", "A", "B", "B"]
    y_true = [1, 0, 1, 0]
    y_pred = [1, 1, 0, 0]
    per = per_subject_confusions(subj, y_true, y_pred)
    assert per["A"] == Confusion(tp=1, fp=1, tn=0, fn=0)
    assert per["B"] == Confusion(tp=0, fp=0, tn=1, fn=1)
    assert pooled(per.values()) == Confusion(tp=1, fp=1, tn=1, fn=1)
