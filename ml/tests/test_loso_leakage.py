# AI-DRAFT: tests written by an AI assistant. Review before relying on them (rule A3.3).
"""Leakage tests for leave-one-subject-out: from recordings through windows to folds.

``test_loso.py`` checks the splitter on hand-made id lists. These tests follow the whole path
a training script takes (recordings -> ``windows_from_recording`` -> ``WindowSet.concat`` ->
``loso_splits``) and look at the window CONTENT, not just at the ids: every recording is filled
with a constant that names its subject and its recording, so a window that ends up on the wrong
side of a fold, or with the wrong subject id, is visible. All data is SYNTHETIC.
"""

from __future__ import annotations

import numpy as np
import pytest
from sklearn.model_selection import KFold

import loso
from loso import (
    Confusion,
    LeakageError,
    assert_no_subject_leak,
    confusion_counts,
    loso_splits,
    per_subject_confusions,
    pooled,
)
from windowing import WindowSet, windows_from_recording

RATE_HZ = 10.0
WINDOW_S, STEP_S = 1.0, 0.5  # 10-sample windows, step 5


def _recording_value(subject: int, recording: int) -> float:
    """Constant that identifies one recording: subject in the hundreds, recording in the ones."""
    return float(subject * 100 + recording)


def _build(layout: list[tuple[int, int, int]]) -> WindowSet:
    """Join recordings ``(subject, recording, n_samples)`` in the given order into one set."""
    sets = []
    for subject, recording, n in layout:
        x = np.full((n, 3), _recording_value(subject, recording))
        sets.append(
            windows_from_recording(
                x, np.zeros(n, dtype=int), f"S{subject:02d}", RATE_HZ, WINDOW_S, STEP_S
            )
        )
    return WindowSet.concat(sets)


# Several recordings per subject, interleaved so that no subject's recordings are adjacent
# (like SisFall trials or the Kaggle FoG files of one person).
LAYOUT = [
    (3, 1, 60),
    (1, 1, 50),
    (2, 1, 40),
    (1, 2, 70),
    (3, 2, 55),
    (2, 2, 45),
    (1, 3, 30),
    (2, 3, 80),
]


def _subject_of_value(value: float) -> str:
    return f"S{int(value) // 100:02d}"


def test_windows_carry_the_subject_id_of_their_own_recording() -> None:
    ws = _build(LAYOUT)

    values = ws.windows[:, 0, 0]  # constant per recording, so any sample tells the recording
    assert [_subject_of_value(v) for v in values] == ws.subject_ids.tolist()


def test_every_fold_tests_only_the_held_out_subject_in_content_not_only_in_ids() -> None:
    ws = _build(LAYOUT)

    n_folds = 0
    for held_out, train, test in loso_splits(ws.subject_ids):
        n_folds += 1
        test_subjects = {_subject_of_value(v) for v in ws.windows[test][:, 0, 0]}
        train_subjects = {_subject_of_value(v) for v in ws.windows[train][:, 0, 0]}
        assert test_subjects == {held_out}
        assert held_out not in train_subjects
    assert n_folds == 3


def test_all_windows_of_a_recording_stay_on_one_side_of_every_fold() -> None:
    ws = _build(LAYOUT)
    recording_of_window = ws.windows[:, 0, 0]

    for _, train, test in loso_splits(ws.subject_ids):
        in_train = set(recording_of_window[train].tolist())
        in_test = set(recording_of_window[test].tolist())
        assert not in_train & in_test


def test_each_window_is_tested_exactly_once_over_all_folds() -> None:
    ws = _build(LAYOUT)

    tested = np.concatenate([test for _, _, test in loso_splits(ws.subject_ids)])

    assert sorted(tested.tolist()) == list(range(len(ws)))


def test_result_does_not_depend_on_the_order_of_the_recordings() -> None:
    rng = np.random.default_rng(0)  # SYNTHETIC shuffles
    reference = None
    for _ in range(5):
        layout = [LAYOUT[i] for i in rng.permutation(len(LAYOUT))]
        ws = _build(layout)
        sizes = {
            held_out: (train.size, test.size)
            for held_out, train, test in loso_splits(ws.subject_ids)
        }
        reference = reference or sizes
        assert sizes == reference


