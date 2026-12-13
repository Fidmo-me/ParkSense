# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""The detector baseline and the models are the students' work: stubs must say so loudly."""

import pytest

import baseline_threshold
import models


def test_baseline_stubs_raise_not_implemented():
    with pytest.raises(NotImplementedError):
        baseline_threshold.impact_threshold_detect([[0.0] * 6], 2.0)
    with pytest.raises(NotImplementedError):
        baseline_threshold.tune_threshold([], [])


def test_model_stubs_raise_not_implemented():
    with pytest.raises(NotImplementedError):
        models.extract_features([[0.0] * 6])
    with pytest.raises(NotImplementedError):
        models.build_gradient_boosting()
    with pytest.raises(NotImplementedError):
        models.build_cnn1d()
