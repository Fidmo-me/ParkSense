# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Tests for loso.py. All data here is SYNTHETIC; metric values are computed by hand."""

import math

import numpy as np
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
from windowing import WindowSet, windows_from_recording

SUBJECTS = ["A", "A", "B", "C", "B", "A", "C", "C", "C"]  # SYNTHETIC, interleaved on purpose


@pytest.mark.parametrize("ids", [SUBJECTS, np.array(SUBJECTS), np.array(SUBJECTS, dtype=object)])
def test_loso_never_mixes_subjects_and_covers_everything(ids):
    folds = list(loso_splits(ids))
    assert [f[0] for f in folds] == ["A", "B", "C"]
    for held_out, train, test in folds:
        assert {SUBJECTS[i] for i in test} == {held_out}
        assert held_out not in {SUBJECTS[i] for i in train}
        assert set(train.tolist()) | set(test.tolist()) == set(range(len(SUBJECTS)))
        assert not set(train.tolist()) & set(test.tolist())
        assert train.tolist() == sorted(train.tolist()) and test.tolist() == sorted(test.tolist())
    # Every window is tested exactly once across the folds.
    all_test = sorted(i for _, _, test in folds for i in test.tolist())
    assert all_test == list(range(len(SUBJECTS)))


def test_loso_folds_follow_sorted_subject_ids():
    folds = list(loso_splits([3, 1, 2, 1, 3]))  # SYNTHETIC integer ids
    assert [f[0] for f in folds] == [1, 2, 3]
    assert folds[0][2].tolist() == [1, 3]


def test_loso_needs_two_subjects_and_known_ids():
    with pytest.raises(ValueError):
        list(loso_splits(["A", "A"]))
    with pytest.raises(ValueError):
        list(loso_splits(["A", None, "B"]))
    with pytest.raises(ValueError):
        list(loso_splits(np.array([1.0, float("nan"), 2.0])))  # missing value from pandas


def test_loso_on_a_windowset():
    sets = [
        windows_from_recording(np.zeros((300, 3)), [0] * 300, subj, 100, 1.0, 0.5)
        for subj in ("S02", "S01", "S02")
    ]
    ws = WindowSet.concat(sets)
    folds = {s: (tr, te) for s, tr, te in loso_splits(ws.subject_ids)}
    assert list(folds) == ["S01", "S02"]
    assert folds["S01"][1].tolist() == list(range(5, 10))
    x_train = ws.windows[folds["S01"][0]]
    assert x_train.shape == (10, 100, 3)


def test_leak_checker_refuses_shared_subject():
    with pytest.raises(LeakageError):
        assert_no_subject_leak(SUBJECTS, train_idx=[0, 2, 3], test_idx=[1, 4])  # A on both sides
    with pytest.raises(LeakageError):
        assert_no_subject_leak(SUBJECTS, train_idx=[0, 1], test_idx=[1, 2])  # shared index
    with pytest.raises(LeakageError):
        assert_no_subject_leak(SUBJECTS, train_idx=[], test_idx=[1])
    with pytest.raises(LeakageError):
        assert_no_subject_leak(SUBJECTS, train_idx=[0, 99], test_idx=[2])
    with pytest.raises(LeakageError):
        assert_no_subject_leak(SUBJECTS, train_idx=[0, -1], test_idx=[2])
    with pytest.raises(LeakageError):  # boolean masks are not index arrays
        assert_no_subject_leak(SUBJECTS, train_idx=np.ones(9, bool), test_idx=[2])
    assert_no_subject_leak(SUBJECTS, train_idx=[0, 1, 5], test_idx=[2, 4])  # A vs B is fine
    assert_no_subject_leak(np.array(SUBJECTS), np.array([0, 1, 5]), np.array([2, 4]))


def test_confusion_hand_computed():
    y_true = [1, 1, 1, 0, 0, 0, 0, 0]
    y_pred = [1, 1, 0, 1, 0, 0, 0, 0]
    for t, p in ((y_true, y_pred), (np.array(y_true), np.array(y_pred, dtype=bool))):
        c = confusion_counts(t, p)
        assert (c.tp, c.fp, c.tn, c.fn) == (2, 1, 4, 1)
        assert c.sensitivity == pytest.approx(2 / 3)
        assert c.specificity == pytest.approx(4 / 5)
    assert confusion_counts([], []) == Confusion()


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
    assert count_alarm_events(np.array([1, 1, 1])) == 1
    assert count_alarm_events([]) == 0
    assert count_alarm_events([0, 0]) == 0
    # With min_gap=2 the single quiet window between two runs does not split the event.
    assert count_alarm_events([1, 0, 1, 0, 0, 1], min_gap=2) == 2
    with pytest.raises(ValueError):
        count_alarm_events([1], min_gap=0)


