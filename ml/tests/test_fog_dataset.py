# AI-DRAFT: tests written by an AI assistant. Review and understand them before use (rule A3.3).
"""Kaggle FoG -> labelled windows, on SYNTHETIC files in the Zenodo copy's layout."""

from __future__ import annotations

from pathlib import Path

import numpy as np
import pytest

from fog_dataset import (
    CLASS_IDS,
    build_fog_windows,
    main,
    nearest_source_index,
)
from windowing import load_windowset

G = 9.80665


def write_csv(path: Path, header: list[str], rows: list[list]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fmt = lambda v: ("true" if v else "false") if isinstance(v, bool) else str(v)
    lines = [",".join(header)] + [",".join(fmt(v) for v in r) for r in rows]
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def tdcsfog_file(root: Path, file_id: str, n: int, turn: tuple[int, int] | None = None) -> None:
    rows = []
    for i in range(n):
        t = int(turn is not None and turn[0] <= i < turn[1])
        rows.append([i, -G, 0.0, 0.5 * G, 0, t, 0])
    header = ["Time", "AccV", "AccML", "AccAP", "StartHesitation", "Turn", "Walking"]
    write_csv(root / "train" / "tdcsfog" / f"{file_id}.csv", header, rows)


def defog_file(
    root: Path,
    file_id: str,
    n: int,
    invalid: list[tuple[int, int]],
    walking: tuple[int, int] | None = None,
    sh: tuple[int, int] | None = None,
) -> None:
    rows = []
    for i in range(n):
        ok = not any(a <= i < b for a, b in invalid)
        w = int(walking is not None and walking[0] <= i < walking[1])
        s = int(sh is not None and sh[0] <= i < sh[1])
        rows.append([i, -1.0, 0.25, 0.0, s, 0, w, ok, ok])
    header = [
        "Time",
        "AccV",
        "AccML",
        "AccAP",
        "StartHesitation",
        "Turn",
        "Walking",
        "Valid",
        "Task",
    ]
    write_csv(root / "train" / "defog" / f"{file_id}.csv", header, rows)


def metadata(root: Path, family: str, pairs: dict[str, str]) -> None:
    rows = [[fid, subj, 1, "on"] for fid, subj in pairs.items()]
    write_csv(root / f"{family}_metadata.csv", ["Id", "Subject", "Visit", "Medication"], rows)


@pytest.fixture
def root(tmp_path):
    r = tmp_path / "Competition Dataset"
    # tdcsfog at 128 Hz: 640 rows = 5 s; Turn from 2 s to 4 s
    tdcsfog_file(r, "t1", 640, turn=(256, 512))
    metadata(r, "tdcsfog", {"t1": "ab12cd"})
    # defog at 100 Hz: invalid 0-1 s and 4-4.5 s; Walking in the first valid part
    defog_file(r, "d1", 700, invalid=[(0, 100), (400, 450)], walking=(100, 250), sh=(500, 700))
    metadata(r, "defog", {"d1": "ef34ab"})
    return r


def test_class_ids():
    assert CLASS_IDS == {"StartHesitation": 1, "Turn": 2, "Walking": 3}


def test_nearest_source_index_maps_the_new_rate_back_to_input_rows():
    idx = nearest_source_index(n_src=640, n_dst=500, src_rate_hz=128, dst_rate_hz=100)
    assert idx[0] == 0 and idx[-1] <= 639
    assert idx[200] == 256  # 2.00 s
    assert idx.tolist() == sorted(idx.tolist())


def test_tdcsfog_is_converted_to_g_resampled_and_labelled(root):
    ws, report = build_fog_windows(root, window_s=2.0, step_s=1.0, families=("tdcsfog",))
    # 5 s at 100 Hz = 500 samples -> windows at 0, 100, 200, 300
    assert ws.starts.tolist() == [0, 100, 200, 300]
    # Turn covers 2-4 s: window 1-3 s is half Turn (>= 0.5 -> Turn), 0-2 s has none
    assert ws.labels.tolist() == [0, 2, 2, 2]
    assert ws.channels == ("ax", "ay", "az")
    mid = ws.windows[:3, 50:150, :].mean(axis=(0, 1))  # away from the resampler edges
    np.testing.assert_allclose(mid, [0.5, 0.0, 1.0], atol=1e-6)  # az = -AccV in g
    assert set(ws.subject_ids.tolist()) == {"AB12CD"}
    assert set(ws.recording_ids.tolist()) == {"tdcsfog/t1"}
    assert report.n_files == 1


def test_defog_drops_windows_with_any_invalid_sample_and_splits_recordings(root):
    ws, report = build_fog_windows(root, window_s=2.0, step_s=0.5, families=("defog",))
    # valid parts: 100-400 (300 samples -> 3 windows) and 450-700 (250 -> 2 windows)
    assert ws.starts.tolist() == [100, 150, 200, 450, 500]  # absolute sample positions
    assert ws.recording_ids.tolist() == ["defog/d1@100"] * 3 + ["defog/d1@450"] * 2
    # Walking 100-250: windows 100-300 (150/200) and 150-350 (100/200) -> 3, 200-400 -> 0;
    # StartHesitation 500-700: window 450-650 (150/200) -> 1, 500-700 -> 1
    assert ws.labels.tolist() == [3, 3, 0, 1, 1]
    np.testing.assert_allclose(ws.windows[0, 0], [0.0, 0.25, 1.0])  # defog is already in g
    assert report.n_invalid_samples == 150


def test_min_overlap_is_a_parameter(root):
    ws, _ = build_fog_windows(
        root, window_s=2.0, step_s=1.0, families=("tdcsfog",), min_overlap=0.75
    )
    assert ws.labels.tolist() == [0, 0, 2, 0]


def test_both_families_together(root):
    ws, report = build_fog_windows(root, window_s=2.0, step_s=0.5)
    assert sorted(set(ws.subject_ids.tolist())) == ["AB12CD", "EF34AB"]
    assert report.n_files == 2


def test_a_file_without_a_subject_is_an_error(root):
    tdcsfog_file(root, "orphan", 640)
    with pytest.raises(ValueError, match="orphan"):
        build_fog_windows(root, window_s=2.0, step_s=0.5, families=("tdcsfog",))


def test_a_fully_invalid_defog_file_contributes_nothing(root):
    defog_file(root, "d2", 500, invalid=[(0, 500)])
    metadata(root, "defog", {"d1": "ef34ab", "d2": "ff00ff"})
    ws, report = build_fog_windows(root, window_s=2.0, step_s=0.5, families=("defog",))
    assert "FF00FF" not in set(ws.subject_ids.tolist())
    assert report.n_files == 2 and report.n_invalid_samples == 150 + 500


def test_unknown_family_is_rejected(root):
    with pytest.raises(ValueError, match="notype"):
        build_fog_windows(root, window_s=2.0, step_s=0.5, families=("notype",))


def test_cli_writes_a_loadable_windowset(root, tmp_path, capsys):
    out = tmp_path / "processed" / "fog.npz"
    code = main([str(root), "--window-s", "2", "--step-s", "0.5", "--out", str(out)])
    assert code == 0
    ws = load_windowset(out)
    assert ws.recording_ids is not None and len(ws) > 0
    printed = capsys.readouterr().out
    assert "files: 2" in printed and "Walking" in printed
