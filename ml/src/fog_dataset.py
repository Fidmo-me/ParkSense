# AI-DRAFT: tooling written by an AI assistant. Review and understand it before use (rule A3.3).
"""Kaggle FoG (Zenodo copy, ``train/tdcsfog`` and ``train/defog``) -> labelled windows.

Decisions applied here (``docs/decisions.md``):

* No. 21 (team, 2026-12-15): the three classes are KEPT as labels StartHesitation = 1,
  Turn = 2, Walking = 3 (0 = none; no row of the real data has two classes). Score "any
  freezing" with ``evaluate.py --positive 1 2 3``; merging or not is decided at model time.
* No. 22 (team, 2026-12-15): in defog a window is DROPPED if any of its samples has
  ``Valid = false``. Each valid stretch becomes its own recording
  (``defog/<id>@<first valid sample>``), so windows and alarm runs never cross a gap.
  tdcsfog has no ``Valid`` column; all of it is used.
* No. 19: subject ids from the metadata files, normalised. No subject appears in both
  families (checked 2026-12-15), so the ids are not prefixed.

Units, rates and axes (``docs/research/imu-axes.md``, 3.1a and 3.5, measured on the data):
tdcsfog 128 Hz in m/s^2, defog 100 Hz in g; both resampled to 100 Hz and converted to g.
Axes: az = -AccV (measured: AccV reads about -1 g in every file); ax = +AccAP and
ay = +AccML are ASSUMED signs (not verified). Accelerometer only: there is no gyroscope.

Per-sample labels and the ``Valid`` flag are carried to 100 Hz by taking, for each new
sample, the input row at or just before the same time (``nearest_source_index``).
Window labels follow ``windowing.label_windows`` with ``min_overlap`` (default 0.5: a class
must cover at least half the window).

``train/notype`` is not used: it has a single ``Event`` column instead of the three classes.

Command line (from ``ml/``)::

    python src/fog_dataset.py "data/raw/competition/Competition Dataset" \
        --window-s 2 --step-s 0.5 --out data/processed/fog_w2_s0.5.npz
"""

from __future__ import annotations

import argparse
import sys
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path

import numpy as np

if __package__ in (None, ""):  # run as a script: make sibling modules importable
    sys.path.insert(0, str(Path(__file__).resolve().parent))

from fog_io import read_fog_csv, read_subject_map
from loso import normalize_subject_id
from preprocess import ChannelSpec, DatasetConfig, convert_recording
from windowing import WindowSet, save_windowset, windows_from_recording

G = 9.80665
CLASS_IDS = {"StartHesitation": 1, "Turn": 2, "Walking": 3}
CHANNELS = ("ax", "ay", "az")
FAMILIES = ("tdcsfog", "defog")


def _config(name: str, rate_hz: float, to_g: float) -> DatasetConfig:
    # native columns in the order we stack them: 0 = AccV, 1 = AccML, 2 = AccAP
    return DatasetConfig(
        name=name,
        sample_rate_hz=rate_hz,
        channels=(
            ChannelSpec("ax", source=2, scale=to_g),  # +AccAP: sign ASSUMED
            ChannelSpec("ay", source=1, scale=to_g),  # +AccML: sign ASSUMED
            ChannelSpec("az", source=0, scale=-to_g),  # -AccV: sign measured
        ),
    )


CONFIGS = {
    "tdcsfog": _config("kaggle-tdcsfog", 128.0, 1 / G),
    "defog": _config("kaggle-defog", 100.0, 1.0),
}


@dataclass(frozen=True)
class FogReport:
    n_files: int
    n_invalid_samples: int  # defog input rows with Valid = false
    n_recordings: int  # after splitting at invalid stretches


def nearest_source_index(
    n_src: int, n_dst: int, src_rate_hz: float, dst_rate_hz: float
) -> np.ndarray:
    """Input row at or just before the time of each output sample."""
    idx = np.floor(np.arange(n_dst) * (src_rate_hz / dst_rate_hz) + 1e-9).astype(np.int64)
    return np.minimum(idx, n_src - 1)


def sample_labels(cols: dict[str, np.ndarray]) -> np.ndarray:
    """0 = none, else the class id from ``CLASS_IDS`` (rows with two classes are rejected)."""
    n = len(cols["AccV"])
    out = np.zeros(n, dtype=np.int64)
    for name, cid in CLASS_IDS.items():
        on = np.asarray(cols[name]).astype(bool)
        if np.any(on & (out != 0)):
            raise ValueError("a row carries two classes; decide how to label it")
        out[on] = cid
    return out