def test_binarize_per_subject_and_pooled():
    assert binarize([0, 1, 2, 1, 0], positive=(1, 2)).tolist() == [0, 1, 1, 1, 0]
    assert binarize(np.array([0, 1, 2]), positive={2}).tolist() == [0, 0, 1]
    subj = ["A", "A", "B", "B"]
    y_true = [1, 0, 1, 0]
    y_pred = np.array([1, 1, 0, 0])
    per = per_subject_confusions(subj, y_true, y_pred)
    assert list(per) == ["A", "B"]
    assert per["A"] == Confusion(tp=1, fp=1, tn=0, fn=0)
    assert per["B"] == Confusion(tp=0, fp=0, tn=1, fn=1)
    assert pooled(per.values()) == Confusion(tp=1, fp=1, tn=1, fn=1)
    with pytest.raises(ValueError):
        per_subject_confusions(subj, y_true, y_pred[:3])


def test_normalize_subject_id_strips_edges_and_upper_cases_strings():
    from loso import normalize_subject_id

    assert normalize_subject_id(" sa01\t") == "SA01"
    assert normalize_subject_id("a9e866") == "A9E866"
    assert normalize_subject_id(7) == 7  # integers are left alone
    assert normalize_subject_id("sisfall:sa01") == "SISFALL:SA01"


def test_blank_subject_id_is_rejected_like_a_missing_one():
    with pytest.raises(ValueError, match="None/NaN"):
        list(loso_splits(["SA01", "  ", "SA02"]))


def test_per_subject_confusions_merge_spellings_of_one_subject():
    per = per_subject_confusions(["SA01", "sa01", "SA02"], [1, 0, 0], [1, 1, 0])
    assert list(per) == ["SA01", "SA02"]
    assert per["SA01"] == Confusion(tp=1, fp=1)


# ---- event counting (added 2026-12-15) ---------------------------------------------------------


def test_event_counts_hand_computed():
    from loso import EventCounts, event_counts

    #            event A (caught)   event B (missed)    false alarm run
    y_true = [0, 1, 1, 1, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0]
    y_pred = [0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0]
    assert event_counts(y_true, y_pred) == EventCounts(n_events=2, n_detected=1, n_false_alarms=1)


def test_one_alarm_touching_two_events_detects_both_and_is_not_false():
    from loso import EventCounts, event_counts

    y_true = [1, 1, 0, 1, 1]
    y_pred = [0, 1, 1, 1, 0]
    assert event_counts(y_true, y_pred) == EventCounts(n_events=2, n_detected=2, n_false_alarms=0)


def test_alarm_runs_merge_across_short_gaps_like_count_alarm_events():
    from loso import event_counts

    y_true = [0] * 10
    y_pred = [1, 0, 1, 0, 0, 0, 1, 0, 0, 0]
    assert event_counts(y_true, y_pred, min_gap=1).n_false_alarms == 3
    assert event_counts(y_true, y_pred, min_gap=2).n_false_alarms == 2
    assert count_alarm_events(y_pred, min_gap=2) == 2


def test_event_counts_empty_and_validation():
    from loso import EventCounts, event_counts

    assert event_counts([], []) == EventCounts(0, 0, 0)
    assert event_counts([1, 1], [0, 0]) == EventCounts(1, 0, 0)
    with pytest.raises(ValueError):
        event_counts([0, 1], [0])
    with pytest.raises(ValueError):
        event_counts([0, 1], [0, 1], min_gap=0)


def test_event_counts_add_up():
    from loso import EventCounts

    assert EventCounts(2, 1, 3) + EventCounts(1, 1, 0) == EventCounts(3, 2, 3)
    assert math.isnan(EventCounts(0, 0, 0).sensitivity)
    assert EventCounts(4, 3, 0).sensitivity == 0.75


def test_detection_delays_in_window_steps():
    from loso import detection_delays

    #          event A: alarm 2 steps in   event B: missed   event C: alarm at once
    y_true = [0, 1, 1, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 0]
    y_pred = [1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0]
    # The alarm at index 0 lies before event A and does not count for it.
    assert detection_delays(y_true, y_pred) == [2, 0]


def test_detection_delays_validation():
    from loso import detection_delays

    assert detection_delays([], []) == []
    with pytest.raises(ValueError):
        detection_delays([1, 0], [1])
