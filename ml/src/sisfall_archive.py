# AI-DRAFT: tooling written by an AI assistant. Review and understand it before use (rule A3.3).
"""Unpack the SisFall archive. File handling only, no data decisions.

The copy the team uses (third-party GitHub release, see ``docs/research/licenses.md``) is a zip
inside a zip: ``SisFall.zip`` holds ``README.md`` and ``SisFall_dataset.zip``. The archive is
untrusted input, so every member path is checked to stay inside the destination folder
(zip slip) before anything is written.
"""

from __future__ import annotations

import hashlib
import io
import re
import zipfile
from pathlib import Path, PurePosixPath

INNER_NAME = "SisFall_dataset.zip"
_TRIAL = re.compile(r"[DF]\d{2}_S[AE]\d{2}_R\d{2}\.txt")
_CHUNK = 1 << 20


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(_CHUNK):
            digest.update(chunk)
    return digest.hexdigest()


def _is_safe(name: str) -> bool:
    p = PurePosixPath(name.replace("\\", "/"))
    return not p.is_absolute() and ".." not in p.parts and ":" not in name


def extract_sisfall(outer_zip: Path, dest: Path) -> int:
    """Extract the nested archive into ``dest``; return the number of trial files written."""
    with zipfile.ZipFile(outer_zip) as outer:
        if INNER_NAME not in outer.namelist():
            raise ValueError(f"{INNER_NAME} not found inside {outer_zip.name}")
        inner_bytes = outer.read(INNER_NAME)

    n_trials = 0
    with zipfile.ZipFile(io.BytesIO(inner_bytes)) as inner:
        members = inner.infolist()
        for info in members:
            if not _is_safe(info.filename):
                raise ValueError(f"unsafe path in archive: {info.filename!r}")
        dest.mkdir(parents=True, exist_ok=True)
        for info in members:
            inner.extract(info, dest)
            if _TRIAL.fullmatch(PurePosixPath(info.filename).name):
                n_trials += 1
    return n_trials
