# AI-DRAFT: evaluation tooling written by an AI assistant. Review and understand it before use
# (rule A3.3). It runs the students' models; it contains no detector or model logic.
"""Leave-One-Subject-Out evaluation of any model that follows ``models.WindowClassifier``.

For every held-out subject a FRESH model is built with ``make_model()``, trained with
``fit(train_windows, train_labels)`` on the other subjects only, and asked for
``predict(test_windows)`` on the held-out subject. The model receives copies of the windows,
so it cannot change the dataset. Labels given to ``fit`` are the raw labels (multi-class
allowed); for scoring, both truth and predictions are binarized with ``positive``.

What this module does NOT decide (the students do, and record it): the windowing, the label
rule, which classes count as events, the threshold or model, and any per-fold preprocessing
(which must also be fitted on the training subjects only: do it inside your model's ``fit``).

Command line (from ``ml/``)::

    python src/evaluate.py data/windows.npz models:build_gradient_boosting \
        --window-s 2 --step-s 0.5 --out runs/gb_folds.csv --commit <git hash>

The ``.npz`` file is written with ``windowing.save_windowset``. The CSV follows the table in
``docs/test-protocols/01-fall-model.md`` (one row per fold).
"""

from __future__ import annotations

import argparse
import csv
import datetime as _dt
import importlib
import math
import sys
from collections.abc import Callable, Collection, Hashable, Sequence
from dataclasses import dataclass
from pathlib import Path

import numpy as np

if __package__ in (None, ""):  # run as a script: make sibling modules importable
    sys.path.insert(0, str(Path(__file__).resolve().parent))

from loso import Confusion, binarize, confusion_counts, false_alarms_per_hour, loso_splits, pooled
from windowing import WindowSet, load_windowset


class ModelContractError(ValueError):
    """The model's output does not follow ``models.WindowClassifier``."""


@dataclass(frozen=True)
class FoldResult:
    held_out: Hashable
    confusion: Confusion
    n_train: int
    n_test: int


@dataclass(frozen=True)
class Summary:
    pooled: Confusion
    fp_per_hour: float
    mean_sensitivity: float
    std_sensitivity: float
    n_subjects: int
    n_subjects_with_events: int


def _check_predictions(pred: object, n: int) -> np.ndarray:
    arr = np.asarray(pred)
    if arr.shape != (n,):
        raise ModelContractError(f"predict returned shape {arr.shape}, expected ({n},)")
    if not (arr.dtype == bool or np.issubdtype(arr.dtype, np.integer)):
        raise ModelContractError(
            f"predict must return integer class labels, got dtype {arr.dtype} "
            "(threshold probabilities inside the model)"
        )
    return arr.astype(np.int64)


def evaluate_loso(
    ws: WindowSet,
    make_model: Callable[[], object],
    positive: Collection[int] = (1,),
) -> list[FoldResult]:
    """Run one LOSO fold per subject (sorted subject order) and score it."""
    results = []
    truth = binarize(ws.labels, positive)
    for held_out, train_idx, test_idx in loso_splits(ws.subject_ids):
        model = make_model()
        model.fit(ws.windows[train_idx], ws.labels[train_idx].copy())  # fancy index = copy
        pred = _check_predictions(model.predict(ws.windows[test_idx]), test_idx.size)
        results.append(
            FoldResult(
                held_out=held_out,
                confusion=confusion_counts(truth[test_idx], binarize(pred, positive)),
                n_train=int(train_idx.size),
                n_test=int(test_idx.size),
            )
        )
    return results


def summarize(results: Sequence[FoldResult], step_s: float) -> Summary:
    """Pooled counts plus the per-subject sensitivity mean and spread.

    Subjects without events have no sensitivity and are left out of the mean/std.
    """
    total = pooled([r.confusion for r in results])
    sens = [r.confusion.sensitivity for r in results]
    sens = [s for s in sens if not math.isnan(s)]
    return Summary(
        pooled=total,
        fp_per_hour=false_alarms_per_hour(total.fp, total.n_negative, step_s),
        mean_sensitivity=float(np.mean(sens)) if sens else math.nan,
        std_sensitivity=float(np.std(sens)) if sens else math.nan,
        n_subjects=len(results),
        n_subjects_with_events=len(sens),
    )


class ThresholdBaselineModel:
    """Adapter: lets ``evaluate_loso`` run the students' threshold baseline.

    ``fit`` calls ``baseline_threshold.tune_threshold`` on the training windows of the fold;
    ``predict`` applies ``baseline_threshold.impact_threshold_detect`` to every window. The
    functions are looked up at call time, so the students' current code is always used. The
    rule and the tuning are the students' work; this class only connects them.
    """

    def __init__(self, rate_hz: float = 100.0) -> None:
        self.rate_hz = rate_hz
        self.threshold_g: float | None = None

    def fit(self, windows: np.ndarray, labels: np.ndarray) -> None:
        import baseline_threshold

        self.threshold_g = float(
            baseline_threshold.tune_threshold(windows, labels, rate_hz=self.rate_hz)
        )

    def predict(self, windows: np.ndarray) -> np.ndarray:
        import baseline_threshold

        if self.threshold_g is None:
            raise RuntimeError("fit must be called before predict")
        detect = baseline_threshold.impact_threshold_detect
        return np.array(
            [bool(detect(w, self.threshold_g, rate_hz=self.rate_hz)) for w in windows], dtype=bool
        )


