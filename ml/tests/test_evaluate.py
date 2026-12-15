# AI-DRAFT: tests written by an AI assistant. Review and understand them before use (rule A3.3).
"""Tests for the LOSO evaluation harness. The models here are trivial test doubles, not
detectors: they only make the harness observable."""

from __future__ import annotations

import csv
import math
from typing import ClassVar

import numpy as np
import pytest

from evaluate import (
    FOLD_CSV_COLUMNS,
    ModelContractError,
    evaluate_loso,
    load_model_factory,
    main,
    summarize,
    write_folds_csv,
)
from loso import Confusion
from windowing import WindowSet, load_windowset, save_windowset


def make_set(per_subject: dict[str, list[int]]) -> WindowSet:
    """One window per label; window content encodes (subject index, label) so a model can be
    checked for what it was shown."""
    windows, labels, ids, starts = [], [], [], []
    for s_idx, (subj, labs) in enumerate(per_subject.items()):
        for k, lab in enumerate(labs):
            windows.append(np.full((4, 2), s_idx * 10 + lab, dtype=np.float32))
            labels.append(lab)
            ids.append(subj)
            starts.append(k * 2)
    return WindowSet(
        np.stack(windows),
        np.array(labels),
        np.array(ids, dtype=object),
        np.array(starts),
        ("ax", "ay"),
    )


class Oracle:
    """Reads the label back out of the window content (content = subject*10 + label)."""

    def fit(self, windows, labels):
        pass

    def predict(self, windows):
        return (windows[:, 0, 0].astype(np.int64) % 10).astype(np.int64)


class AlwaysOne:
    def fit(self, windows, labels):
        pass

    def predict(self, windows):
        return np.ones(len(windows), dtype=np.int64)


class Spy:
    """Records what it saw; predicts zeros."""

    instances: ClassVar[list[Spy]] = []

    def __init__(self):
        self.fit_calls = []
        self.predict_calls = []
        Spy.instances.append(self)

    def fit(self, windows, labels):
        self.fit_calls.append((windows.copy(), np.asarray(labels).copy()))

    def predict(self, windows):
        self.predict_calls.append(windows.copy())
        return np.zeros(len(windows), dtype=np.int64)


DATA = {"s1": [0, 0, 1, 1], "s2": [0, 1, 0, 0, 0], "s3": [0, 0, 0]}


def test_one_fold_per_subject_with_its_own_window_counts():
    results = evaluate_loso(make_set(DATA), Oracle)
    assert [r.held_out for r in results] == ["S1", "S2", "S3"]  # normalised ids
    assert [r.n_test for r in results] == [4, 5, 3]
    assert [r.n_train for r in results] == [8, 7, 9]


def test_perfect_model_gives_perfect_confusions():
    results = evaluate_loso(make_set(DATA), Oracle)
    assert results[0].confusion == Confusion(tp=2, fp=0, tn=2, fn=0)
    assert results[1].confusion == Confusion(tp=1, fp=0, tn=4, fn=0)
    assert results[2].confusion == Confusion(tp=0, fp=0, tn=3, fn=0)


def test_model_sees_only_training_subjects_in_fit_and_only_held_out_in_predict():
    Spy.instances.clear()
    evaluate_loso(make_set(DATA), Spy)
    subject_of = lambda w: int(w[0, 0]) // 10
    for fold, spy in enumerate(Spy.instances):
        ((train_windows, train_labels),) = spy.fit_calls
        (test_windows,) = spy.predict_calls
        assert fold not in {subject_of(w) for w in train_windows}
        assert {subject_of(w) for w in test_windows} == {fold}
        assert len(train_labels) == len(train_windows)


def test_a_fresh_model_is_built_for_every_fold():
    Spy.instances.clear()
    evaluate_loso(make_set(DATA), Spy)
    assert len(Spy.instances) == 3
    assert all(len(s.fit_calls) == 1 for s in Spy.instances)


