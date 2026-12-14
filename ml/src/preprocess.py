# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Config-driven conversion of a dataset's native IMU format to the project convention.

Project convention (what the firmware and the models see):

* channel names, in canonical order: ``ax, ay, az, gx, gy, gz`` (``PROJECT_CHANNELS``).
  A dataset config maps native columns to an ordered SUBSET of these names, always kept in
  canonical order. Accelerometer-only datasets (Kaggle FoG, Daphnet) use ``ax, ay, az``
  (``ACCEL_CHANNELS``). Which channels each task (fall, FoG) is trained on is an open team
  decision; whatever is chosen, the firmware must feed the model the same channels in the
  same order;
* accelerometer in g (1 g = 9.80665 m/s^2), gyroscope in deg/s;
* sample rate 100 Hz (``PROJECT_RATE_HZ``);
* body frame (PROPOSAL, must be confirmed against the IMU mounting in the CAD model):
  x = forward, y = left, z = up, right-handed. The accelerometer reports specific force,
  so a user standing still reads about +1 g on z. Gyro rotation follows the right-hand rule
  about the same axes.

Data layout: a recording is a float ``np.ndarray`` of shape ``(n_samples, n_channels)``, one
row per sample. Functions accept anything ``np.asarray`` understands (nested lists too) and
return new float64 arrays; they never modify their input.

TODO (not implemented, students decide):
* Gravity / orientation handling: datasets mount the sensor differently (waist, lower back,
  wrist). Decide whether to rotate to the belt frame, estimate the gravity direction and
  remove or keep it, or work in a representation that does not depend on orientation.
* Presets for SisFall and Kaggle FoG: fill them in only after reading each dataset's own
  documentation (sensor range, bit depth, axis directions). Nothing is assumed here.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from fractions import Fraction
from typing import Any

import numpy as np
from numpy.typing import ArrayLike, NDArray
from scipy.signal import resample_poly

PROJECT_RATE_HZ = 100.0
ACCEL_CHANNELS: tuple[str, ...] = ("ax", "ay", "az")
GYRO_CHANNELS: tuple[str, ...] = ("gx", "gy", "gz")
PROJECT_CHANNELS: tuple[str, ...] = ACCEL_CHANNELS + GYRO_CHANNELS

Recording = NDArray[np.float64]  # shape (n_samples, n_channels)


@dataclass(frozen=True)
class ChannelSpec:
    """How to build one project channel ``name`` from one native column ``source``.

    ``out = raw[:, source] * scale + offset``. A negative ``scale`` flips the axis direction.
    """

    name: str
    source: int
    scale: float = 1.0
    offset: float = 0.0

    def __post_init__(self) -> None:
        if self.name not in PROJECT_CHANNELS:
            raise ValueError(f"unknown channel {self.name!r}, expected one of {PROJECT_CHANNELS}")
        if self.source < 0:
            raise ValueError(f"channel {self.name!r}: source column must be >= 0")


