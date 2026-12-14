# ml/

Training and evaluation (Python). Training runs on a separate machine, not on the
development laptop; this folder only holds code and exported artifacts.

Layout:
- `data/` — download scripts only. Raw data is not committed (see `.gitignore`).
- `src/` — preprocessing, models, Leave-One-Subject-Out evaluation.
- `export/` — export of quantized weights and test vectors for the Rust inference code.
- `notebooks/` — experiments.

Datasets (check licenses before use, record them in `docs/sources.md`):
SisFall, Kaggle "Parkinson's Freezing of Gait Prediction".

## Scaffold in `src/` (AI-DRAFT)

AI-DRAFT: the code below was drafted by an AI assistant; review and understand it before use
(rule A3.3). It works on numpy arrays and uses the declared dependencies numpy, scipy and
scikit-learn. The fall/freezing detector and the ML model are NOT here: `baseline_threshold.py`
and `models.py` are stubs that only fix the interface (shapes, units, train on training subjects
only); the students design, write and document them.

Data layout: a recording is a float array `(n_samples, n_channels)`; windows are
`(n_windows, window_len, n_channels)`; labels, subject ids and start samples are 1-D per window.

- `preprocess.py` — native axes/units/rate -> project convention (g, deg/s, 100 Hz).
  Channels are a configurable subset of `ax, ay, az, gx, gy, gz`, always in that canonical
  order, chosen per dataset in `DatasetConfig` (e.g. accelerometer-only for Kaggle FoG /
  Daphnet); `select_channels` picks a subset per task. Whether FoG is trained on accelerometer
  only is an open team decision. Resampling uses `scipy.signal.resample_poly` (anti-aliasing
  FIR); `resample_timestamps` for non-uniform timestamps does NOT anti-alias.
  Gravity/orientation handling is a TODO.
- `windowing.py` — sliding windows as a read-only view (`sliding_window_view`, no copy),
  labels by overlap rule, subject id per window; `WindowSet.concat` copies once to float32.
- `loso.py` — Leave-One-Subject-Out folds via scikit-learn `LeaveOneGroupOut`, plus an
  explicit leakage check on every fold; sensitivity, specificity, false alarms per hour,
  confusion counts.
- `export.py` — writer and reader of the PSML binary format, see `EXPORT_FORMAT.md`.
- `tests/` — pytest tests on SYNTHETIC data only.

Run from `ml/`: `python -m pytest -q`, `python -m ruff check .` and
`python -m ruff format --check .` (needs numpy, scipy, scikit-learn, pytest and ruff).
`ml/tests/conftest.py` adds `ml/src` to `sys.path`, so modules import as `import loso`,
`import export`, etc.
