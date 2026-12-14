# AI-DRAFT: tests written by an AI assistant. Review before relying on them (rule A3.3).
"""Tests for unpacking the SisFall archive (nested zip, untrusted input)."""

from __future__ import annotations

import io
import zipfile
from pathlib import Path

import pytest

from sisfall_archive import extract_sisfall, sha256_of


def _zip_bytes(files: dict[str, bytes]) -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        for name, data in files.items():
            z.writestr(name, data)
    return buf.getvalue()


def _outer(tmp_path: Path, inner_files: dict[str, bytes]) -> Path:
    outer = tmp_path / "SisFall.zip"
    outer.write_bytes(
        _zip_bytes({"README.md": b"third party", "SisFall_dataset.zip": _zip_bytes(inner_files)})
    )
    return outer


def test_extracts_nested_archive_and_returns_trial_count(tmp_path: Path) -> None:
    outer = _outer(
        tmp_path,
        {
            "SisFall_dataset/SA01/D01_SA01_R01.txt": b"1,2,3,4,5,6,7,8,9;\r\n",
            "SisFall_dataset/SA01/F01_SA01_R01.txt": b"1,2,3,4,5,6,7,8,9;\r\n",
            "SisFall_dataset/Readme.txt": b"authors readme",
        },
    )
    dest = tmp_path / "out"

    n_trials = extract_sisfall(outer, dest)

    assert n_trials == 2
    assert (dest / "SisFall_dataset" / "SA01" / "D01_SA01_R01.txt").exists()
    assert (dest / "SisFall_dataset" / "Readme.txt").read_bytes() == b"authors readme"


def test_rejects_path_traversal_in_inner_archive(tmp_path: Path) -> None:
    outer = _outer(tmp_path, {"../evil.txt": b"x"})
    dest = tmp_path / "out"

    with pytest.raises(ValueError, match="unsafe path"):
        extract_sisfall(outer, dest)

    assert not (tmp_path / "evil.txt").exists()


def test_rejects_outer_archive_without_inner_zip(tmp_path: Path) -> None:
    outer = tmp_path / "SisFall.zip"
    outer.write_bytes(_zip_bytes({"README.md": b"only readme"}))

    with pytest.raises(ValueError, match="SisFall_dataset.zip"):
        extract_sisfall(outer, tmp_path / "out")


def test_sha256_of_known_content(tmp_path: Path) -> None:
    f = tmp_path / "a.bin"
    f.write_bytes(b"abc")

    assert sha256_of(f) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
