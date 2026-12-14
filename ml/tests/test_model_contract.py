# AI-DRAFT: tests written by an AI assistant. Review and understand them before use (rule A3.3).
"""Contract tests for the students' models, features and threshold baseline.

They check only the interface that the evaluation code relies on, never how good a model is:
output shape and type, determinism, and that the input windows are left untouched.

While a function still raises ``NotImplementedError`` its tests are SKIPPED (shown as "s" by
pytest), so the suite stays green. Once you write the function they run automatically.

Every check is also run against small test doubles below (one that keeps the contract, several
that break it), so the checks themselves are tested today.

Not checked here (decide and test yourselves): the 1D-CNN size budget for the ESP32-S3, the
quality of any model, and that tuning uses training data only (``evaluate.py`` makes sure the
held-out subject is never passed to ``fit``).
"""

from __future__ import annotations

import math

import numpy as np
import pytest

import baseline_threshold
import models
from evaluate import evaluate_loso
from windowing import WindowSet

RATE_HZ = 100.0
WINDOW_LEN = 200  # 2 s at 100 Hz (CODE_PLAN example); the contract does not depend on it
CHANNELS = ("ax", "ay", "az", "gx", "gy", "gz")


def synthetic_windows(n: int, seed: int = 0) -> np.ndarray:
    """Plausible-looking IMU windows: gravity on az, noise elsewhere; every 4th has a spike."""
    rng = np.random.default_rng(seed)
    w = rng.normal(0.0, 0.05, size=(n, WINDOW_LEN, len(CHANNELS))).astype(np.float32)
    w[:, :, 2] += 1.0  # g
    w[:, :, 3:] *= 200.0  # deg/s scale
    w[::4, 100:105, :3] += 3.0
    return w


def synthetic_labels(n: int) -> np.ndarray:
    lab = np.zeros(n, dtype=np.int64)
    lab[::4] = 1
    return lab


def call_or_skip(fn, *args, **kwargs):
    try:
        return fn(*args, **kwargs)
    except NotImplementedError as e:
        pytest.skip(f"not written yet: {e}")


# ---- the checks -------------------------------------------------------------------------------


def check_features(extract) -> None:
    windows = synthetic_windows(6)
    before = windows.copy()
    feats = [np.asarray(extract(w, rate_hz=RATE_HZ)) for w in windows]
    np.testing.assert_array_equal(windows, before, err_msg="extract_features changed its input")
    first = feats[0]
    assert first.ndim == 1 and first.size > 0, (
        f"features must be a non-empty 1-D vector, got {first.shape}"
    )
    assert np.issubdtype(first.dtype, np.floating), f"features must be floats, got {first.dtype}"
    assert all(f.shape == first.shape for f in feats), (
        "feature vector length differs between windows"
    )
    assert all(np.all(np.isfinite(f)) for f in feats), "features contain NaN or inf"
    again = np.asarray(extract(windows[0], rate_hz=RATE_HZ))
    np.testing.assert_array_equal(again, first, err_msg="extract_features is not deterministic")


def check_classifier(make_model) -> None:
    train, test = synthetic_windows(40, seed=1), synthetic_windows(12, seed=2)
    labels = synthetic_labels(40)
    train_before, test_before = train.copy(), test.copy()

    model = make_model()
    model.fit(train, labels)
    pred = np.asarray(model.predict(test))
    np.testing.assert_array_equal(train, train_before, err_msg="fit changed the training windows")
    np.testing.assert_array_equal(test, test_before, err_msg="predict changed the windows")
    assert pred.shape == (12,), f"predict must return shape (n_windows,), got {pred.shape}"
    assert pred.dtype == bool or np.issubdtype(pred.dtype, np.integer), (
        f"predict must return integer labels, got {pred.dtype}"
    )
    assert set(pred.tolist()) <= set(labels.tolist()), "predict returned an unknown class"

    other = make_model()
    other.fit(train, labels)
    np.testing.assert_array_equal(
        np.asarray(other.predict(test)), pred,
        err_msg="two models built and trained the same way disagree (fix the random seed)",
    )  # fmt: skip

    # The evaluation harness must accept the model as is.
    ws = WindowSet(
        np.concatenate([train, test]), np.concatenate([labels, synthetic_labels(12)]),
        np.array(["a"] * 20 + ["b"] * 20 + ["c"] * 12, dtype=object), np.arange(52), CHANNELS,
    )  # fmt: skip
    evaluate_loso(ws, make_model)


