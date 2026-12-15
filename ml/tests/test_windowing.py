# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Tests for windowing.py. All data here is SYNTHETIC."""

import numpy as np
import pytest

from preprocess import PROJECT_CHANNELS
from windowing import (
    WindowSet,
    label_windows,
    n_windows,
    sliding_windows,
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
    assert window_starts(1000, 200, 50).tolist() == list(range(0, 801, 50))


def test_window_params_rejects_fractional_samples_and_bad_values():
    with pytest.raises(ValueError):
        window_params(100, 0.123, 0.5)
    with pytest.raises(ValueError):
        window_params(100, 2.0, 0.0)
    with pytest.raises(ValueError):
        window_params(0, 2.0, 0.5)


def test_sliding_windows_shape_content_and_view_semantics():
    # SYNTHETIC: channel c of sample k holds 10 * k + c
    x = np.arange(30, dtype=float)[:, None] * 10 + np.arange(3)
    w = sliding_windows(x, 4, 3)
    assert w.shape == (n_windows(30, 4, 3), 4, 3) == (9, 4, 3)
    for k in range(w.shape[0]):
        np.testing.assert_array_equal(w[k], x[3 * k : 3 * k + 4])
    # A view: no copy, read-only, and it follows changes of the recording.
    assert np.shares_memory(w, x)
    assert not w.flags.writeable
    with pytest.raises(ValueError):
        w[0, 0, 0] = 1.0
    x[6, 1] = -1.0
    assert w[2, 0, 1] == -1.0 and w[1, 3, 1] == -1.0
    # An explicit copy is independent and writable.
    c = w.astype(np.float32)
    assert c.dtype == np.float32 and c.flags.writeable and not np.shares_memory(c, x)


def test_sliding_windows_short_recording_and_bad_input():
    w = sliding_windows(np.zeros((5, 2)), 6, 1)
    assert w.shape == (0, 6, 2)
    with pytest.raises(ValueError):
        sliding_windows(np.zeros(10), 2, 1)  # 1-D
    with pytest.raises(ValueError):
        sliding_windows(np.zeros((10, 2)), 2, 0)


def test_label_rule_overlap_fraction_hand_computed():
    # SYNTHETIC: event class 1 on samples 300..399 of a 1000-sample recording.
    labels = np.zeros(1000, dtype=int)
    labels[300:400] = 1
    starts = window_starts(1000, 200, 50)
    got = label_windows(labels, starts, 200, min_overlap=0.5)
    # Overlap with [300,400): s=150 -> 50 (0.25), s=200,250,300 -> 100 (0.5), s=350 -> 50.
    assert starts[got == 1].tolist() == [200, 250, 300]
    strict = label_windows(labels, starts, 200, min_overlap=0.51)
    assert set(strict.tolist()) == {0}
    lenient = label_windows(labels, starts, 200, min_overlap=0.25)
    assert starts[lenient == 1].tolist() == [150, 200, 250, 300, 350]


def test_label_rule_picks_largest_overlap_and_ties_go_to_smaller_class():
    labels = [0] * 10 + [1] * 3 + [2] * 5 + [0] * 2  # SYNTHETIC, window = samples 10..19
    assert label_windows(labels, [10], 10, min_overlap=0.3).tolist() == [2]
    assert label_windows(labels, [10], 10, min_overlap=0.6).tolist() == [0]  # 0.5 < 0.6
    tie = [1] * 4 + [2] * 4 + [0] * 2
    assert label_windows(tie, [0], 10, min_overlap=0.4).tolist() == [1]
    tie_reversed = [2] * 4 + [1] * 4 + [0] * 2
    assert label_windows(tie_reversed, [0], 10, min_overlap=0.4).tolist() == [1]
    assert label_windows([3] * 10, [0], 10, background=3).tolist() == [3]  # custom background


def _label_reference(labels, starts, length, min_overlap, background=0):
    """Plain loop version of the rule, written independently for cross-checking."""
    out = []
    for s in starts:
        seg = list(labels[s : s + length])
        best, best_frac = background, 0.0
        for cls in sorted(set(seg) - {background}):
            frac = seg.count(cls) / length
            if frac >= min_overlap and frac > best_frac:
                best, best_frac = cls, frac
        out.append(best)
    return out


@pytest.mark.parametrize("min_overlap", [0.1, 0.25, 0.5, 1.0])
def test_label_rule_matches_plain_loop_on_random_labels(min_overlap):
    rng = np.random.default_rng(0)  # SYNTHETIC random label runs with classes 0..3
    labels = np.repeat(rng.integers(0, 4, size=60), rng.integers(1, 30, size=60))
    starts = window_starts(labels.size, 40, 7)
    got = label_windows(labels, starts, 40, min_overlap=min_overlap)
    assert got.tolist() == _label_reference(labels, starts, 40, min_overlap)


def test_label_windows_rejects_window_past_end_and_bad_input():
    with pytest.raises(ValueError):
        label_windows([0] * 10, [5], 10)
    with pytest.raises(ValueError):
        label_windows([0] * 10, [0], 10, min_overlap=0.0)
    with pytest.raises(ValueError):
        label_windows([0.0, 1.0, 1.0], [0], 3)  # float labels
    assert label_windows([0] * 10, [], 5).shape == (0,)


def test_windows_from_recording_shapes_subject_and_content():
    x = np.repeat(np.arange(300, dtype=float)[:, None], 6, axis=1)  # every channel = index
    labels = np.zeros(300, dtype=int)
    labels[60:200] = 2
    ws = windows_from_recording(x, labels, "S01", 100, 2.0, 0.5, channels=PROJECT_CHANNELS)
    assert len(ws) == n_windows(300, 200, 50) == 3
    assert ws.windows.shape == (3, 200, 6)
    assert np.shares_memory(ws.windows, x)  # still a view
    assert ws.subject_ids.tolist() == ["S01"] * 3
    assert ws.starts.tolist() == [0, 50, 100]
    assert ws.labels.tolist() == [2, 2, 2]  # overlaps 140, 150, 100 of 200 samples
    assert ws.channels == PROJECT_CHANNELS
    assert ws.windows[1, 0, 0] == 50.0 and ws.windows[1, -1, 5] == 249.0


def test_windows_from_recording_rejects_bad_input():
    with pytest.raises(ValueError):
        windows_from_recording(np.zeros((10, 6)), [0] * 9, "S", 100, 0.05, 0.05)
    with pytest.raises(ValueError):
        windows_from_recording(np.zeros((10, 6)), [0] * 10, None, 100, 0.05, 0.05)
    with pytest.raises(ValueError):  # 3 channel names for 6 columns
        windows_from_recording(
            np.zeros((10, 6)), [0] * 10, "S", 100, 0.05, 0.05, channels=("ax", "ay", "az")
        )


def test_windowset_concat_keeps_alignment_and_copies_once():
    acc = ("ax", "ay", "az")
    a = windows_from_recording(np.ones((200, 3)), [0] * 200, "A", 100, 1.0, 0.5, channels=acc)
    b = windows_from_recording(np.zeros((300, 3)), [1] * 300, "B", 100, 1.0, 0.5, channels=acc)
    total = WindowSet.concat([a, b])
    assert len(total) == len(a) + len(b) == 3 + 5
    assert total.windows.dtype == np.float32 and total.windows.shape == (8, 100, 3)
    assert total.windows.flags.writeable and not np.shares_memory(total.windows, a.windows)
    assert total.subject_ids.tolist() == ["A"] * 3 + ["B"] * 5
    assert total.labels.tolist() == [0] * 3 + [1] * 5
    assert total.starts.tolist() == [0, 50, 100, 0, 50, 100, 150, 200]
    assert total.channels == acc
    assert WindowSet.concat([a], dtype=None).windows.dtype == np.float64


def test_windowset_concat_rejects_mismatched_sets():
    acc, gyr = ("ax", "ay", "az"), ("gx", "gy", "gz")
    a = windows_from_recording(np.ones((200, 3)), [0] * 200, "A", 100, 1.0, 1.0, channels=acc)
    gyro = windows_from_recording(np.ones((200, 3)), [0] * 200, "B", 100, 1.0, 1.0, channels=gyr)
    six = windows_from_recording(np.ones((200, 6)), [0] * 200, "C", 100, 1.0, 1.0)
    with pytest.raises(ValueError):
        WindowSet.concat([a, gyro])  # same shape, different channels
    with pytest.raises(ValueError):
        WindowSet.concat([a, six])
    with pytest.raises(ValueError):
        WindowSet.concat([])


# ---- recording ids (added 2026-12-15) ----------------------------------------------------------


def test_windows_from_recording_can_tag_every_window_with_its_recording():
    from windowing import WindowSet  # noqa: F401  (WindowSet is the return type)

    ws = windows_from_recording(
        np.zeros((40, 1)), np.zeros(40, dtype=int), "SA01", 10, 1, 0.5, recording_id="F01_SA01_R01"
    )
    assert ws.recording_ids.tolist() == ["F01_SA01_R01"] * len(ws)


def test_recording_ids_are_optional():
    ws = windows_from_recording(np.zeros((40, 1)), np.zeros(40, dtype=int), "SA01", 10, 1, 0.5)
    assert ws.recording_ids is None


def test_recording_ids_must_match_the_number_of_windows():
    from windowing import WindowSet

    with pytest.raises(ValueError, match="recording_ids"):
        WindowSet(np.zeros((2, 3, 1)), [0, 0], ["a", "a"], [0, 1], recording_ids=["r1"])


def test_concat_keeps_recording_ids_and_refuses_a_mix():
    from windowing import WindowSet

    def one(rec):
        return windows_from_recording(
            np.zeros((20, 1)), np.zeros(20, dtype=int), "S", 10, 1, 1, recording_id=rec
        )

    joined = WindowSet.concat([one("r1"), one("r2")])
    assert joined.recording_ids.tolist() == ["r1", "r1", "r2", "r2"]  # 2 windows each
    no_ids = windows_from_recording(np.zeros((20, 1)), np.zeros(20, dtype=int), "S", 10, 1, 1)
    assert WindowSet.concat([no_ids, no_ids]).recording_ids is None
    with pytest.raises(ValueError, match="recording ids"):
        WindowSet.concat([one("r1"), no_ids])


def test_recording_ids_survive_save_and_load(tmp_path):
    from windowing import load_windowset, save_windowset

    ws = windows_from_recording(
        np.zeros((20, 1)), np.zeros(20, dtype=int), "S", 10, 1, 1, recording_id="D01_SA01_R01"
    )
    save_windowset(ws, tmp_path / "a.npz")
    assert load_windowset(tmp_path / "a.npz").recording_ids.tolist() == ws.recording_ids.tolist()
    plain = windows_from_recording(np.zeros((20, 1)), np.zeros(20, dtype=int), "S", 10, 1, 1)
    save_windowset(plain, tmp_path / "b.npz")
    assert load_windowset(tmp_path / "b.npz").recording_ids is None
