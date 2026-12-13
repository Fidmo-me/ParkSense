# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Tests for preprocess.py. All data here is SYNTHETIC (generated sines and ramps)."""

import math

import pytest

from preprocess import (
    PROJECT_CHANNELS,
    ChannelSpec,
    DatasetConfig,
    apply_mapping,
    convert_recording,
    lsb_to_physical,
    resample_linear,
    resample_timestamps,
)


def test_resample_synthetic_sine_50_to_100hz():
    # SYNTHETIC: 1 Hz sine sampled at 50 Hz for 2 s, upsampled to 100 Hz.
    src = [[math.sin(2 * math.pi * k / 50)] for k in range(101)]
    out = resample_linear(src, 50, 100)
    assert len(out) == (101 - 1) * 2 + 1
    # Linear interpolation error bound: h^2/8 * max|f''| = (0.02^2)/8 * (2*pi)^2 ~ 0.00197
    for k, row in enumerate(out):
        assert row[0] == pytest.approx(math.sin(2 * math.pi * k / 100), abs=2.5e-3)
    # Original samples are kept exactly at even output indices.
    for k in range(101):
        assert out[2 * k][0] == pytest.approx(src[k][0], abs=1e-12)


def test_resample_identity_and_downsample_of_ramp():
    ramp = [[float(k), -2.0 * k] for k in range(21)]  # SYNTHETIC linear ramp
    assert resample_linear(ramp, 100, 100) == ramp
    down = resample_linear(ramp, 200, 100)
    assert len(down) == 11
    assert down[3] == pytest.approx([6.0, -12.0])  # linear data stays exact


def test_resample_non_integer_ratio_length():
    rows = [[float(k)] for k in range(61)]  # 60 intervals at 60 Hz = 1 s
    out = resample_linear(rows, 60, 100)
    assert len(out) == 101
    assert out[-1][0] == pytest.approx(60.0)
    assert out[1][0] == pytest.approx(0.6)


def test_resample_edge_cases():
    assert resample_linear([], 50, 100) == []
    assert resample_linear([[1.0, 2.0]], 50, 100) == [[1.0, 2.0]]
    with pytest.raises(ValueError):
        resample_linear([[1.0], [2.0]], 0, 100)
    with pytest.raises(ValueError):
        resample_linear([[1.0], [2.0, 3.0]], 50, 100)


def test_resample_timestamps_ramp_exact():
    # SYNTHETIC non-uniform timestamps on the line y = 10 * t
    times = [0.0, 0.013, 0.05, 0.062, 0.1]
    rows = [[10 * t] for t in times]
    out = resample_timestamps(times, rows, 100)
    assert len(out) == 11
    for k, row in enumerate(out):
        assert row[0] == pytest.approx(10 * (k / 100), abs=1e-9)
    with pytest.raises(ValueError):
        resample_timestamps([0.0, 0.0], [[1.0], [2.0]])


def _config():
    # SYNTHETIC native layout: columns [gx, gy, gz, ax, ay, az] at 200 Hz, raw counts.
    spec = {
        "ax": {"source": 3, "scale": 0.01},
        "ay": {"source": 4, "scale": -0.01},  # flipped axis
        "az": {"source": 5, "scale": 0.01, "offset": 0.5},
        "gx": {"source": 0},
        "gy": {"source": 1},
        "gz": {"source": 2, "scale": 2.0},
    }
    return DatasetConfig.from_dict({"name": "synthetic", "sample_rate_hz": 200, "channels": spec})


def test_apply_mapping_reorders_scales_and_flips():
    out = apply_mapping([[1, 2, 3, 100, 200, 300]], _config())
    assert out == [[1.0, -2.0, 3.5, 1.0, 2.0, 6.0]]
    assert len(PROJECT_CHANNELS) == 6


def test_apply_mapping_rejects_short_rows():
    with pytest.raises(ValueError):
        apply_mapping([[1, 2, 3]], _config())


def test_config_validation():
    with pytest.raises(ValueError):
        DatasetConfig.from_dict(
            {"name": "x", "sample_rate_hz": 100, "channels": {"ax": {"source": 0}}}
        )
    with pytest.raises(ValueError):
        DatasetConfig("x", 0.0, tuple(ChannelSpec(i) for i in range(6)))
    with pytest.raises(ValueError):
        DatasetConfig("x", 100.0, tuple(ChannelSpec(i) for i in range(5)))


def test_convert_recording_maps_then_resamples():
    rows = [[0, 0, 0, 100 * k, 0, 0] for k in range(11)]  # SYNTHETIC, 200 Hz, ax counts ramp
    out = convert_recording(rows, _config())
    assert len(out) == 6
    assert [r[0] for r in out] == pytest.approx([2.0 * k for k in range(6)])  # ax = 0.01 * raw


def test_lsb_to_physical_arithmetic():
    assert lsb_to_physical(16, 13) == pytest.approx(32 / 8192)
    with pytest.raises(ValueError):
        lsb_to_physical(0, 13)