@dataclass(frozen=True)
class DatasetConfig:
    """Description of a dataset's native layout.

    ``channels`` lists the project channels this dataset provides: a non-empty subset of
    ``PROJECT_CHANNELS`` without duplicates, in canonical order (so ``ax`` always comes before
    ``az``, and accelerometer before gyroscope). The converted recording has one column per
    entry, in that order; ``channel_names`` gives the names.
    """

    name: str
    sample_rate_hz: float
    channels: tuple[ChannelSpec, ...]

    def __post_init__(self) -> None:
        if not self.sample_rate_hz > 0:
            raise ValueError("sample_rate_hz must be positive")
        if not self.channels:
            raise ValueError("a dataset config needs at least one channel")
        names = self.channel_names
        if len(set(names)) != len(names):
            raise ValueError(f"duplicate channels in {names}")
        canonical = tuple(c for c in PROJECT_CHANNELS if c in names)
        if names != canonical:
            raise ValueError(f"channels must follow the canonical order {canonical}, got {names}")

    @property
    def channel_names(self) -> tuple[str, ...]:
        return tuple(c.name for c in self.channels)

    @classmethod
    def from_dict(cls, cfg: Mapping[str, Any]) -> DatasetConfig:
        """Build from a plain dict (e.g. parsed JSON).

        Example (accelerometer only)::

            {"name": "demo", "sample_rate_hz": 128,
             "channels": {"ax": {"source": 3, "scale": 0.1}, "ay": {"source": 2},
                          "az": {"source": 1, "scale": -1.0}}}

        The keys of ``channels`` choose the channel subset; the key order does not matter, the
        result is always in canonical order. ``scale`` defaults to 1, ``offset`` to 0.
        """
        chans = cfg["channels"]
        unknown = [c for c in chans if c not in PROJECT_CHANNELS]
        if unknown:
            raise ValueError(f"config {cfg.get('name')!r} has unknown channels: {unknown}")
        specs = tuple(
            ChannelSpec(
                name=c,
                source=int(chans[c]["source"]),
                scale=float(chans[c].get("scale", 1.0)),
                offset=float(chans[c].get("offset", 0.0)),
            )
            for c in PROJECT_CHANNELS
            if c in chans
        )
        return cls(
            name=str(cfg["name"]),
            sample_rate_hz=float(cfg["sample_rate_hz"]),
            channels=specs,
        )


def lsb_to_physical(full_scale: float, bits: int) -> float:
    """Scale factor for a signed ADC covering +-``full_scale`` with ``bits`` bits.

    ``physical = raw * (2 * full_scale / 2**bits)``. Use the numbers from the dataset
    documentation; this helper only does the arithmetic.
    """
    if full_scale <= 0 or bits <= 0:
        raise ValueError("full_scale and bits must be positive")
    return 2.0 * full_scale / (2**bits)


def _as_recording(x: ArrayLike, what: str = "recording") -> Recording:
    arr = np.asarray(x, dtype=np.float64)
    if arr.ndim != 2:
        raise ValueError(f"{what} must be 2-D (n_samples, n_channels), got shape {arr.shape}")
    return arr


def apply_mapping(raw: ArrayLike, config: DatasetConfig) -> Recording:
    """Select columns, change signs and units to the project convention (no resampling).

    Returns shape ``(n_samples, len(config.channels))``, columns in ``config.channel_names``
    order.
    """
    arr = _as_recording(raw, "raw recording")
    need = max(c.source for c in config.channels) + 1
    if arr.shape[1] < need:
        raise ValueError(f"recording has {arr.shape[1]} columns, the mapping needs {need}")
    src = [c.source for c in config.channels]
    scale = np.array([c.scale for c in config.channels])
    offset = np.array([c.offset for c in config.channels])
    return arr[:, src] * scale + offset


def select_channels(x: ArrayLike, have: Sequence[str], want: Sequence[str]) -> NDArray:
    """Keep only channels ``want`` (in that order) from the last axis of ``x``.

    ``have`` names the channels currently on the last axis. Works on a recording
    ``(n_samples, n_channels)`` and on windows ``(n_windows, window_len, n_channels)``, e.g. to
    train an accelerometer-only model on a dataset that also has gyroscope channels.
    Returns a copy.
    """
    arr = np.asarray(x)
    have, want = tuple(have), tuple(want)
    if arr.ndim == 0 or arr.shape[-1] != len(have):
        raise ValueError(f"last axis of x has shape {arr.shape}, expected {len(have)} channels")
    missing = [c for c in want if c not in have]
    if missing or not want:
        raise ValueError(f"cannot select {want} from {have} (missing: {missing})")
    return arr[..., [have.index(c) for c in want]]