def test_random_layouts_never_leak() -> None:
    rng = np.random.default_rng(1)  # SYNTHETIC
    for _ in range(30):
        n_subjects = int(rng.integers(2, 9))
        ids = rng.integers(0, n_subjects, size=int(rng.integers(n_subjects, 60)))
        ids = np.concatenate([np.arange(n_subjects), ids])  # every subject occurs at least once
        rng.shuffle(ids)
        for held_out, train, test in loso_splits(ids):
            assert set(ids[test].tolist()) == {held_out}
            assert held_out not in set(ids[train].tolist())
            assert train.size + test.size == ids.size


def test_loso_refuses_a_splitter_that_ignores_subjects(monkeypatch: pytest.MonkeyPatch) -> None:
    """The docstring promises that a later change of splitter fails loudly. Hold it to that."""

    class LeakySplitter:
        """Splits by window position and takes no notice of the groups."""

        def split(self, X, y=None, groups=None):
            return KFold(n_splits=3).split(X)

    monkeypatch.setattr(loso, "LeaveOneGroupOut", LeakySplitter)
    ids = ["A", "B", "C"] * 4  # every KFold chunk contains all three subjects

    with pytest.raises(LeakageError):
        list(loso_splits(ids))


def test_leak_checker_flags_one_subject_hidden_among_many_windows() -> None:
    ids = np.array(["A"] * 20 + ["B"] * 20 + ["C"] * 20, dtype=object)
    train = np.delete(np.arange(0, 40), 5)  # window 5 (subject A) is not in train ...
    test = np.concatenate([np.arange(40, 60), [5]])  # ... but sneaks into the test side

    with pytest.raises(LeakageError, match="A"):
        assert_no_subject_leak(ids, train, test)


def test_mixed_id_types_are_rejected_instead_of_silently_sorted() -> None:
    with pytest.raises(TypeError):
        list(loso_splits([1, "1", "a", 2]))


def test_ids_that_differ_only_in_spelling_are_distinct_subjects_known_gap() -> None:
    """KNOWN GAP, not a feature: 'SA01', 'sa01' and ' SA01' are three people to this code.

    If one person is spelled two ways in the metadata, that person lands on both sides of a
    fold and nothing here notices. Normalise ids when building ``WindowSet.subject_ids``
    (and prefix them per dataset, e.g. ``"sisfall:SA01"``). If a check for this is added later,
    update this test.
    """
    folds = [held_out for held_out, _, _ in loso_splits(["SA01", "sa01", " SA01", "SA02"])]

    assert sorted(folds) == [" SA01", "SA01", "SA02", "sa01"]


def test_per_subject_confusions_add_up_to_the_confusion_of_all_windows() -> None:
    rng = np.random.default_rng(2)  # SYNTHETIC predictions
    ids = np.array(["A", "B", "C"] * 20, dtype=object)
    y_true = rng.integers(0, 2, size=ids.size)
    y_pred = rng.integers(0, 2, size=ids.size)

    per = per_subject_confusions(ids, y_true, y_pred)

    assert pooled(per.values()) == confusion_counts(y_true, y_pred)
    assert sum(c.tp + c.fp + c.tn + c.fn for c in per.values()) == ids.size
    assert all(isinstance(c, Confusion) for c in per.values())


def test_pooling_fold_results_equals_scoring_all_held_out_windows_at_once() -> None:
    ws = _build(LAYOUT)
    rng = np.random.default_rng(3)  # SYNTHETIC "model output"
    y_true = rng.integers(0, 2, size=len(ws))
    y_pred = rng.integers(0, 2, size=len(ws))

    fold_results = [
        confusion_counts(y_true[test], y_pred[test]) for _, _, test in loso_splits(ws.subject_ids)
    ]

    assert pooled(fold_results) == confusion_counts(y_true, y_pred)
