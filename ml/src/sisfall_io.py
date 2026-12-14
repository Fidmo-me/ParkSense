# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Read SisFall trial files into raw integer arrays. Nothing more.

This is file-format plumbing only. It deliberately does NOT decide anything the team has to
decide (rule A3.3 and the TODOs in ``preprocess.py``):

* no conversion from ADC counts to g or deg/s,
* no choice of sensor or channels (which accelerometer, with or without the gyro),
* no axis mapping to the project body frame,
* no resampling from 200 Hz, no windowing, no labels beyond what the file name says.

Facts about the files, taken from the dataset's own ``Readme.txt`` (SisFall_dataset v1.0,
February 2016) and checked against real files on 2026-12-14:

* file name ``<D or F><2 digits>_<SA or SE><2 digits>_R<2 digits>.txt``: activity code
  (D = activity of daily living, F = fall), subject (SA = adult 19-30 y, SE = elderly 60-75 y),
  trial number;
* nine columns, in this order: ADXL345 accelerometer x, y, z; ITG3200 gyroscope x, y, z;
  MMA8451Q accelerometer x, y, z. Values are raw counts. The Readme gives the conversion
  formula and the ranges; applying them is left to the team;
* sample rate 200 Hz;
* text layout: comma-separated integers, ``;`` at the end of each row, CRLF line ends,
  values right-aligned with leading spaces.

Known quirk: the Readme says 4,510 files, the copy checked on 2026-12-14 holds 4,505 trials
(see ``docs/research/licenses.md``). Count what is on disk, not what the Readme says.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from pathlib import Path

import numpy as np
from numpy.typing import NDArray

N_COLUMNS = 9
_NAME = re.compile(r"(?P<activity>[DF]\d{2})_(?P<subject>S[AE]\d{2})_R(?P<trial>\d{2})\.txt")


@dataclass(frozen=True)
class TrialInfo:
    """What the file name says about one trial."""

    activity: str  # "D01".."D19" or "F01".."F15"
    subject: str  # "SA01".."SA23" (adults) or "SE01".."SE15" (elderly)
    trial: int
    is_fall: bool  # True when the activity code starts with F


def parse_trial_name(name: str) -> TrialInfo:
    """Parse a trial file name; directories in front of it are ignored."""
    base = name.replace("\\", "/").rsplit("/", 1)[-1]
    match = _NAME.fullmatch(base)
    if match is None:
        raise ValueError(f"not a SisFall trial file name: {base!r}")
    activity = match["activity"]
    return TrialInfo(
        activity=activity,
        subject=match["subject"],
        trial=int(match["trial"]),
        is_fall=activity.startswith("F"),
    )


def parse_trial_text(text: str) -> NDArray[np.int32]:
    """Parse the text of one trial into an ``(n_rows, 9)`` int32 array of raw counts."""
    rows: list[list[int]] = []
    for number, line in enumerate(text.splitlines(), start=1):
        line = line.strip().rstrip(";").strip()
        if not line:
            continue
        cells = line.split(",")
        if len(cells) != N_COLUMNS:
            raise ValueError(f"line {number}: expected {N_COLUMNS} columns, got {len(cells)}")
        try:
            rows.append([int(cell) for cell in cells])
        except ValueError:
            raise ValueError(f"line {number}: not an integer in {line!r}") from None
    return np.array(rows, dtype=np.int32).reshape(-1, N_COLUMNS)


def read_trial(path: str | Path) -> tuple[TrialInfo, NDArray[np.int32]]:
    """Read one trial file. The name is checked before the file is opened."""
    info = parse_trial_name(Path(path).name)
    return info, parse_trial_text(Path(path).read_bytes().decode("ascii"))
