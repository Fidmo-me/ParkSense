# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Tests for preprocess.py. All data here is SYNTHETIC (generated sines, ramps, constants)."""

import math

import numpy as np
import pytest

from preprocess import (
    ACCEL_CHANNELS,
    PROJECT_CHANNELS,
    ChannelSpec,
    DatasetConfig,
    apply_mapping,
    convert_recording,
    lsb_to_physical,
    rate_ratio,
    resample_timestamps,
    resample_uniform,
    select_channels,
)


def _tone(freq_hz, rate_hz, n, offset=0.0):
    """SYNTHETIC single-channel sine, shape (n, 1)."""
    t = np.arange(n) / rate_hz
    return (np.sin(2 * math.pi * freq_hz * t) + offset)[:, None]


# --------------------------------------------------------------------------- resampling


def test_rate_ratio_for_dataset_rates():
    assert rate_ratio(200, 100) == 0.5
    assert (rate_ratio(128, 100).numerator, rate_ratio(128, 100).denominator) == (25, 32)
    assert (rate_ratio(60, 100).numerator, rate_ratio(60, 100).denominator) == (5, 3)
    assert rate_ratio(64, 100) == 100 / 64
    with pytest.raises(ValueError):
        rate_ratio(0, 100)
    with pytest.raises(ValueError):
        rate_ratio(math.pi, 100, max_denominator=10)  # no close fraction with small denominator


def test_resample_lengths():
    # n_out = ceil(n * up / down)
    assert resample_uniform(np.zeros((11, 2)), 200, 100).shape == (6, 2)
    assert resample_uniform(np.zeros((400, 3)), 200, 100).shape == (200, 3)
    assert resample_uniform(np.zeros((101, 1)), 50, 100).shape == (202, 1)
    assert resample_uniform(np.zeros((61, 1)), 60, 100).shape == (102, 1)  # ceil(61 * 5 / 3)
    assert resample_uniform(np.zeros((128, 1)), 128, 100).shape == (100, 1)
    assert resample_uniform(np.zeros((0, 6)), 200, 100).shape == (0, 6)


def test_resample_identity_returns_a_copy():
    x = np.arange(12.0).reshape(6, 2)
    y = resample_uniform(x, 100, 100)
    np.testing.assert_array_equal(y, x)
    assert not np.shares_memory(x, y)


def test_resample_keeps_a_low_frequency_tone_200_to_100():
    # SYNTHETIC: 2 Hz tone, 4 s at 200 Hz. Far below the new Nyquist (50 Hz): must pass.
    y = resample_uniform(_tone(2, 200, 800), 200, 100)
    expected = _tone(2, 100, 400)
    np.testing.assert_allclose(y[10:-10], expected[10:-10], atol=1e-3)


def test_resample_anti_aliasing_200_to_100():
    # SYNTHETIC: 70 Hz tone at 200 Hz. 70 Hz is above the new Nyquist (50 Hz).
    x = _tone(70, 200, 800)
    naive = x[::2]  # plain decimation: the tone folds to 30 Hz with almost full amplitude
    assert np.abs(naive).max() > 0.9
    y = resample_uniform(x, 200, 100)
    # The anti-aliasing filter removes it (> 40 dB down away from the edges).
    assert np.abs(y[10:-10]).max() < 0.01


def test_resample_upsample_50_to_100_tracks_the_sine():
    # SYNTHETIC: 1 Hz sine sampled at 50 Hz for ~2 s, upsampled to 100 Hz.
    y = resample_uniform(_tone(1, 50, 101), 50, 100)
    expected = _tone(1, 100, 202)
    np.testing.assert_allclose(y[10:-10], expected[10:-10], atol=5e-3)


@pytest.mark.parametrize("src", [200, 128, 64, 50])
def test_resample_constant_offset_does_not_droop_at_edges(src):
    # SYNTHETIC: standing still, az = +1 g. Zero padding would pull the edges towards 0 g.
    x = np.column_stack([np.zeros(300), np.ones(300)])
    y = resample_uniform(x, src, 100)
    np.testing.assert_allclose(y[:, 1], 1.0, atol=2e-3)
    np.testing.assert_allclose(y[:, 0], 0.0, atol=1e-12)


def test_resample_linear_ramp_exact_when_downsampling_by_two():
    t = np.arange(400) / 200
    x = np.column_stack([10 * t, -2 * t + 1])  # SYNTHETIC linear ramps
    y = resample_uniform(x, 200, 100)
    t_out = np.arange(200) / 100
    np.testing.assert_allclose(y, np.column_stack([10 * t_out, -2 * t_out + 1]), atol=1e-9)


def test_resample_rejects_bad_input():
    with pytest.raises(ValueError):
        resample_uniform(np.zeros((10, 1)), 0, 100)
    with pytest.raises(ValueError):
        resample_uniform(np.zeros(10), 200, 100)  # 1-D: channels axis missing
    with pytest.raises(ValueError):
        resample_uniform([[1.0], [2.0, 3.0]], 200, 100)  # ragged rows


def test_resample_timestamps_ramp_exact():
    # SYNTHETIC non-uniform timestamps on the line y = 10 * t, two channels
    times = np.array([0.0, 0.013, 0.05, 0.062, 0.1])
    x = np.column_stack([10 * times, -times])
    y = resample_timestamps(times, x, 100)
    t_out = np.arange(11) / 100
    assert y.shape == (11, 2)
    np.testing.assert_allclose(y, np.column_stack([10 * t_out, -t_out]), atol=1e-12)


