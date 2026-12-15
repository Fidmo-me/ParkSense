# AI-DRAFT: tests written by an AI assistant. Review and understand them before use (rule A3.3).
"""SisFall -> labelled windows, on SYNTHETIC files written in the SisFall text format."""

from __future__ import annotations

from pathlib import Path

import numpy as np
import pytest

from preprocess import PROJECT_CHANNELS
from sisfall_dataset import (
    ADXL345_G_PER_COUNT,
    ITG3200_DPS_PER_COUNT,
    SISFALL_CONFIG,
    build_sisfall_windows,
    main,
    trial_windows,
)
from windowing import load_windowset


def write_trial(folder: Path, name: str, rows: np.ndarray) -> Path:
    """Write ``rows`` (n, 9) the way SisFall does: right-aligned, ';' and CRLF per row."""
    folder.mkdir(parents=True, exist_ok=True)
    text = "".join(",".join(f"{v:5d}" for v in row) + ";\r\n" for row in rows)
    path = folder / name
    path.write_bytes(text.encode("ascii"))
    return path


def standing(n: int) -> np.ndarray:
    """Raw counts of a person standing still: ADXL345 and MMA8451Q Y read -1 g, rest zero."""
    rows = np.zeros((n, 9), dtype=int)
    rows[:, 1] = -256  # ADXL345: 1/256 g per count
    rows[:, 7] = -1024  # MMA8451Q (not used by the config)
    return rows


def test_scale_factors_follow_the_readme_formula():
    # Readme: value = (2 * Range) / 2**Resolution * counts
    assert ADXL345_G_PER_COUNT == 2 * 16 / 2**13 == 1 / 256
    assert ITG3200_DPS_PER_COUNT == 2 * 2000 / 2**16


def test_config_maps_sisfall_axes_to_the_project_frame():
    # SisFall frame (paper): x right, y down, z forward. Project: x forward, y left, z up.
    raw = np.zeros((4, 9))
    raw[0, 1] = -256  # standing: Y reads -1 g
    raw[1, 0] = 256  # +1 g to the right
    raw[2, 2] = 256  # +1 g forward
    raw[3, 3:6] = (1000, 2000, 3000)  # gyro X, Y, Z
    from preprocess import apply_mapping

    out = apply_mapping(raw, SISFALL_CONFIG)
    assert SISFALL_CONFIG.channel_names == PROJECT_CHANNELS
    assert SISFALL_CONFIG.sample_rate_hz == 200.0
    np.testing.assert_allclose(out[0, :3], [0, 0, 1])  # up = +1 g
    np.testing.assert_allclose(out[1, :3], [0, -1, 0])  # right = minus left
    np.testing.assert_allclose(out[2, :3], [1, 0, 0])  # forward
    g = ITG3200_DPS_PER_COUNT
    np.testing.assert_allclose(out[3, 3:], [3000 * g, -1000 * g, -2000 * g])


def test_fall_trial_is_labelled_fall_in_every_window(tmp_path):
    path = write_trial(tmp_path / "SA01", "F05_SA01_R02.txt", standing(800))
    ws = trial_windows(path, window_s=2.0, step_s=0.5)
    # 800 samples at 200 Hz = 400 at 100 Hz -> (400 - 200) // 50 + 1 = 5 windows
    assert len(ws) == 5
    assert ws.labels.tolist() == [1] * 5
    assert ws.subject_ids.tolist() == ["SA01"] * 5
    assert ws.recording_ids.tolist() == ["SA01/F05_SA01_R02"] * 5  # folder/file: unique
    assert ws.channels == PROJECT_CHANNELS
    assert ws.windows.shape == (5, 200, 6)
    # standing still: az about +1 g after resampling (edges of the resampler aside)
    assert abs(float(np.median(ws.windows[:, :, 2])) - 1.0) < 1e-3


def test_adl_trial_is_labelled_no_fall(tmp_path):
    path = write_trial(tmp_path / "SE06", "D17_SE06_R01.txt", standing(600))
    ws = trial_windows(path, window_s=2.0, step_s=1.0)
    assert set(ws.labels.tolist()) == {0}
    assert set(ws.subject_ids.tolist()) == {"SE06"}