def test_model_gets_raw_labels_and_positive_classes_are_binarized_for_scoring():
    data = {"a": [0, 2, 1], "b": [2, 0, 0]}
    Spy.instances.clear()
    results = evaluate_loso(make_set(data), Spy, positive=(2,))
    assert sorted(Spy.instances[0].fit_calls[0][1].tolist()) == [0, 0, 2]  # raw, incl. class 2
    # Spy predicts 0 everywhere: subject a has one class-2 window -> one miss, the 1 is negative.
    assert results[0].confusion == Confusion(tp=0, fp=0, tn=2, fn=1)


def test_only_the_chosen_positive_class_counts_as_an_event():
    data = {"a": [0, 2, 2, 1], "b": [1, 0, 0]}
    results = evaluate_loso(make_set(data), Oracle, positive=(2,))
    # Class 1 is NOT an event here: the oracle's 1 is a true negative, its 2s true positives.
    assert results[0].confusion == Confusion(tp=2, fp=0, tn=2, fn=0)
    assert results[1].confusion == Confusion(tp=0, fp=0, tn=3, fn=0)


def test_wrong_prediction_length_is_a_contract_error():
    class Short(AlwaysOne):
        def predict(self, windows):
            return np.ones(len(windows) - 1, dtype=np.int64)

    with pytest.raises(ModelContractError, match="shape"):
        evaluate_loso(make_set(DATA), Short)


def test_float_predictions_are_a_contract_error():
    class Probabilities(AlwaysOne):
        def predict(self, windows):
            return np.full(len(windows), 0.7)

    with pytest.raises(ModelContractError, match="integer"):
        evaluate_loso(make_set(DATA), Probabilities)


def test_boolean_predictions_are_accepted():
    class Bools(AlwaysOne):
        def predict(self, windows):
            return np.ones(len(windows), dtype=bool)

    results = evaluate_loso(make_set(DATA), Bools)
    assert results[0].confusion == Confusion(tp=2, fp=2, tn=0, fn=0)


def test_model_cannot_change_the_dataset():
    ws = make_set(DATA)
    before = ws.windows.copy()

    class Vandal(AlwaysOne):
        def fit(self, windows, labels):
            windows[:] = -1

        def predict(self, windows):
            windows[:] = -1
            return super().predict(windows)

    evaluate_loso(ws, Vandal)
    np.testing.assert_array_equal(ws.windows, before)


def test_summary_pools_counts_and_averages_per_subject_sensitivity():
    results = evaluate_loso(make_set(DATA), AlwaysOne)
    s = summarize(results, step_s=0.5)
    assert s.pooled == Confusion(tp=3, fp=9, tn=0, fn=0)
    assert s.pooled.sensitivity == 1.0
    # 9 negative windows * 0.5 s = 4.5 s = 1/800 h; 9 false alarms -> 7200 per hour.
    assert s.fp_per_hour == pytest.approx(7200.0)
    # s3 has no events, so it does not enter the per-subject sensitivity average.
    assert s.n_subjects_with_events == 2
    assert s.mean_sensitivity == 1.0
    assert s.std_sensitivity == 0.0


def test_summary_per_subject_mean_differs_from_pooled_when_subjects_differ():
    class FirstHalf(AlwaysOne):
        """Catches s1's events (content 1) but not s2's (content 11)."""

        def predict(self, windows):
            return (windows[:, 0, 0] == 1).astype(np.int64)

    s = summarize(evaluate_loso(make_set(DATA), FirstHalf), step_s=0.5)
    assert s.pooled.sensitivity == pytest.approx(2 / 3)
    assert s.mean_sensitivity == pytest.approx(0.5)  # s1: 1.0, s2: 0.0