def test_resample_timestamps_validation():
    with pytest.raises(ValueError):
        resample_timestamps([0.0, 0.0], [[1.0], [2.0]])  # not strictly increasing
    with pytest.raises(ValueError):
        resample_timestamps([0.0, 0.1, 0.2], [[1.0], [2.0]])  # length mismatch
    assert resample_timestamps([0.5], [[1.0, 2.0]]).tolist() == [[1.0, 2.0]]


# --------------------------------------------------------------------------- mapping


def _config():
    # SYNTHETIC native layout: columns [gx, gy, gz, ax, ay, az] at 200 Hz, raw counts.
    spec = {
        "gz": {"source": 2, "scale": 2.0},  # key order does not matter
        "ax": {"source": 3, "scale": 0.01},
        "ay": {"source": 4, "scale": -0.01},  # flipped axis
        "az": {"source": 5, "scale": 0.01, "offset": 0.5},
        "gx": {"source": 0},
        "gy": {"source": 1},
    }
    return DatasetConfig.from_dict({"name": "synthetic", "sample_rate_hz": 200, "channels": spec})


def test_apply_mapping_reorders_scales_and_flips():
    cfg = _config()
    assert cfg.channel_names == PROJECT_CHANNELS
    out = apply_mapping([[1, 2, 3, 100, 200, 300], [0, 0, 0, 0, 0, 0]], cfg)
    assert out.dtype == np.float64 and out.shape == (2, 6)
    np.testing.assert_allclose(out[0], [1.0, -2.0, 3.5, 1.0, 2.0, 6.0])
    np.testing.assert_allclose(out[1], [0.0, 0.0, 0.5, 0.0, 0.0, 0.0])


def test_accel_only_config():
    # SYNTHETIC accelerometer-only layout (like Kaggle FoG / Daphnet): [time, V, ML, AP] in m/s^2.
    cfg = DatasetConfig.from_dict(
        {
            "name": "accel-only",
            "sample_rate_hz": 128,
            "channels": {
                "az": {"source": 1, "scale": 1 / 9.80665},
                "ay": {"source": 2, "scale": -1 / 9.80665},
                "ax": {"source": 3, "scale": 1 / 9.80665},
            },
        }
    )
    assert cfg.channel_names == ACCEL_CHANNELS
    out = apply_mapping([[0.0, 9.80665, 9.80665, -9.80665]], cfg)
    np.testing.assert_allclose(out, [[-1.0, -1.0, 1.0]])


def test_apply_mapping_rejects_too_few_columns_and_bad_shape():
    with pytest.raises(ValueError):
        apply_mapping([[1, 2, 3]], _config())
    with pytest.raises(ValueError):
        apply_mapping([1, 2, 3, 4, 5, 6], _config())  # 1-D


def test_config_validation():
    with pytest.raises(ValueError):  # unknown channel name
        DatasetConfig.from_dict(
            {"name": "x", "sample_rate_hz": 100, "channels": {"mx": {"source": 0}}}
        )
    with pytest.raises(ValueError):  # no channels at all
        DatasetConfig.from_dict({"name": "x", "sample_rate_hz": 100, "channels": {}})
    with pytest.raises(ValueError):  # rate must be positive
        DatasetConfig("x", 0.0, (ChannelSpec("ax", 0),))
    with pytest.raises(ValueError):  # duplicates
        DatasetConfig("x", 100.0, (ChannelSpec("ax", 0), ChannelSpec("ax", 1)))
    with pytest.raises(ValueError):  # not canonical order
        DatasetConfig("x", 100.0, (ChannelSpec("az", 0), ChannelSpec("ax", 1)))
    with pytest.raises(ValueError):  # negative source column
        ChannelSpec("ax", -1)
    gyro_only = DatasetConfig("x", 100.0, (ChannelSpec("gx", 0), ChannelSpec("gz", 1)))
    assert gyro_only.channel_names == ("gx", "gz")


def test_select_channels_on_recordings_and_windows():
    x = np.arange(12.0).reshape(2, 6)  # SYNTHETIC, columns ax..gz
    acc = select_channels(x, PROJECT_CHANNELS, ACCEL_CHANNELS)
    np.testing.assert_array_equal(acc, x[:, :3])
    w = np.arange(2 * 4 * 6.0).reshape(2, 4, 6)  # (n_windows, window_len, n_channels)
    np.testing.assert_array_equal(
        select_channels(w, PROJECT_CHANNELS, ("gz", "ax")), w[..., [5, 0]]
    )
    with pytest.raises(ValueError):
        select_channels(acc, ACCEL_CHANNELS, ("gx",))
    with pytest.raises(ValueError):
        select_channels(x, ACCEL_CHANNELS, ("ax",))  # 6 columns but only 3 names


def test_convert_recording_maps_then_resamples():
    n = 400  # SYNTHETIC, 2 s at 200 Hz: ax counts ramp, az raw 0 (offset 0.5 g)
    raw = np.zeros((n, 6))
    raw[:, 3] = 100 * np.arange(n)
    out = convert_recording(raw, _config())
    assert out.shape == (200, 6)
    np.testing.assert_allclose(out[:, 0], 2.0 * np.arange(200), atol=1e-9)  # 0.01 * 100 * 2k
    np.testing.assert_allclose(out[:, 2], 0.5, atol=1e-12)


def test_lsb_to_physical_arithmetic():
    assert lsb_to_physical(16, 13) == pytest.approx(32 / 8192)
    with pytest.raises(ValueError):
        lsb_to_physical(0, 13)