def threshold_baseline_model(rate_hz: float = 100.0) -> ThresholdBaselineModel:
    """Factory for ``evaluate_loso`` / the CLI: ``evaluate:threshold_baseline_model``."""
    return ThresholdBaselineModel(rate_hz)


FOLD_CSV_COLUMNS = (
    "date", "commit", "model", "window_s", "step_s", "held_out_subject", "n_fall_events",
    "n_adl_hours", "tp", "fn", "fp", "tn", "sensitivity", "fp_per_hour", "model_size_kb",
    "quantized",
)  # fmt: skip


def _num(x: float) -> str:
    return "" if math.isnan(x) else repr(float(x))


def write_folds_csv(
    results: Sequence[FoldResult],
    path: str | Path,
    *,
    model: str,
    window_s: float,
    step_s: float,
    commit: str,
    date: str,
    model_size_kb: str = "",
    quantized: str = "",
) -> None:
    """One row per fold in the column order of ``FOLD_CSV_COLUMNS``.

    Undefined values (sensitivity without events, rate without negative data) are left empty.
    ``n_fall_events`` is left empty: counting events needs recording ids, which ``WindowSet``
    does not carry yet. ``n_adl_hours`` is the time covered by negative windows.
    """
    with Path(path).open("w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(FOLD_CSV_COLUMNS)
        for r in results:
            c = r.confusion
            hours = c.n_negative * step_s / 3600.0
            w.writerow([
                date, commit, model, window_s, step_s, r.held_out, "", repr(hours),
                c.tp, c.fn, c.fp, c.tn, _num(c.sensitivity),
                _num(false_alarms_per_hour(c.fp, c.n_negative, step_s)), model_size_kb,
                quantized,
            ])  # fmt: skip


def load_model_factory(spec: str) -> Callable[[], object]:
    """Resolve ``"module:attribute"`` (e.g. ``"models:build_gradient_boosting"``)."""
    module_name, sep, attr = spec.partition(":")
    if not sep or not module_name or not attr:
        raise ValueError(f"model must be given as module:function, got {spec!r}")
    module = importlib.import_module(module_name)
    try:
        factory = getattr(module, attr)
    except AttributeError:
        raise ValueError(f"{module_name} has no attribute {attr!r}") from None
    if not callable(factory):
        raise TypeError(f"{spec} is not callable")
    return factory


def main(argv: Sequence[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("windows", type=Path, help=".npz written by windowing.save_windowset")
    p.add_argument("model", help="module:function that builds a new model, e.g. models:build_x")
    p.add_argument("--window-s", type=float, required=True, help="window length used, seconds")
    p.add_argument("--step-s", type=float, required=True, help="window step used, seconds")
    p.add_argument("--positive", type=int, nargs="+", default=[1], help="event class ids")
    p.add_argument("--out", type=Path, required=True, help="per-fold CSV to write")
    p.add_argument("--commit", default="", help="git commit of the code that was evaluated")
    p.add_argument("--name", default="", help="model name for the CSV (default: the spec)")
    args = p.parse_args(argv)

    ws = load_windowset(args.windows)
    factory = load_model_factory(args.model)
    try:
        results = evaluate_loso(ws, factory, positive=args.positive)
    except NotImplementedError as e:
        print(f"{args.model} is not written yet: {e}", file=sys.stderr)
        return 2
    except ModelContractError as e:
        print(f"model output is invalid: {e}", file=sys.stderr)
        return 1

    args.out.parent.mkdir(parents=True, exist_ok=True)
    write_folds_csv(
        results, args.out, model=args.name or args.model, window_s=args.window_s,
        step_s=args.step_s, commit=args.commit, date=_dt.date.today().isoformat(),
    )  # fmt: skip
    s = summarize(results, args.step_s)
    print(f"subjects: {s.n_subjects} ({s.n_subjects_with_events} with events)")
    print(f"pooled: tp={s.pooled.tp} fn={s.pooled.fn} fp={s.pooled.fp} tn={s.pooled.tn}")
    print(f"pooled sensitivity: {s.pooled.sensitivity:.3f}  specificity: "
          f"{s.pooled.specificity:.3f}  false alarms per hour: {s.fp_per_hour:.2f}")  # fmt: skip
    print(f"per-subject sensitivity: mean {s.mean_sensitivity:.3f}, std {s.std_sensitivity:.3f}")
    print(f"per-fold rows written to {args.out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