def test_fold_csv_has_protocol_columns_and_one_row_per_fold(tmp_path):
    results = evaluate_loso(make_set(DATA), AlwaysOne)
    path = tmp_path / "folds.csv"
    write_folds_csv(
        results,
        path,
        model="always-one",
        window_s=2.0,
        step_s=0.5,
        commit="abc1234",
        date="2026-12-15",
    )
    with path.open(newline="", encoding="utf-8") as f:
        rows = list(csv.DictReader(f))
    assert tuple(rows[0].keys()) == FOLD_CSV_COLUMNS
    assert [r["held_out_subject"] for r in rows] == ["S1", "S2", "S3"]
    first = rows[0]
    assert (first["tp"], first["fn"], first["fp"], first["tn"]) == ("2", "0", "2", "0")
    assert float(first["n_adl_hours"]) == pytest.approx(2 * 0.5 / 3600)
    assert float(first["fp_per_hour"]) == pytest.approx(2 / (2 * 0.5 / 3600))
    assert rows[2]["sensitivity"] == ""  # no events for s3: empty, not NaN or 0
    assert first["n_fall_events"] == ""  # needs recording ids, not available yet
    assert first["model"] == "always-one" and first["commit"] == "abc1234"


def test_windowset_round_trips_through_npz_without_pickle(tmp_path):
    ws = make_set(DATA)
    path = tmp_path / "ws.npz"
    save_windowset(ws, path)
    back = load_windowset(path)
    np.testing.assert_array_equal(back.windows, ws.windows)
    np.testing.assert_array_equal(back.labels, ws.labels)
    np.testing.assert_array_equal(back.starts, ws.starts)
    assert back.subject_ids.tolist() == ws.subject_ids.tolist()
    assert back.channels == ws.channels
    with np.load(path, allow_pickle=False) as z:  # loadable without pickle
        assert set(z.files) >= {"windows", "labels", "subject_ids", "starts", "channels"}


def test_integer_subject_ids_come_back_as_strings(tmp_path):
    ws = WindowSet(np.zeros((2, 3, 1)), [0, 1], np.array([7, 12], dtype=object), [0, 1])
    save_windowset(ws, tmp_path / "ws.npz")
    assert load_windowset(tmp_path / "ws.npz").subject_ids.tolist() == ["7", "12"]


def test_load_model_factory_resolves_module_and_attribute():
    factory = load_model_factory("evaluate:summarize")
    assert factory is summarize


def test_load_model_factory_rejects_non_callables():
    with pytest.raises(TypeError):
        load_model_factory("evaluate:FOLD_CSV_COLUMNS")


@pytest.mark.parametrize("spec", ["no_colon", "evaluate:", ":x", "evaluate:does_not_exist"])
def test_load_model_factory_rejects_bad_specs(spec):
    with pytest.raises(ValueError):
        load_model_factory(spec)


def test_cli_writes_csv_and_prints_summary(tmp_path, capsys, monkeypatch):
    import sys
    import types

    fake = types.ModuleType("fake_models_for_cli")
    fake.build = AlwaysOne
    monkeypatch.setitem(sys.modules, "fake_models_for_cli", fake)
    save_windowset(make_set(DATA), tmp_path / "ws.npz")
    out = tmp_path / "folds.csv"
    code = main(
        [
            str(tmp_path / "ws.npz"),
            "fake_models_for_cli:build",
            "--window-s",
            "2",
            "--step-s",
            "0.5",
            "--out",
            str(out),
            "--commit",
            "abc",
            "--name",
            "dummy",
        ]
    )
    assert code == 0
    assert out.exists()
    printed = capsys.readouterr().out
    assert "subjects: 3" in printed and "sensitivity" in printed