def check_threshold(detect, tune) -> None:
    windows, labels = synthetic_windows(16), synthetic_labels(16)
    before = windows.copy()
    thr = tune(windows, labels, rate_hz=RATE_HZ)
    np.testing.assert_array_equal(windows, before, err_msg="tune_threshold changed its input")
    assert isinstance(thr, float | np.floating) and math.isfinite(thr), f"bad threshold {thr!r}"
    out = [detect(w, float(thr), rate_hz=RATE_HZ) for w in windows]
    np.testing.assert_array_equal(windows, before, err_msg="impact_threshold_detect changed input")
    assert all(isinstance(o, bool | np.bool_) for o in out), "detector must return True/False"
    assert out == [detect(w, float(thr), rate_hz=RATE_HZ) for w in windows], "not deterministic"


# ---- the students' code (skipped until written) -----------------------------------------------


def test_students_extract_features():
    call_or_skip(models.extract_features, synthetic_windows(1)[0], rate_hz=RATE_HZ)
    check_features(models.extract_features)


@pytest.mark.parametrize("builder", ["build_gradient_boosting", "build_cnn1d"])
def test_students_classifiers(builder):
    make_model = getattr(models, builder)
    call_or_skip(make_model)
    check_classifier(make_model)


def test_students_threshold_baseline():
    w, lab = synthetic_windows(4), synthetic_labels(4)
    thr = call_or_skip(baseline_threshold.tune_threshold, w, lab, rate_hz=RATE_HZ)
    call_or_skip(baseline_threshold.impact_threshold_detect, w[0], float(thr), rate_hz=RATE_HZ)
    check_threshold(baseline_threshold.impact_threshold_detect, baseline_threshold.tune_threshold)


# ---- the checks themselves, on test doubles (NOT detectors) -----------------------------------


def good_features(window, rate_hz=100.0):
    return np.asarray(window, dtype=np.float64).mean(axis=0)


class GoodModel:
    def fit(self, windows, labels):
        self.cls = int(np.bincount(labels).argmax())

    def predict(self, windows):
        return np.full(len(windows), self.cls, dtype=np.int64)


def good_detect(window, accel_threshold_g, rate_hz=100.0):
    return bool(np.abs(window[:, 2]).max() > accel_threshold_g)


def good_tune(windows, labels, rate_hz=100.0):
    return 2.0


def test_checks_accept_a_double_that_keeps_the_contract():
    check_features(good_features)
    check_classifier(GoodModel)
    check_threshold(good_detect, good_tune)


class NoisyModel(GoodModel):
    def predict(self, windows):
        return np.random.default_rng().integers(0, 2, len(windows))


class MutatingModel(GoodModel):
    def fit(self, windows, labels):
        windows -= windows.mean()
        super().fit(windows, labels)


class ProbabilityModel(GoodModel):
    def predict(self, windows):
        return np.full(len(windows), 0.3)


class WrongLengthModel(GoodModel):
    def predict(self, windows):
        return np.zeros(len(windows) + 1, dtype=np.int64)


class UnknownClassModel(GoodModel):
    def predict(self, windows):
        return np.full(len(windows), 7, dtype=np.int64)


@pytest.mark.parametrize(
    ("model", "message"),
    [
        (NoisyModel, "disagree"),
        (MutatingModel, "changed the training windows"),
        (ProbabilityModel, "integer labels"),
        (WrongLengthModel, "shape"),
        (UnknownClassModel, "unknown class"),
    ],
)
def test_classifier_check_catches_broken_models(model, message):
    with pytest.raises(AssertionError, match=message):
        check_classifier(model)


@pytest.mark.parametrize(
    ("extract", "message"),
    [
        (lambda w, rate_hz=100.0: np.asarray(w).mean(), "1-D"),
        # windows with a spike get 2 features, the others 1
        (lambda w, rate_hz=100.0: np.zeros(1 + int(w[100, 0] > 1.0)), "length differs"),
        (lambda w, rate_hz=100.0: np.full(3, np.nan), "NaN"),
        (lambda w, rate_hz=100.0: np.asarray(w).argmax(axis=0), "floats"),
        (lambda w, rate_hz=100.0: np.random.default_rng().normal(size=3), "deterministic"),
    ],
)
def test_feature_check_catches_broken_extractors(extract, message):
    with pytest.raises(AssertionError, match=message):
        check_features(extract)


def test_threshold_check_catches_non_bool_and_nan():
    with pytest.raises(AssertionError, match="True/False"):
        check_threshold(lambda w, t, rate_hz=100.0: 1, good_tune)
    with pytest.raises(AssertionError, match="bad threshold"):
        check_threshold(good_detect, lambda w, lab, rate_hz=100.0: math.nan)
