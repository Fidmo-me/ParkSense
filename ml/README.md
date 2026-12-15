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
- `evaluate.py` — runs any model that follows `models.WindowClassifier` through LOSO (a fresh
  model per fold, `fit` sees training subjects only) and writes one CSV row per fold in the
  format of `docs/test-protocols/01-fall-model.md`. Windows are stored once with
  `windowing.save_windowset` (`.npz`, no pickle). Example:
  `python src/evaluate.py data/windows.npz models:build_gradient_boosting --window-s 2
  --step-s 0.5 --out runs/gb.csv --commit <git hash>`. The threshold baseline runs through the
  same harness with `evaluate:threshold_baseline_model` (an adapter that calls the team's
  `tune_threshold` in `fit` and `impact_threshold_detect` per window in `predict`). `windows.npz` for SisFall
  comes from `sisfall_dataset.py`, for Kaggle FoG from `fog_dataset.py` (both below).
- `sisfall_dataset.py` — SisFall trials -> `WindowSet` at 100 Hz in the project frame (ADXL345 +
  ITG3200, scale from the dataset Readme, axis signs from the paper, the gravity sign measured
  on the data). Labels follow team decision 18: the whole fall trial is 1, the whole activity
  trial 0. Example: `python src/sisfall_dataset.py data/raw/sisfall/SisFall_dataset
  --window-s 2 --step-s 0.5 --out data/processed/sisfall_w2_s0.5.npz` (window size and step
  are the team's choice and must be given).
- `fog_dataset.py` — Kaggle FoG (`train/tdcsfog`, `train/defog`) -> `WindowSet` at 100 Hz, in g,
  accelerometer only. Labels 1/2/3 = StartHesitation/Turn/Walking (decision 21; score with
  `evaluate.py --positive 1 2 3`); defog windows with any `Valid = false` sample are dropped
  and each valid stretch is its own recording (decision 22); a class labels a window if it
  covers >= `--min-overlap` of it (default 0.5, decision 23, to be confirmed). Example:
  `python src/fog_dataset.py "data/raw/competition/Competition Dataset" --window-s 2
  --step-s 0.5 --out data/processed/fog_w2_s0.5.npz`.
- `parity.py` — writes `firmware/core/testdata/window_vectors.txt`, which a Rust test uses to
  check that the firmware cuts windows exactly like `windowing.py`. Rerun after a deliberate
  change to the windowing: `python src/parity.py`.
- `tests/` — pytest tests on SYNTHETIC data only. `test_model_contract.py` checks the
  interface of the team's models, features and threshold baseline; its tests are skipped
  (pytest prints `s`) until the corresponding stub is written, then run automatically.

Run from `ml/`: `python -m pytest -q`, `python -m ruff check .` and
`python -m ruff format --check .` (needs numpy, scipy, scikit-learn, pytest and ruff).
`ml/tests/conftest.py` adds `ml/src` to `sys.path`, so modules import as `import loso`,
`import export`, etc.