def test_cli_reports_unwritten_model_clearly(tmp_path, capsys, monkeypatch):
    import sys
    import types

    def stub():
        raise NotImplementedError("to be written by the students")

    fake = types.ModuleType("fake_stub_models")
    fake.build = stub
    monkeypatch.setitem(sys.modules, "fake_stub_models", fake)
    save_windowset(make_set(DATA), tmp_path / "ws.npz")
    code = main(
        [
            str(tmp_path / "ws.npz"),
            "fake_stub_models:build",
            "--window-s",
            "2",
            "--step-s",
            "0.5",
            "--out",
            str(tmp_path / "x.csv"),
        ]
    )
    assert code == 2
    assert "not written yet" in capsys.readouterr().err


def test_nan_is_never_written_to_csv(tmp_path):
    results = evaluate_loso(make_set({"a": [0, 0], "b": [0, 0]}), AlwaysOne)
    write_folds_csv(
        results, tmp_path / "f.csv", model="m", window_s=2, step_s=0.5, commit="c", date="d"
    )
    text = (tmp_path / "f.csv").read_text(encoding="utf-8")
    assert "nan" not in text.lower()
    assert math.isnan(results[0].confusion.sensitivity)


def test_threshold_adapter_tunes_on_fit_data_and_applies_rule_per_window(monkeypatch):
    import baseline_threshold
    from evaluate import threshold_baseline_model

    seen = {}

    def fake_tune(windows, labels, rate_hz=100.0):
        seen["tune"] = rate_hz
        # Depends on the training data: just below the smallest event window content.
        return float(windows[labels == 1][:, 0, 0].min()) - 0.5

    def fake_detect(window, accel_threshold_g, rate_hz=100.0):
        seen.setdefault("thr", set()).add(accel_threshold_g)
        return bool(window[0, 0] > accel_threshold_g)

    monkeypatch.setattr(baseline_threshold, "tune_threshold", fake_tune)
    monkeypatch.setattr(baseline_threshold, "impact_threshold_detect", fake_detect)

    results = evaluate_loso(make_set(DATA), threshold_baseline_model)
    # Window content is subject*10 + label: s1 -> 0/1, s2 -> 10/11, s3 -> 20.
    # Fold s1 trains on s2+s3, events 11 -> threshold 10.5: s1 (0, 1) never fires.
    # Fold s2 trains on s1+s3, events 1 -> threshold 0.5: every s2 window fires.
    # Fold s3 trains on s1+s2, events 1 -> threshold 0.5: every s3 window fires.
    assert seen["thr"] == {10.5, 0.5}
    assert seen["tune"] == 100.0
    assert results[0].confusion == Confusion(tp=0, fp=0, tn=2, fn=2)
    assert results[1].confusion == Confusion(tp=1, fp=4, tn=0, fn=0)
    assert results[2].confusion == Confusion(tp=0, fp=3, tn=0, fn=0)


def test_threshold_adapter_passes_the_rate():
    from evaluate import threshold_baseline_model

    assert threshold_baseline_model(rate_hz=50.0).rate_hz == 50.0


def test_threshold_adapter_decides_each_window_separately(monkeypatch):
    import baseline_threshold
    from evaluate import threshold_baseline_model

    monkeypatch.setattr(baseline_threshold, "tune_threshold", lambda w, lab, rate_hz=100.0: 0.5)
    # Fires on the label digit of the content, so a correct adapter scores perfectly.
    monkeypatch.setattr(
        baseline_threshold,
        "impact_threshold_detect",
        lambda w, thr, rate_hz=100.0: bool(w[0, 0] % 10 > thr),
    )
    results = evaluate_loso(make_set(DATA), threshold_baseline_model)
    assert [r.confusion for r in results] == [
        Confusion(tp=2, tn=2),
        Confusion(tp=1, tn=4),
        Confusion(tn=3),
    ]


# ---- event metrics (added 2026-12-15) ----------------------------------------------------------


def with_recordings(ws: WindowSet, recording_ids) -> WindowSet:
    return WindowSet(
        ws.windows,
        ws.labels,
        ws.subject_ids,
        ws.starts,
        ws.channels,
        recording_ids=np.array(recording_ids, dtype=object),
    )


