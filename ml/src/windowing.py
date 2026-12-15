# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Sliding windows over a recording, with per-window labels and subject ids.

Shapes: a recording is ``(n_samples, n_channels)``; windows are
``(n_windows, window_len, n_channels)``; labels, subject ids and start samples are 1-D arrays
of length ``n_windows``.

Window length and step are given in seconds and converted to whole samples. Windows never run
past the end of the recording (no padding): ``n_windows = (n - L) // S + 1`` for ``n >= L``,
else 0.

Memory: ``sliding_windows`` returns a read-only VIEW into the recording, built with
``numpy.lib.stride_tricks.sliding_window_view``; overlapping windows cost no extra memory.
The view shares memory with the recording, so changing the recording changes the windows.
If you need an independent or writable array, copy it explicitly:
``np.ascontiguousarray(w)``, or ``w.astype(np.float32)`` (which also halves the size).
``WindowSet.concat`` copies all windows once into a single float32 array by default; that is
the step that actually allocates ``n_windows * window_len * n_channels`` values.

Label rule (``label_windows``): per-sample labels use ``background`` (default 0) for "nothing
happening" and other ints for event classes (e.g. 1 = fall, 2 = freezing). A window gets the
event class with the largest overlap fraction (event samples in the window / window length) if
that fraction is >= ``min_overlap``; ties go to the smaller class id; otherwise ``background``.
The students may prefer another rule (e.g. "any event sample", or impact-centred windows);
change it here and record the choice.
"""

from __future__ import annotations

from collections.abc import Hashable, Sequence
from dataclasses import dataclass
from pathlib import Path

import numpy as np
from numpy.lib.stride_tricks import sliding_window_view
from numpy.typing import ArrayLike, DTypeLike, NDArray


def window_params(rate_hz: float, window_s: float, step_s: float) -> tuple[int, int]:
    """Convert seconds to (length, step) in samples; both must come out as whole, positive."""
    if rate_hz <= 0 or window_s <= 0 or step_s <= 0:
        raise ValueError("rate_hz, window_s and step_s must be positive")
    length, step = round(window_s * rate_hz), round(step_s * rate_hz)
    if abs(length - window_s * rate_hz) > 1e-6 or abs(step - step_s * rate_hz) > 1e-6:
        raise ValueError("window_s and step_s must be whole numbers of samples at rate_hz")
    if length < 1 or step < 1:
        raise ValueError("window and step must be at least one sample")
    return length, step


def n_windows(n_samples: int, length: int, step: int) -> int:
    """Number of full windows in a recording of ``n_samples`` samples."""
    if n_samples < length:
        return 0
    return (n_samples - length) // step + 1


def window_starts(n_samples: int, length: int, step: int) -> NDArray[np.int64]:
    """Start sample index of every full window."""
    return np.arange(n_windows(n_samples, length, step), dtype=np.int64) * step


def sliding_windows(x: ArrayLike, length: int, step: int) -> NDArray:
    """Read-only view of shape ``(n_windows, length, n_channels)`` over a 2-D recording.

    Window ``k`` is ``x[k * step : k * step + length]``. No data is copied (see the module
    docstring for when and how to copy).
    """
    arr = np.asarray(x)
    if arr.ndim != 2:
        raise ValueError(f"recording must be 2-D (n_samples, n_channels), got shape {arr.shape}")
    if length < 1 or step < 1:
        raise ValueError("length and step must be at least one sample")
    if arr.shape[0] < length:
        empty = np.empty((0, length, arr.shape[1]), dtype=arr.dtype)
        empty.flags.writeable = False
        return empty
    # sliding_window_view appends the window axis last: (n - length + 1, n_channels, length).
    view = sliding_window_view(arr, length, axis=0)
    return view.transpose(0, 2, 1)[::step]


def label_windows(
    sample_labels: ArrayLike,
    starts: ArrayLike,
    length: int,
    min_overlap: float = 0.5,
    background: int = 0,
) -> NDArray[np.int64]:
    """Window label by the overlap rule described in the module docstring."""
    if not 0.0 < min_overlap <= 1.0:
        raise ValueError("min_overlap must be in (0, 1]")
    if length < 1:
        raise ValueError("length must be at least one sample")
    lab = np.asarray(sample_labels)
    st = np.asarray(starts)
    if lab.ndim != 1 or st.ndim != 1:
        raise ValueError("sample_labels and starts must be 1-D")
    for name, arr in (("sample_labels", lab), ("starts", st)):
        if arr.size and not np.issubdtype(arr.dtype, np.integer):
            raise ValueError(f"{name} must be integers, got dtype {arr.dtype}")
    st = st.astype(np.int64)
    bad = st[(st < 0) | (st + length > lab.size)]
    if bad.size:
        raise ValueError(f"window at {bad[0]} (length {length}) exceeds the label sequence")

    out = np.full(st.size, background, dtype=np.int64)
    classes = np.unique(lab[lab != background])  # ascending
    if classes.size == 0 or st.size == 0:
        return out
    # counts[k, w] = samples of class k inside window w, via a cumulative sum per class.
    counts = np.empty((classes.size, st.size), dtype=np.int64)
    for k, cls in enumerate(classes):
        csum = np.concatenate(([0], np.cumsum(lab == cls)))
        counts[k] = csum[st + length] - csum[st]
    best = np.argmax(counts, axis=0)  # first maximum, i.e. the smaller class id on ties
    frac = counts[best, np.arange(st.size)] / length
    hit = frac >= min_overlap - 1e-12
    out[hit] = classes[best[hit]]
    return out


@dataclass(eq=False)
class WindowSet:
    """Windows with aligned labels, subject ids and start samples.

    * ``windows``: ``(n, window_len, n_channels)``; for a single recording a read-only view;
    * ``labels``: ``(n,)`` int64;
    * ``subject_ids``: ``(n,)`` object array of hashable scalars (str or int). When several
      datasets are combined, make the ids unique across datasets (e.g. ``"sisfall:SA01"``);
    * ``starts``: ``(n,)`` int64, start sample within the window's own recording;
    * ``channels``: names of the last axis of ``windows`` (e.g.
      ``preprocess.DatasetConfig.channel_names``), or ``()`` if unknown;
    * ``recording_ids``: optional ``(n,)`` object array naming the recording each window was
      cut from (e.g. the trial file name). Needed for event-level metrics in ``evaluate.py``
      (windows of one recording, ordered by ``starts``, form a time series). ``None`` if
      unknown.
    """

    windows: NDArray
    labels: NDArray[np.int64]
    subject_ids: NDArray[np.object_]
    starts: NDArray[np.int64]
    channels: tuple[str, ...] = ()
    recording_ids: NDArray[np.object_] | None = None

    def __post_init__(self) -> None:
        self.windows = np.asarray(self.windows)
        self.labels = np.asarray(self.labels, dtype=np.int64)
        self.subject_ids = np.asarray(self.subject_ids, dtype=object)
        self.starts = np.asarray(self.starts, dtype=np.int64)
        self.channels = tuple(self.channels)
        if self.windows.ndim != 3:
            raise ValueError(f"windows must be 3-D, got shape {self.windows.shape}")
        n = self.windows.shape[0]
        if not self.labels.shape == self.subject_ids.shape == self.starts.shape == (n,):
            raise ValueError("labels, subject_ids and starts must be 1-D with one entry per window")
        if self.channels and len(self.channels) != self.windows.shape[2]:
            raise ValueError(f"{len(self.channels)} channel names for {self.windows.shape[2]}")
        if self.recording_ids is not None:
            self.recording_ids = np.asarray(self.recording_ids, dtype=object)
            if self.recording_ids.shape != (n,):
                raise ValueError("recording_ids must be 1-D with one entry per window")

    def __len__(self) -> int:
        return self.windows.shape[0]

    @classmethod
    def concat(cls, sets: Sequence[WindowSet], dtype: DTypeLike = np.float32) -> WindowSet:
        """Join several sets (e.g. one per recording) with a single copy of the windows.

        ``dtype`` is the dtype of the joined windows (float32 by default to halve memory;
        ``None`` keeps the input dtype). All sets must have the same window shape and channels.
        """
        if not sets:
            raise ValueError("nothing to concatenate")
        shape, channels = sets[0].windows.shape[1:], sets[0].channels
        for s in sets[1:]:
            if s.windows.shape[1:] != shape:
                raise ValueError(f"window shape {s.windows.shape[1:]} differs from {shape}")
            if s.channels != channels:
                raise ValueError(f"channels {s.channels} differ from {channels}")
        with_ids = [s.recording_ids is not None for s in sets]
        if any(with_ids) and not all(with_ids):
            raise ValueError("some sets have recording ids and some do not")
        return cls(
            windows=np.concatenate([s.windows for s in sets], axis=0, dtype=dtype),
            labels=np.concatenate([s.labels for s in sets]),
            subject_ids=np.concatenate([s.subject_ids for s in sets]),
            starts=np.concatenate([s.starts for s in sets]),
            channels=channels,
            recording_ids=(
                np.concatenate([s.recording_ids for s in sets]) if all(with_ids) else None
            ),
        )


def save_windowset(ws: WindowSet, path: str | Path) -> None:
    """Save ``ws`` to an ``.npz`` file that loads without pickle.

    Subject and recording ids are stored as strings, so integer ids come back as strings
    (``7`` -> ``"7"``).
    """
    extra = {}
    if ws.recording_ids is not None:
        extra["recording_ids"] = np.array([str(r) for r in ws.recording_ids.tolist()], np.str_)
    np.savez(
        path,
        **extra,
        windows=ws.windows,
        labels=ws.labels,
        subject_ids=np.array([str(s) for s in ws.subject_ids.tolist()], dtype=np.str_),
        starts=ws.starts,
        channels=np.array(ws.channels, dtype=np.str_),
    )


def load_windowset(path: str | Path) -> WindowSet:
    """Load a set written by ``save_windowset`` (pickle is never enabled)."""
    with np.load(path, allow_pickle=False) as z:
        return WindowSet(
            windows=z["windows"],
            labels=z["labels"],
            subject_ids=np.array(z["subject_ids"].tolist(), dtype=object),
            starts=z["starts"],
            channels=tuple(z["channels"].tolist()),
            recording_ids=(
                np.array(z["recording_ids"].tolist(), dtype=object)
                if "recording_ids" in z.files
                else None
            ),
        )


def windows_from_recording(
    x: ArrayLike,
    sample_labels: ArrayLike,
    subject_id: Hashable,
    rate_hz: float,
    window_s: float,
    step_s: float,
    min_overlap: float = 0.5,
    background: int = 0,
    channels: Sequence[str] = (),
    recording_id: Hashable | None = None,
) -> WindowSet:
    """Cut one recording ``(n_samples, n_channels)`` into labelled windows of ``subject_id``.

    The windows are a view into ``x`` (no copy); ``channels`` optionally names the columns.
    """
    arr = np.asarray(x)
    if arr.ndim != 2:
        raise ValueError(f"recording must be 2-D (n_samples, n_channels), got shape {arr.shape}")
    lab = np.asarray(sample_labels)
    if lab.shape != (arr.shape[0],):
        raise ValueError("x and sample_labels must have the same length")
    if subject_id is None:
        raise ValueError("subject id None is not allowed (unknown subjects cause leakage)")
    length, step = window_params(rate_hz, window_s, step_s)
    starts = window_starts(arr.shape[0], length, step)
    return WindowSet(
        windows=sliding_windows(arr, length, step),
        labels=label_windows(lab, starts, length, min_overlap, background),
        subject_ids=np.full(starts.size, subject_id, dtype=object),
        starts=starts,
        channels=tuple(channels),
        recording_ids=(
            None if recording_id is None else np.full(starts.size, recording_id, dtype=object)
        ),
    )
