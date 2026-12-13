# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Tests for windowing.py. All data here is SYNTHETIC."""

import pytest

from windowing import (
    WindowSet,
    label_windows,
    n_windows,
    window_params,
    window_starts,
    windows_from_recording,
)


def test_window_params_and_count_arithmetic():
    assert window_params(100, 2.0, 0.5) == (200, 50)
    # 10 s at 100 Hz: (1000 - 200) // 50 + 1 = 17
    assert n_windows(1000, 200, 50) == 17
    assert n_windows(199, 200, 50) == 0
    assert n_windows(200, 200, 50) == 1
    assert n_windows(249, 200, 50) == 1
    assert n_windows(250, 200, 50) == 2
    assert window_starts(1000, 200, 50) == list(range(0, 801, 50))


def test_window_params_rejects_fractional_samples_and_bad_values():
    with pytest.raises(ValueError):
        window_params(100, 0.123, 0.5)
    with pytest.raises(ValueError):
        window_params(100, 2.0, 0.0)
    with pytest.raises(ValueError):
        window_params(0, 2.0, 0.5)


def test_label_rule_overlap_fraction_hand_computed():
    # SYNTHETIC: event class 1 on samples 300..399 of a 1000-sample recording.
    labels = [0] * 1000
    for i in range(300, 400):
        labels[i] = 1
    starts = window_starts(1000, 200, 50)
    got = label_windows(labels, starts, 200, min_overlap=0.5)
    # Overlap with [300,400): s=150 -> 50 (0.25), s=200,250,300 -> 100 (0.5), s=350 -> 50.
    assert [s for s, lab in zip(starts, got, strict=True) if lab == 1] == [200, 250, 300]
    strict = label_windows(labels, starts, 200, min_overlap=0.51)
    assert set(strict) == {0}
    lenient = label_windows(labels, starts, 200, min_overlap=0.25)
    hits = [s for s, lab in zip(starts, lenient, strict=True) if lab == 1]
    assert hits == [150, 200, 250, 300, 350]


def test_label_rule_picks_largest_overlap_and_ties_go_to_smaller_class():
    labels = [0] * 10 + [1] * 3 + [2] * 5 + [0] * 2  # SYNTHETIC, window = samples 10..19
    assert label_windows(labels, [10], 10, min_overlap=0.3) == [2]
    tie = [1] * 4 + [2] * 4 + [0] * 2
    assert label_windows(tie, [0], 10, min_overlap=0.4) == [1]


def test_label_windows_rejects_window_past_end_and_bad_threshold():
    with pytest.raises(ValueError):
        label_windows([0] * 10, [5], 10)
    with pytest.raises(ValueError):
        label_windows([0] * 10, [0], 10, min_overlap=0.0)


def test_windows_from_recording_shapes_subject_and_content():
    rows = [[float(k)] * 6 for k in range(300)]  # SYNTHETIC: every channel equals sample index
    labels = [0] * 300
    ws = windows_from_recording(rows, labels, "S01", 100, 2.0, 0.5)
    assert len(ws) == n_windows(300, 200, 50) == 3
    assert ws.subject_ids == ["S01"] * 3
    assert ws.starts == [0, 50, 100]
    assert len(ws.windows[1]) == 200 and len(ws.windows[1][0]) == 6
    assert ws.windows[1][0][0] == 50.0 and ws.windows[1][-1][5] == 249.0


def test_windowset_extend_keeps_alignment():
    rows = [[0.0] * 6 for _ in range(200)]
    a = windows_from_recording(rows, [0] * 200, "A", 100, 2.0, 1.0)
    b = windows_from_recording(rows, [0] * 200, "B", 100, 2.0, 1.0)
    total = WindowSet()
    total.extend(a)
    total.extend(b)
    assert len(total) == 2
    assert total.subject_ids == ["A", "B"]
    assert len(total.labels) == len(total.starts) == 2


def test_windows_from_recording_length_mismatch():
    with pytest.raises(ValueError):
        windows_from_recording([[0.0] * 6] * 10, [0] * 9, "S", 100, 0.05, 0.05)


def test_as_numpy_optional():
    np = pytest.importorskip("numpy")
    rows = [[0.0] * 6 for _ in range(200)]
    ws = windows_from_recording(rows, [0] * 200, "A", 100, 1.0, 1.0)
    x, y, s = ws.as_numpy()
    assert isinstance(x, np.ndarray) and x.shape == (2, 100, 6)
    assert y.tolist() == [0, 0] and s.tolist() == ["A", "A"]
