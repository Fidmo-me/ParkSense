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