def test_event_counts_per_fold_need_recording_ids():
    plain = evaluate_loso(make_set(DATA), Oracle)
    assert all(r.events is None for r in plain)
    # one recording per subject (DATA: s1 0011, s2 01000, s3 000)
    rec = with_recordings(make_set(DATA), ["a"] * 4 + ["b"] * 5 + ["c"] * 3)
    results = evaluate_loso(rec, Oracle)
    assert [(r.events.n_events, r.events.n_detected, r.events.n_false_alarms) for r in results] == [
        (1, 1, 0),
        (1, 1, 0),
        (0, 0, 0),
    ]


def test_events_are_counted_in_time_order_within_each_recording():
    # Subject s1 has two recordings stored interleaved and out of order.
    labels = [0, 1, 0, 1]
    windows = np.stack([np.full((4, 2), lab, dtype=np.float32) for lab in labels])
    ws = WindowSet(
        np.concatenate([windows, np.zeros((1, 4, 2), dtype=np.float32)]),
        labels + [0],
        np.array(["s1"] * 4 + ["s2"], dtype=object),
        np.array([2, 2, 0, 0, 0]),  # starts: r1 has windows at 0 and 2, r2 too
        recording_ids=np.array(["r1", "r2", "r1", "r2", "x"], dtype=object),
    )
    results = evaluate_loso(ws, AlwaysOne)
    # r1 (starts 0, 2): truth 0,0 -> one false alarm run; r2: truth 1,1 -> one event, caught.
    ev = results[0].events
    assert (ev.n_events, ev.n_detected, ev.n_false_alarms) == (1, 1, 1)


def test_summary_has_event_sensitivity_and_false_alarm_events_per_hour():
    rec = with_recordings(make_set(DATA), ["a"] * 4 + ["b"] * 5 + ["c"] * 3)
    s = summarize(evaluate_loso(rec, AlwaysOne), step_s=0.5)
    # AlwaysOne: every recording is one alarm run. a, b contain events (caught), c is a false
    # alarm run. Negative windows: 9 -> 4.5 s -> 1 false alarm event per 4.5 s = 800 per hour.
    assert s.events.n_events == 2 and s.events.n_detected == 2 and s.events.n_false_alarms == 1
    assert s.events.sensitivity == 1.0
    assert s.false_alarm_events_per_hour == pytest.approx(800.0)
    assert summarize(evaluate_loso(make_set(DATA), AlwaysOne), step_s=0.5).events is None


def test_fold_csv_fills_event_columns_when_recordings_are_known(tmp_path):
    rec = with_recordings(make_set(DATA), ["a"] * 4 + ["b"] * 5 + ["c"] * 3)
    path = tmp_path / "f.csv"
    write_folds_csv(
        evaluate_loso(rec, AlwaysOne), path, model="m", window_s=2, step_s=0.5, commit="c", date="d"
    )
    with path.open(newline="", encoding="utf-8") as f:
        rows = list(csv.DictReader(f))
    assert tuple(rows[0].keys()) == FOLD_CSV_COLUMNS
    assert [r["n_fall_events"] for r in rows] == ["1", "1", "0"]
    assert [r["detected_fall_events"] for r in rows] == ["1", "1", "0"]
    assert [r["false_alarm_events"] for r in rows] == ["0", "0", "1"]
    assert rows[2]["event_sensitivity"] == ""  # no events for s3
    assert float(rows[2]["false_alarm_events_per_hour"]) == pytest.approx(1 / (3 * 0.5 / 3600))


def test_shuffled_windows_are_put_back_in_time_order_before_counting_events():
    # One recording stored out of order: starts 0, 2, 1 with labels 1, 1, 0.
    # In time order the labels are 1, 0, 1: two separate events, not one.
    labels = [1, 1, 0, 0]
    ws = WindowSet(
        np.zeros((4, 4, 2), dtype=np.float32),
        labels,
        np.array(["s1", "s1", "s1", "s2"], dtype=object),
        np.array([0, 2, 1, 0]),
        recording_ids=np.array(["r1", "r1", "r1", "x"], dtype=object),
    )
    ev = evaluate_loso(ws, AlwaysOne)[0].events
    assert (ev.n_events, ev.n_detected, ev.n_false_alarms) == (2, 2, 0)