def rate_ratio(src_rate_hz: float, dst_rate_hz: float, max_denominator: int = 1000) -> Fraction:
    """``dst / src`` as a fraction ``up / down`` with ``down <= max_denominator``.

    Raises ``ValueError`` if no such fraction is within 1e-6 (relative) of the true ratio;
    use ``resample_timestamps`` for such recordings.
    """
    if not (src_rate_hz > 0 and dst_rate_hz > 0):
        raise ValueError("sample rates must be positive")
    exact = dst_rate_hz / src_rate_hz
    ratio = Fraction(exact).limit_denominator(max_denominator)
    if abs(float(ratio) - exact) > 1e-6 * exact:
        raise ValueError(
            f"rate ratio {dst_rate_hz}/{src_rate_hz} is not close to a fraction with "
            f"denominator <= {max_denominator}"
        )
    return ratio


def resample_uniform(
    x: ArrayLike,
    src_rate_hz: float,
    dst_rate_hz: float = PROJECT_RATE_HZ,
    max_denominator: int = 1000,
    padtype: str = "line",
) -> Recording:
    """Resample a uniformly sampled recording from ``src_rate_hz`` to ``dst_rate_hz``.

    Uses ``scipy.signal.resample_poly`` with ``up / down = rate_ratio(src, dst)``. The
    polyphase filter is a Kaiser-windowed FIR low-pass at the lower of the two Nyquist
    frequencies, so downsampling is anti-aliased (content above ``dst_rate_hz / 2`` is
    removed instead of folding back into the band). The filter is zero-phase: output sample
    ``k`` sits at time ``k / dst_rate_hz``, same origin as the input, and
    ``n_out = ceil(n_samples * up / down)``.

    Edges: the filter needs samples beyond both ends of the recording. ``padtype="line"``
    (passed to ``resample_poly``) assumes the signal continues along the straight line through
    the first and last samples, so a constant offset such as gravity does not droop at the
    edges (zero padding would pull it towards 0). The first and last ~10 output samples are
    still less reliable than the rest. When upsampling, a constant input comes out with a small
    ripple (about 1e-3 relative) from the windowed filter.
    """
    arr = _as_recording(x)
    ratio = rate_ratio(src_rate_hz, dst_rate_hz, max_denominator)
    if ratio == 1 or arr.shape[0] == 0:
        return arr.copy()
    return resample_poly(arr, ratio.numerator, ratio.denominator, axis=0, padtype=padtype)


def resample_timestamps(
    times_s: ArrayLike, x: ArrayLike, dst_rate_hz: float = PROJECT_RATE_HZ
) -> Recording:
    """Resample a non-uniformly sampled recording (strictly increasing ``times_s``, seconds).

    Output times are ``times_s[0] + k / dst_rate_hz`` for every k that stays within the input;
    each channel is linearly interpolated with ``np.interp``.

    WARNING: this does NOT anti-alias. Linear interpolation only reads the two neighbouring
    samples, so if the input rate is well above ``dst_rate_hz``, content above
    ``dst_rate_hz / 2`` aliases into the band. For such data, low-pass filter first, or
    interpolate onto a uniform grid at about the native rate and then call
    ``resample_uniform``.
    """
    if not dst_rate_hz > 0:
        raise ValueError("dst_rate_hz must be positive")
    t = np.asarray(times_s, dtype=np.float64)
    arr = _as_recording(x)
    if t.ndim != 1 or t.shape[0] != arr.shape[0]:
        raise ValueError("times_s must be 1-D with one timestamp per row of x")
    if arr.shape[0] <= 1:
        return arr.copy()
    bad = np.flatnonzero(~(np.diff(t) > 0))  # also catches NaN
    if bad.size:
        raise ValueError(f"timestamps must be strictly increasing (index {bad[0] + 1})")
    n_out = int(np.floor((t[-1] - t[0]) * dst_rate_hz + 1e-9)) + 1
    t_out = t[0] + np.arange(n_out) / dst_rate_hz
    return np.column_stack([np.interp(t_out, t, arr[:, j]) for j in range(arr.shape[1])])


def convert_recording(
    raw: ArrayLike, config: DatasetConfig, dst_rate_hz: float = PROJECT_RATE_HZ
) -> Recording:
    """Native recording -> project convention: map columns/units, then ``resample_uniform``."""
    return resample_uniform(apply_mapping(raw, config), config.sample_rate_hz, dst_rate_hz)