def _valid_runs(valid: np.ndarray) -> list[tuple[int, int]]:
    edges = np.flatnonzero(np.diff(np.concatenate(([0], valid.astype(np.int8), [0]))))
    return list(zip(edges[::2].tolist(), edges[1::2].tolist(), strict=True))


def recording_windows(
    cols: dict[str, np.ndarray],
    family: str,
    file_id: str,
    subject: str,
    window_s: float,
    step_s: float,
    min_overlap: float = 0.5,
) -> list[WindowSet]:
    """Windows of one file, one ``WindowSet`` per valid stretch (starts are absolute)."""
    config = CONFIGS[family]
    raw = np.column_stack([cols["AccV"], cols["AccML"], cols["AccAP"]])
    x = convert_recording(raw, config)
    idx = nearest_source_index(raw.shape[0], x.shape[0], config.sample_rate_hz, 100.0)
    labels = sample_labels(cols)[idx]
    valid = (
        np.asarray(cols["Valid"]).astype(bool)[idx]
        if "Valid" in cols
        else np.ones(x.shape[0], dtype=bool)
    )
    out = []
    whole = "Valid" not in cols
    for a, b in _valid_runs(valid):
        rec = f"{family}/{file_id}" if whole else f"{family}/{file_id}@{a}"
        ws = windows_from_recording(
            x[a:b], labels[a:b], subject, rate_hz=100.0, window_s=window_s, step_s=step_s,
            min_overlap=min_overlap, channels=CHANNELS, recording_id=rec,
        )  # fmt: skip
        if len(ws):
            out.append(
                WindowSet(
                    ws.windows,
                    ws.labels,
                    ws.subject_ids,
                    ws.starts + a,
                    ws.channels,
                    ws.recording_ids,
                )
            )
    return out


def build_fog_windows(
    root: str | Path,
    window_s: float,
    step_s: float,
    families: Sequence[str] = FAMILIES,
    min_overlap: float = 0.5,
) -> tuple[WindowSet, FogReport]:
    """All training files of ``families`` joined into one ``WindowSet`` (float32)."""
    root = Path(root)
    unknown = [f for f in families if f not in FAMILIES]
    if unknown:
        raise ValueError(f"unknown families {unknown}; supported: {FAMILIES}")
    sets, n_files, invalid, n_rec = [], 0, 0, 0
    for family in families:
        subjects = read_subject_map(root / f"{family}_metadata.csv")
        for p in sorted((root / "train" / family).glob("*.csv")):
            if p.stem not in subjects:
                raise ValueError(f"{family}/{p.name}: no subject in {family}_metadata.csv")
            cols = read_fog_csv(p)
            n_files += 1
            if "Valid" in cols:
                invalid += int(np.count_nonzero(~np.asarray(cols["Valid"]).astype(bool)))
            parts = recording_windows(
                cols, family, p.stem, normalize_subject_id(subjects[p.stem]), window_s,
                step_s, min_overlap,
            )  # fmt: skip
            n_rec += len(parts)
            sets += parts
    if not sets:
        raise ValueError("no windows: no files, or every recording is shorter than a window")
    return WindowSet.concat(sets), FogReport(n_files, invalid, n_rec)


def main(argv: Sequence[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("root", type=Path, help='the "Competition Dataset" folder')
    p.add_argument("--window-s", type=float, required=True, help="window length, seconds")
    p.add_argument("--step-s", type=float, required=True, help="window step, seconds")
    p.add_argument("--families", nargs="+", default=list(FAMILIES), choices=FAMILIES)
    p.add_argument(
        "--min-overlap",
        type=float,
        default=0.5,
        help="share of the window a class must cover to label it (default 0.5)",
    )
    p.add_argument("--out", type=Path, required=True, help=".npz to write")
    args = p.parse_args(argv)

    ws, rep = build_fog_windows(args.root, args.window_s, args.step_s, args.families,
                                args.min_overlap)  # fmt: skip
    args.out.parent.mkdir(parents=True, exist_ok=True)
    save_windowset(ws, args.out)
    print(f"files: {rep.n_files}, recordings after splitting at invalid stretches: "
          f"{rep.n_recordings}, invalid input rows dropped: {rep.n_invalid_samples}")  # fmt: skip
    counts = {name: int(np.count_nonzero(ws.labels == cid)) for name, cid in CLASS_IDS.items()}
    print(f"windows: {len(ws)} (none: {int(np.count_nonzero(ws.labels == 0))}, "
          + ", ".join(f"{k}: {v}" for k, v in counts.items())
          + f"), subjects: {len(set(ws.subject_ids.tolist()))}")  # fmt: skip
    print(f"written to {args.out} ({ws.windows.nbytes / 2**20:.0f} MiB of windows)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
