# AI-DRAFT: tooling written by an AI assistant. Review and understand it before use (rule A3.3).
"""SisFall trials -> labelled windows in the project convention (a ``WindowSet``).

Decisions applied here (``docs/decisions.md``):

* No. 18 (team, 2026-12-15): the WHOLE fall trial (F01-F15) is labelled 1, the whole activity
  trial (D01-D19) 0. A fall trial (~15 s) also holds walking/standing before the fall and
  lying after it; those windows are labelled 1 too.
* No. 19 (team, 2026-12-15): subject ids are normalised (``loso.normalize_subject_id``).

Every window also carries ``<folder>/<file stem>`` as recording id, so ``evaluate.py`` reports
event-level metrics: a fall trial counts as detected if any of its windows raises an alarm.

Subject id comes from the FOLDER (``SA15/``), not the file name, when the folder looks like a
subject id. Reason (found 2026-12-15 in the team's copy, SisFall v1.0): ``SA15/`` holds five
files named ``D17_SE15_R01..R05``; ``SE15/`` has its own five with different content, and
``SA15/`` has no ``D17_SA15`` files (155 files, like the other adult folders). Taking the name
would put SA15's data under SE15 (a person on both sides of a fold) and merge two recordings.
Such files are listed in ``BuildReport.name_mismatches``.

Units and axes (``SISFALL_CONFIG``), sources:

* scale: the dataset's own ``Readme.txt`` (read 2026-12-15 from the team's copy):
  ``value = (2 * Range) / 2**Resolution * counts``; ADXL345 13 bit, +-16 g; ITG3200 16 bit,
  +-2000 deg/s; 200 Hz. Known caveat: the ITG-3200 datasheet rev 1.4 gives 14.375 LSB per
  deg/s instead of the formula's 16.384, i.e. the gyro may read ~14 % high
  (``docs/research/imu-axes.md`` 2.3, NOT verified). The Readme formula is used, as the
  dataset authors describe it;
* axes: SisFall paper (x right, y down, z forward) mapped to the project frame (x forward,
  y left, z up): ax = +Z, ay = -X, az = -Y. The sign of Y was MEASURED on the team's copy on
  2026-12-15: in all 380 D15/D16 trials (start standing) the first second reads about -1 g on
  Y (median -0.977 g, |a| 1.004 g). The gyro axes are ASSUMED to match the accelerometer's
  (not verified); the MMA8451Q accelerometer (columns 7-9) is not used.

Gravity / orientation handling is still open (``preprocess.py`` TODO): the windows keep
gravity in the accelerometer channels.

Command line (from ``ml/``)::

    python src/sisfall_dataset.py data/raw/sisfall/SisFall_dataset \
        --window-s 2 --step-s 0.5 --out data/processed/sisfall_w2_s0.5.npz
"""

from __future__ import annotations

import argparse
import re
import sys
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path

import numpy as np

if __package__ in (None, ""):  # run as a script: make sibling modules importable
    sys.path.insert(0, str(Path(__file__).resolve().parent))

from loso import normalize_subject_id
from preprocess import ChannelSpec, DatasetConfig, convert_recording, select_channels
from sisfall_io import parse_trial_name, read_trial
from windowing import WindowSet, save_windowset, windows_from_recording

ADXL345_G_PER_COUNT = 2 * 16 / 2**13
ITG3200_DPS_PER_COUNT = 2 * 2000 / 2**16

# Native columns: 0-2 ADXL345 X, Y, Z; 3-5 ITG3200 X, Y, Z; 6-8 MMA8451Q X, Y, Z.
SISFALL_CONFIG = DatasetConfig(
    name="sisfall-adxl345-itg3200",
    sample_rate_hz=200.0,
    channels=(
        ChannelSpec("ax", source=2, scale=ADXL345_G_PER_COUNT),
        ChannelSpec("ay", source=0, scale=-ADXL345_G_PER_COUNT),
        ChannelSpec("az", source=1, scale=-ADXL345_G_PER_COUNT),
        ChannelSpec("gx", source=5, scale=ITG3200_DPS_PER_COUNT),
        ChannelSpec("gy", source=3, scale=-ITG3200_DPS_PER_COUNT),
        ChannelSpec("gz", source=4, scale=-ITG3200_DPS_PER_COUNT),
    ),
)

