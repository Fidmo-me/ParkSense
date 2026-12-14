# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Tests for fog_io.py. All sample data here is SYNTHETIC but copies the real CSV layout.

Real layout, checked against the Kaggle FoG data (Zenodo copy 10959560) on 2026-12-14:
a header row, then one row per sample. tdcsfog files: ``Time,AccV,AccML,AccAP,StartHesitation,
Turn,Walking``; defog files add ``Valid,Task`` with ``true``/``false`` text; notype files have
``Event`` instead of the three labels. Metadata files: ``Id,Subject,Visit,...``.
"""

import numpy as np
import pytest

from fog_io import parse_fog_csv_text, parse_subject_map_text, read_fog_csv, read_subject_map

TDCS = (
    "Time,AccV,AccML,AccAP,StartHesitation,Turn,Walking\n"
    "0,-9.5,0.5,-1.4,0,0,0\n"
    "1,-9.6,0.6,-1.5,0,1,0\n"
)
DEFOG = (
    "Time,AccV,AccML,AccAP,StartHesitation,Turn,Walking,Valid,Task\n"
    "0,-1.0,0.04,-0.25,0,0,0,false,false\n"
    "1,-1.0,0.03,-0.25,1,0,0,true,true\n"
)
META = "Id,Subject,Visit,Test,Medication\n001a4fd185,ebb8b5,2,3,off\n003f117e14,13abfd,3,2,on\n"


def test_columns_come_back_by_name_in_file_order():
    cols = parse_fog_csv_text(TDCS)
    assert list(cols) == ["Time", "AccV", "AccML", "AccAP", "StartHesitation", "Turn", "Walking"]
    assert all(len(v) == 2 for v in cols.values())


def test_integer_columns_stay_integers_and_float_columns_are_floats():
    cols = parse_fog_csv_text(TDCS)
    assert cols["Time"].dtype.kind == "i"
    assert cols["Turn"].dtype.kind == "i"
    assert cols["AccV"].dtype == np.float64
    assert cols["Turn"].tolist() == [0, 1]
    assert cols["AccV"].tolist() == [-9.5, -9.6]


def test_true_false_text_becomes_bool():
    cols = parse_fog_csv_text(DEFOG)
    assert cols["Valid"].dtype == np.bool_
    assert cols["Task"].tolist() == [False, True]


def test_windows_line_ends_and_blank_lines_are_fine():
    cols = parse_fog_csv_text(TDCS.replace("\n", "\r\n") + "\r\n\r\n")
    assert len(cols["Time"]) == 2


def test_header_only_gives_empty_columns():
    cols = parse_fog_csv_text("Time,AccV\n")
    assert list(cols) == ["Time", "AccV"]
    assert all(len(v) == 0 for v in cols.values())


def test_empty_text_is_an_error():
    with pytest.raises(ValueError, match="empty"):
        parse_fog_csv_text("")


def test_row_with_wrong_number_of_cells_names_the_line():
    text = "Time,AccV\n0,1.0\n1\n"
    with pytest.raises(ValueError, match="line 3.*2"):
        parse_fog_csv_text(text)


def test_mixed_column_is_an_error_not_a_silent_guess():
    text = "Time,Valid\n0,true\n1,maybe\n"
    with pytest.raises(ValueError, match="Valid"):
        parse_fog_csv_text(text)


def test_read_fog_csv_reads_a_file(tmp_path):
    path = tmp_path / "003f117e14.csv"
    path.write_text(TDCS, encoding="utf-8")
    cols = read_fog_csv(path)
    assert cols["AccV"].tolist() == [-9.5, -9.6]


def test_subject_map_links_file_id_to_subject():
    assert parse_subject_map_text(META) == {"001a4fd185": "ebb8b5", "003f117e14": "13abfd"}


def test_subject_map_needs_id_and_subject_columns():
    with pytest.raises(ValueError, match="Subject"):
        parse_subject_map_text("Id,Visit\nabc,1\n")


def test_subject_map_refuses_one_id_with_two_subjects():
    text = "Id,Subject\nabc,s1\nabc,s2\n"
    with pytest.raises(ValueError, match="abc"):
        parse_subject_map_text(text)


def test_read_subject_map_reads_a_file(tmp_path):
    path = tmp_path / "tdcsfog_metadata.csv"
    path.write_text(META, encoding="utf-8")
    assert read_subject_map(path)["003f117e14"] == "13abfd"


def test_subject_map_ignores_empty_cells_in_other_columns():
    text = "Id,Subject,Visit\nabc,s1,\n"
    assert parse_subject_map_text(text) == {"abc": "s1"}


def test_subject_map_accepts_a_repeated_identical_row():
    assert parse_subject_map_text("Id,Subject\nabc,s1\nabc,s1\n") == {"abc": "s1"}
