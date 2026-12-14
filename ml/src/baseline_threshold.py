# AI-DRAFT: stub written by an AI assistant. The baseline itself is the students' own work (A3.3).
"""Impact-threshold baseline for fall detection: STUB, to be written by the students.

The baseline is the comparison point for the ML model. It must be evaluated with the same
windows, the same LOSO folds and the same metrics as the model (see ``loso.py``).

Only the interface that the evaluation code calls is fixed here. The rule itself (which
signals it looks at, how it decides, any extra conditions) is designed, justified and
documented by the students.

Open design question for the students: can the decision be made from one window alone, or
does it need state across consecutive windows (e.g. an impact followed by later events)?
If it needs state, this interface has to change, and the evaluation code with it.
"""

from __future__ import annotations

import numpy as np
from numpy.typing import NDArray

# One window in the project convention (see preprocess.py / windowing.py):
# shape (window_len, n_channels), accelerometer in g, gyroscope in deg/s, channels named by the
# DatasetConfig in use (a subset of ax, ay, az, gx, gy, gz in canonical order).
Window = NDArray[np.floating]


def impact_threshold_detect(
    window: Window, accel_threshold_g: float, rate_hz: float = 100.0
) -> bool:
    """Return True if ``window`` is classified as a fall by the students' threshold rule.

    Contract:
    * input: one window as described at ``Window``, sampled at ``rate_hz``;
      ``accel_threshold_g`` is in g;
    * output: True = alarm, False = no alarm.
    The rule is for the students to design and document.
    """
    raise NotImplementedError("impact-threshold baseline: to be written by the students")


def tune_threshold(windows: NDArray[np.floating], labels: NDArray, rate_hz: float = 100.0) -> float:
    """Pick ``accel_threshold_g`` (in g) from TRAINING data only (never the held-out subject).

    ``windows`` has shape ``(n_windows, window_len, n_channels)``, ``labels`` shape
    ``(n_windows,)``. The selection criterion is for the students to choose and document.
    """
    raise NotImplementedError("threshold tuning: to be written by the students")
