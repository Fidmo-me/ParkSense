# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Config-driven conversion of a dataset's native IMU format to the project convention.

Project convention (what the firmware and the models see):

* channel order, always: ``ax, ay, az, gx, gy, gz`` (6 columns per sample row);
* accelerometer in g (1 g = 9.80665 m/s^2), gyroscope in deg/s;
* sample rate 100 Hz (``PROJECT_RATE_HZ``);
* body frame (PROPOSAL, must be confirmed against the IMU mounting in the CAD model):
  x = forward, y = left, z = up, right-handed. The accelerometer reports specific force,
  so a user standing still reads about +1 g on z. Gyro rotation follows the right-hand rule
  about the same axes.

Everything here is stdlib-only. A "recording" is a sequence of rows, each row a sequence of
floats (one value per channel). numpy arrays work too (anything indexable), but results are
plain ``list[list[float]]``.

TODO (not implemented, students decide):
* Gravity / orientation handling: datasets mount the sensor differently (waist, lower back,
  wrist). Decide whether to rotate to the belt frame, estimate gravity direction and
  remove or keep it, or rely on rotation-invariant features such as the vector magnitude.
* Anti-alias low-pass filtering before downsampling (linear interpolation alone aliases when
  the source rate is well above 100 Hz).
* Presets for SisFall and Kaggle FoG: fill them in only after reading each dataset's own
  documentation (sensor range, bit depth, axis directions). Nothing is assumed here.
"""

from __future__ import annotations

import math
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import Any

PROJECT_RATE_HZ = 100.0
PROJECT_CHANNELS: tuple[str, ...] = ("ax", "ay", "az", "gx", "gy", "gz")

Row = Sequence[float]


@dataclass(frozen=True)
class ChannelSpec:
    """How to build one project channel from one native column.

    ``out = raw[source] * scale + offset``. A negative ``scale`` flips the axis direction.
    """

    source: int
    scale: float = 1.0
    offset: float = 0.0


@dataclass(frozen=True)
class DatasetConfig:
    """Description of a dataset's native layout; ``channels`` follows ``PROJECT_CHANNELS``."""

    name: str
    sample_rate_hz: float
    channels: tuple[ChannelSpec, ...]

    def __post_init__(self) -> None:
        if self.sample_rate_hz <= 0:
            raise ValueError("sample_rate_hz must be positive")
        if len(self.channels) != len(PROJECT_CHANNELS):
            raise ValueError(f"expected {len(PROJECT_CHANNELS)} channels, got {len(self.channels)}")

    @classmethod
    def from_dict(cls, cfg: Mapping[str, Any]) -> DatasetConfig:
        """Build from a plain dict (e.g. parsed JSON).

        Example::

            {"name": "demo", "sample_rate_hz": 200,
             "channels": {"ax": {"source": 3, "scale": 0.004}, ..., "gz": {"source": 2}}}

        Every project channel name must be present; ``scale`` defaults to 1, ``offset`` to 0.
        """
        chans = cfg["channels"]
        missing = [c for c in PROJECT_CHANNELS if c not in chans]
        if missing:
            raise ValueError(f"config {cfg.get('name')!r} lacks channels: {missing}")
        specs = tuple(
            ChannelSpec(
                source=int(chans[c]["source"]),
                scale=float(chans[c].get("scale", 1.0)),
                offset=float(chans[c].get("offset", 0.0)),
            )
            for c in PROJECT_CHANNELS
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


def apply_mapping(rows: Sequence[Row], config: DatasetConfig) -> list[list[float]]:
    """Reorder columns, change signs and units to the project convention (no resampling)."""
    out: list[list[float]] = []
    for n, row in enumerate(rows):
        try:
            out.append([row[c.source] * c.scale + c.offset for c in config.channels])
        except IndexError as exc:
            raise ValueError(f"row {n} has {len(row)} columns, too few for the mapping") from exc
    return out


def _check_rectangular(rows: Sequence[Row]) -> int:
    width = len(rows[0])
    for n, row in enumerate(rows):
        if len(row) != width:
            raise ValueError(f"row {n} has {len(row)} columns, expected {width}")
    return width


def resample_linear(
    rows: Sequence[Row], src_rate_hz: float, dst_rate_hz: float = PROJECT_RATE_HZ
) -> list[list[float]]:
    """Linearly interpolate a uniformly sampled recording to ``dst_rate_hz``.

    Output sample ``k`` sits at time ``k / dst_rate_hz``; the first sample is kept and the
    output stops at the last instant covered by the input (no extrapolation), so
    ``n_out = floor((n - 1) * dst / src) + 1``.
    """
    if src_rate_hz <= 0 or dst_rate_hz <= 0:
        raise ValueError("sample rates must be positive")
    n = len(rows)
    if n == 0:
        return []
    width = _check_rectangular(rows)
    if n == 1:
        return [list(rows[0])]
    n_out = math.floor((n - 1) * dst_rate_hz / src_rate_hz + 1e-9) + 1
    step = src_rate_hz / dst_rate_hz
    out: list[list[float]] = []
    for k in range(n_out):
        pos = k * step
        i = min(int(pos + 1e-9), n - 2)
        frac = min(max(pos - i, 0.0), 1.0)
        a, b = rows[i], rows[i + 1]
        out.append([a[j] + (b[j] - a[j]) * frac for j in range(width)])
    return out


def resample_timestamps(
    times_s: Sequence[float], rows: Sequence[Row], dst_rate_hz: float = PROJECT_RATE_HZ
) -> list[list[float]]:
    """Resample a non-uniformly sampled recording (strictly increasing ``times_s``).

    Output times are ``times_s[0] + k / dst_rate_hz`` for every k that stays within the input.
    """
    if dst_rate_hz <= 0:
        raise ValueError("dst_rate_hz must be positive")
    if len(times_s) != len(rows):
        raise ValueError("times_s and rows must have the same length")
    n = len(rows)
    if n == 0:
        return []
    width = _check_rectangular(rows)
    for i in range(1, n):
        if not times_s[i] > times_s[i - 1]:
            raise ValueError(f"timestamps must be strictly increasing (index {i})")
    if n == 1:
        return [list(rows[0])]
    t0, t_end = times_s[0], times_s[-1]
    n_out = math.floor((t_end - t0) * dst_rate_hz + 1e-9) + 1
    out: list[list[float]] = []
    i = 0
    for k in range(n_out):
        t = t0 + k / dst_rate_hz
        while i < n - 2 and times_s[i + 1] < t:
            i += 1
        span = times_s[i + 1] - times_s[i]
        frac = min(max((t - times_s[i]) / span, 0.0), 1.0)
        a, b = rows[i], rows[i + 1]
        out.append([a[j] + (b[j] - a[j]) * frac for j in range(width)])
    return out


def convert_recording(
    rows: Sequence[Row], config: DatasetConfig, dst_rate_hz: float = PROJECT_RATE_HZ
) -> list[list[float]]:
    """Native recording -> project convention: map columns/units, then resample."""
    return resample_linear(apply_mapping(rows, config), config.sample_rate_hz, dst_rate_hz)
