# AI-DRAFT: stub written by an AI assistant. The models are the students' own work (rule A3.3).
"""Model stubs: STUB ONLY. Features, architectures and training are the students' work.

Only the interface that the rest of the pipeline (LOSO evaluation, export) expects is fixed here.
"""

from __future__ import annotations

from collections.abc import Sequence
from typing import Protocol

Window = Sequence[Sequence[float]]  # [sample][channel], channel order ax, ay, az, gx, gy, gz


class WindowClassifier(Protocol):
    """What the evaluation code needs from a model."""

    def fit(self, windows: Sequence[Window], labels: Sequence[int]) -> None:
        """Train on windows from training subjects only."""
        ...

    def predict(self, windows: Sequence[Window]) -> list[int]:
        """Class label per window."""
        ...


def extract_features(window: Window, rate_hz: float = 100.0) -> list[float]:
    """Feature vector for the gradient-boosting model (design: students)."""
    raise NotImplementedError("feature extraction: to be written by the students")


def build_gradient_boosting() -> WindowClassifier:
    """Gradient boosting on features (CODE_PLAN section 3, step 4)."""
    raise NotImplementedError("gradient boosting model: to be written by the students")


def build_cnn1d() -> WindowClassifier:
    """Small 1D-CNN on raw windows; must fit the firmware memory budget (step 4)."""
    raise NotImplementedError("1D-CNN model: to be written by the students")
