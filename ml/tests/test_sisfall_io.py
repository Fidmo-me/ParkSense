# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Tests for sisfall_io.py. All sample data here is SYNTHETIC but copies the real file layout.

Real layout, checked against files of the SisFall archive on 2026-12-14: nine integer columns
separated by commas, each row ends with ';', rows end with CRLF, values are right-aligned with
leading spaces (for example ``'  17,-179, -99, -18,-504,-352,  76,-697,-279;'``).
"""

import numpy as np
import pytest

from sisfall_io import TrialInfo, parse_trial_name, parse_trial_text, read_trial

ROW_A = "  17,-179, -99, -18,-504,-352,  76,-697,-279;"
ROW_B = "  15,-174,  90,  53, 568,-306,  48,-675,-254;"


def test_parse_name_adl():
    info = parse_trial_name("D05_SA01_R04.txt")
    assert info == TrialInfo(activity="D05", subject="SA01", trial=4, is_fall=False)


def test_parse_name_fall_by_elderly_subject():
    info = parse_trial_name("F05_SE06_R03.txt")
    assert info == TrialInfo(activity="F05", subject="SE06", trial=3, is_fall=True)


def test_parse_name_ignores_directories():
    info = parse_trial_name("SisFall_dataset/SE06/F15_SE06_R05.txt")
    assert info.activity == "F15"
    assert info.subject == "SE06"
    assert info.trial == 5


@pytest.mark.parametrize(
    "bad",
    [
        "Readme.txt",
        "desktop.ini",
        "D5_SA01_R01.txt",  # activity code needs two digits
        "X01_SA01_R01.txt",  # only D (ADL) and F (fall) exist
        "D01_SX01_R01.txt",  # subject group is SA or SE
        "D01_SA01_R01.csv",
        "D01_SA01.txt",  # trial missing
    ],
)
def test_parse_name_rejects_names_that_are_not_trials(bad):
    with pytest.raises(ValueError, match="trial file name"):
        parse_trial_name(bad)


def test_parse_text_reads_nine_integer_columns():
    out = parse_trial_text(ROW_A + "\r\n" + ROW_B + "\r\n")
    assert out.shape == (2, 9)
    assert out.dtype.kind == "i"
    assert out[0].tolist() == [17, -179, -99, -18, -504, -352, 76, -697, -279]
    assert out[1].tolist() == [15, -174, 90, 53, 568, -306, 48, -675, -254]


def test_parse_text_accepts_lf_and_missing_final_newline():
    out = parse_trial_text(ROW_A + "\n" + ROW_B)
    assert out.shape == (2, 9)


def test_parse_text_skips_blank_lines():
    out = parse_trial_text("\n" + ROW_A + "\r\n\r\n" + ROW_B + "\r\n\r\n")
    assert out.shape == (2, 9)


def test_parse_text_empty_gives_zero_rows():
    out = parse_trial_text("")
    assert out.shape == (0, 9)


def test_parse_text_wrong_column_count_names_the_line():
    text = ROW_A + "\r\n" + "  1,2,3;\r\n"
    with pytest.raises(ValueError, match="line 2.*9"):
        parse_trial_text(text)


def test_parse_text_non_integer_value_names_the_line():
    text = ROW_A + "\r\n" + "  1,2,3,4,5,6,7,8,x;\r\n"
    with pytest.raises(ValueError, match="line 2"):
        parse_trial_text(text)


def test_parse_text_does_not_depend_on_the_semicolon():
    out = parse_trial_text(ROW_A.rstrip(";") + "\n")
    assert out.shape == (1, 9)
    assert out[0, 0] == 17


def test_read_trial_returns_info_and_samples(tmp_path):
    path = tmp_path / "F05_SE06_R03.txt"
    path.write_bytes((ROW_A + "\r\n" + ROW_B + "\r\n").encode("ascii"))
    info, samples = read_trial(path)
    assert info == TrialInfo(activity="F05", subject="SE06", trial=3, is_fall=True)
    assert samples.shape == (2, 9)
    assert np.array_equal(samples, parse_trial_text(ROW_A + "\n" + ROW_B + "\n"))


def test_read_trial_refuses_a_file_that_is_not_a_trial(tmp_path):
    path = tmp_path / "Readme.txt"
    path.write_text("hello", encoding="ascii")
    with pytest.raises(ValueError, match="trial file name"):
        read_trial(path)
