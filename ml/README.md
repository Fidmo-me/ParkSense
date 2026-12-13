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
(rule A3.3). It is stdlib-only (numpy is optional, used only by `WindowSet.as_numpy`).
The fall/freezing detector and the ML model are NOT here: `baseline_threshold.py` and
`models.py` are stubs that raise `NotImplementedError`; the students write them.

- `preprocess.py` — native axes/units/rate -> project convention (ax, ay, az, gx, gy, gz;
  g, deg/s, 100 Hz); linear resampler. Gravity/orientation handling is a TODO.
- `windowing.py` — sliding windows, labels by overlap rule, subject id per window.
- `loso.py` — Leave-One-Subject-Out splitter with a leakage check; sensitivity,
  specificity, false alarms per hour, confusion counts.
- `export.py` — writer and reader of the PSML binary format, see `EXPORT_FORMAT.md`.
- `tests/` — pytest tests on SYNTHETIC data only.

Run from the repository root: `python -m pytest ml -q` (and `python -m ruff check ml` if ruff
is installed). `ml/tests/conftest.py` adds `ml/src` to `sys.path`, so modules import as
`import loso`, `import export`, etc.