FALL, NO_FALL = 1, 0
_SUBJECT_FOLDER = re.compile(r"S[AE]\d{2}")


@dataclass(frozen=True)
class BuildReport:
    n_trials: int
    n_fall_trials: int
    n_skipped_short: int
    name_mismatches: tuple[str, ...] = ()  # "folder/file" where the name names another subject


def trial_subject(path: str | Path) -> str:
    """Subject of a trial: its folder name if that looks like a subject id, else the file name."""
    folder = Path(path).parent.name
    if _SUBJECT_FOLDER.fullmatch(folder):
        return normalize_subject_id(folder)
    return normalize_subject_id(parse_trial_name(Path(path).name).subject)


def trial_windows(
    path: str | Path,
    window_s: float,
    step_s: float,
    channels: Sequence[str] | None = None,
    config: DatasetConfig = SISFALL_CONFIG,
) -> WindowSet | None:
    """Windows of one trial at 100 Hz, every window labelled by the trial (decision 18).

    Returns ``None`` when the trial is shorter than one window.
    """
    info, raw = read_trial(path)
    x = convert_recording(raw, config)
    names = config.channel_names
    if channels is not None:
        x, names = select_channels(x, names, channels), tuple(channels)
    label = FALL if info.is_fall else NO_FALL
    p = Path(path)
    ws = windows_from_recording(
        x, np.full(x.shape[0], label, dtype=np.int64), trial_subject(p),
        rate_hz=100.0, window_s=window_s, step_s=step_s, channels=names,
        recording_id=f"{p.parent.name}/{p.stem}",
    )  # fmt: skip
    return ws if len(ws) else None


def _trial_files(root: Path) -> list[Path]:
    files = []
    for p in sorted(root.glob("*/*.txt")):
        try:
            parse_trial_name(p.name)
        except ValueError:
            continue  # Readme, notes, anything that is not a trial
        files.append(p)
    return files


def build_sisfall_windows(
    root: str | Path,
    window_s: float,
    step_s: float,
    channels: Sequence[str] | None = None,
) -> tuple[WindowSet, BuildReport]:
    """All trials under ``root/<subject>/`` joined into one ``WindowSet`` (float32)."""
    files = _trial_files(Path(root))
    if not files:
        raise ValueError(f"no SisFall trial files found under {root}")
    sets, short, falls, mismatches = [], 0, 0, []
    for p in files:
        info = parse_trial_name(p.name)
        falls += info.is_fall
        if trial_subject(p) != normalize_subject_id(info.subject):
            mismatches.append(f"{p.parent.name}/{p.name}")
        ws = trial_windows(p, window_s, step_s, channels)
        if ws is None:
            short += 1
        else:
            sets.append(ws)
    if not sets:
        raise ValueError("every trial is shorter than one window")
    return WindowSet.concat(sets), BuildReport(len(files), falls, short, tuple(mismatches))


def main(argv: Sequence[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("root", type=Path, help="folder with SA01/, SE01/, ... (SisFall_dataset)")
    p.add_argument("--window-s", type=float, required=True, help="window length, seconds")
    p.add_argument("--step-s", type=float, required=True, help="window step, seconds")
    p.add_argument("--channels", nargs="+", default=None, help="subset, e.g. ax ay az")
    p.add_argument("--out", type=Path, required=True, help=".npz to write")
    args = p.parse_args(argv)

    ws, report = build_sisfall_windows(args.root, args.window_s, args.step_s, args.channels)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    save_windowset(ws, args.out)
    n_fall = int(np.count_nonzero(ws.labels == FALL))
    print(f"trials: {report.n_trials} ({report.n_fall_trials} falls), "
          f"skipped as shorter than a window: {report.n_skipped_short}")  # fmt: skip
    if report.name_mismatches:
        print(f"subject taken from the folder, file name disagrees ({len(report.name_mismatches)}):"
              f" {' '.join(report.name_mismatches)}")  # fmt: skip
    print(f"windows: {len(ws)} ({n_fall} labelled fall), subjects: "
          f"{len(set(ws.subject_ids.tolist()))}, channels: {' '.join(ws.channels)}")  # fmt: skip
    print(f"written to {args.out} ({ws.windows.nbytes / 2**20:.0f} MiB of windows)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
