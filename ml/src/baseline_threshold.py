# AI-DRAFT: stub written by an AI assistant. The baseline itself is the students' own work (A3.3).
"""Impact-threshold baseline for fall detection: STUB, to be written by the students.

The baseline is the comparison point for the ML model ("is the model better than a plain
threshold on impact acceleration?"). It must be evaluated with the same windows, the same LOSO
folds and the same metrics as the model (see ``loso.py``).
"""

from __future__ import annotations

from collections.abc import Sequence

Window = Sequence[Sequence[float]]  # [sample][channel], channel order ax, ay, az, gx, gy, gz


def impact_threshold_detect(
    window: Window, accel_threshold_g: float, rate_hz: float = 100.0
) -> bool:
    """Return True if ``window`` contains a fall-like impact by the threshold rule.

    Intended contract (the rule itself is for the students to design and justify):
    * input: one window in the project convention (g, deg/s, 100 Hz, see ``preprocess.py``);
    * decision: based on peak acceleration (for example vector magnitude) against
      ``accel_threshold_g``; whether to add a lying-still check or other conditions is a
      design choice to document;
    * output: True = alarm, False = no alarm; deterministic, no state between windows.
    """
    raise NotImplementedError("impact-threshold baseline: to be written by the students")


def tune_threshold(
    windows: Sequence[Window], labels: Sequence[int], rate_hz: float = 100.0
) -> float:
    """Pick ``accel_threshold_g`` from TRAINING data only (never from the held-out subject).

    The selection criterion (e.g. fixed sensitivity, or fewest false alarms per hour at a
    target sensitivity) is for the students to choose and document.
    """
    raise NotImplementedError("threshold tuning: to be written by the students")