def test_detection_delay_per_fold_and_in_csv(tmp_path):
    class LateByOne(AlwaysOne):
        """Alarms on every window except the first one of each recording."""

        def predict(self, windows):
            out = np.ones(len(windows), dtype=np.int64)
            out[0] = 0
            return out

    # s1: labels 0 0 1 1 (event starts at index 2) -> first alarm inside the event at once;
    # s2: labels 0 1 0 0 0 -> event at index 1, alarm at index 1 -> delay 0 steps.
    rec = with_recordings(make_set(DATA), ["a"] * 4 + ["b"] * 5 + ["c"] * 3)
    results = evaluate_loso(rec, LateByOne)
    assert [r.detection_delays for r in results] == [(0,), (0,), ()]
    path = tmp_path / "f.csv"
    write_folds_csv(results, path, model="m", window_s=2.0, step_s=0.5, commit="c", date="d")
    with path.open(newline="", encoding="utf-8") as f:
        rows = list(csv.DictReader(f))
    # delay in seconds = steps * step_s + window_s (end of the alarming window)
    assert [r["detection_delay_s_median"] for r in rows] == ["2.0", "2.0", ""]


def test_detection_delay_counts_steps_from_the_first_event_window():
    labels = [0, 1, 1, 1, 0]
    ws = WindowSet(
        np.zeros((5, 4, 2), dtype=np.float32), labels,
        np.array(["s1"] * 4 + ["s2"], dtype=object), np.array([0, 1, 2, 3, 0]),
        recording_ids=np.array(["r"] * 4 + ["x"], dtype=object),
    )  # fmt: skip

    class ThirdWindow(AlwaysOne):
        def predict(self, windows):
            out = np.zeros(len(windows), dtype=np.int64)
            if len(windows) == 4:
                out[3] = 1  # event occupies windows 1-3; alarm on the third of them
            return out

    results = evaluate_loso(ws, ThirdWindow)
    assert results[0].detection_delays == (2,)
    s = summarize(results, step_s=0.5)
    assert s.detection_delay_steps_median == 2.0


def test_summary_uses_the_median_delay_not_the_mean():
    labels = [1, 0, 1, 0, 1, 1, 1, 1, 0]
    preset = np.array([1, 0, 1, 0, 0, 0, 0, 1, 0])  # delays 0, 0 and 3 steps
    ws = WindowSet(
        np.zeros((10, 4, 2), dtype=np.float32), labels + [0],
        np.array(["s1"] * 9 + ["s2"], dtype=object), np.array(list(range(9)) + [0]),
        recording_ids=np.array(["r"] * 9 + ["x"], dtype=object),
    )  # fmt: skip

    class Preset(AlwaysOne):
        def predict(self, windows):
            return preset if len(windows) == 9 else np.zeros(len(windows), dtype=np.int64)

    results = evaluate_loso(ws, Preset)
    assert results[0].detection_delays == (0, 0, 3)
    assert summarize(results, step_s=0.5).detection_delay_steps_median == 0.0  # mean would be 1


def test_protocol_01_documents_the_same_columns_as_the_harness():
    from pathlib import Path

    doc = Path(__file__).resolve().parents[2] / "docs" / "test-protocols" / "01-fall-model.md"
    headers = [
        ln.strip() for ln in doc.read_text(encoding="utf-8").splitlines()
        if ln.startswith("date,commit,model,")
    ]  # fmt: skip
    assert headers == [",".join(FOLD_CSV_COLUMNS)], "update the CSV header in protocol 01"
