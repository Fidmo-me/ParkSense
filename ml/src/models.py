# AI-DRAFT: stub written by an AI assistant. The models are the students' own work (rule A3.3).
"""Model stubs: STUB ONLY. Features, architectures and training are the students' work.

Only the interface that the rest of the pipeline (LOSO evaluation, export) expects is fixed here.
Shapes follow ``windowing.py``: windows ``(n_windows, window_len, n_channels)``, labels
``(n_windows,)``; units and channel names follow ``preprocess.py`` (g, deg/s, a subset of
ax, ay, az, gx, gy, gz chosen per dataset/task).
"""

from __future__ import annotations

from typing import Protocol

import numpy as np
from numpy.typing import NDArray

Window = NDArray[np.floating]  # one window, shape (window_len, n_channels)
Windows = NDArray[np.floating]  # shape (n_windows, window_len, n_channels)


class WindowClassifier(Protocol):
    """What the evaluation code needs from a model."""

    def fit(self, windows: Windows, labels: NDArray[np.integer]) -> None:
        """Train on windows from training subjects only."""
        ...

    def predict(self, windows: Windows) -> NDArray[np.integer]:
        """Class label per window, shape ``(n_windows,)``."""
        ...


def extract_features(window: Window, rate_hz: float = 100.0) -> NDArray[np.floating]:
    """Feature vector for one window (design: students)."""
    raise NotImplementedError("feature extraction: to be written by the students")


def build_gradient_boosting() -> WindowClassifier:
    """Gradient boosting model (CODE_PLAN section 3, step 4; design: students)."""
    raise NotImplementedError("gradient boosting model: to be written by the students")


def build_cnn1d() -> WindowClassifier:
    """1D-CNN model; must fit the firmware memory budget (step 4; design: students)."""
    raise NotImplementedError("1D-CNN model: to be written by the students")