def test_trial_shorter_than_a_window_gives_no_windows(tmp_path):
    path = write_trial(tmp_path / "SA02", "D01_SA02_R01.txt", standing(300))  # 1.5 s
    assert trial_windows(path, window_s=2.0, step_s=0.5) is None


def test_channel_subset(tmp_path):
    path = write_trial(tmp_path / "SA01", "F01_SA01_R01.txt", standing(800))
    ws = trial_windows(path, window_s=2.0, step_s=0.5, channels=("ax", "ay", "az"))
    assert ws.channels == ("ax", "ay", "az")
    assert ws.windows.shape[2] == 3


def test_build_walks_subject_folders_and_skips_other_files(tmp_path):
    root = tmp_path / "SisFall_dataset"
    write_trial(root / "SA01", "F01_SA01_R01.txt", standing(800))
    write_trial(root / "SA01", "D01_SA01_R01.txt", standing(600))
    write_trial(root / "SE01", "D07_SE01_R01.txt", standing(600))
    write_trial(root / "SE01", "D08_SE01_R01.txt", standing(100))  # too short
    (root / "Readme.txt").write_text("not a trial", encoding="ascii")
    (root / "SA01" / "notes.txt").write_text("not a trial either", encoding="ascii")

    ws, report = build_sisfall_windows(root, window_s=2.0, step_s=0.5)

    assert report.n_trials == 4
    assert report.n_skipped_short == 1
    assert report.n_fall_trials == 1
    assert sorted(set(ws.subject_ids.tolist())) == ["SA01", "SE01"]
    # F01: 5 windows of 1; D01 and D07: 300 samples -> 3 windows each of 0
    assert sorted(ws.labels.tolist()) == [0] * 6 + [1] * 5


def test_build_without_trials_is_an_error(tmp_path):
    (tmp_path / "SA01").mkdir()
    with pytest.raises(ValueError, match="no SisFall trial"):
        build_sisfall_windows(tmp_path, window_s=2.0, step_s=0.5)


def test_cli_writes_a_loadable_windowset(tmp_path, capsys):
    root = tmp_path / "SisFall_dataset"
    write_trial(root / "SA01", "F01_SA01_R01.txt", standing(800))
    write_trial(root / "SA02", "D01_SA02_R01.txt", standing(800))
    out = tmp_path / "processed" / "sisfall.npz"

    code = main([str(root), "--window-s", "2", "--step-s", "0.5", "--out", str(out)])

    assert code == 0
    ws = load_windowset(out)
    assert len(ws) == 10 and ws.channels == PROJECT_CHANNELS
    printed = capsys.readouterr().out
    assert "trials: 2" in printed and "windows: 10" in printed


def test_subject_comes_from_the_folder_when_the_file_name_disagrees(tmp_path):
    # Real case in SisFall v1.0: SA15/ holds D17_SE15_R01..R05, which are not SE15's files
    # (SE15/ has its own, with different content) and SA15/ has no D17_SA15 files.
    path = write_trial(tmp_path / "SA15", "D17_SE15_R01.txt", standing(600))
    ws = trial_windows(path, window_s=2.0, step_s=0.5)
    assert set(ws.subject_ids.tolist()) == {"SA15"}
    assert set(ws.recording_ids.tolist()) == {"SA15/D17_SE15_R01"}


def test_subject_falls_back_to_the_file_name_outside_subject_folders(tmp_path):
    path = write_trial(tmp_path / "loose", "D01_SA03_R01.txt", standing(600))
    assert set(trial_windows(path, window_s=2.0, step_s=0.5).subject_ids.tolist()) == {"SA03"}


def test_build_reports_files_whose_name_disagrees_with_the_folder(tmp_path):
    root = tmp_path / "SisFall_dataset"
    write_trial(root / "SA15", "D17_SE15_R01.txt", standing(600))
    write_trial(root / "SE15", "D17_SE15_R01.txt", standing(600))
    ws, report = build_sisfall_windows(root, window_s=2.0, step_s=0.5)
    assert report.name_mismatches == ("SA15/D17_SE15_R01.txt",)
    assert len(set(ws.recording_ids.tolist())) == 2  # the two recordings stay apart
    assert sorted(set(ws.subject_ids.tolist())) == ["SA15", "SE15"]
