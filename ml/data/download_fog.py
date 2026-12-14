# AI-DRAFT: download script written by an AI assistant. Review and understand it before use (rule A3.3).
"""Download the Kaggle FoG competition data from its Zenodo copy (CC BY 4.0).

Usage (from ml/):  python data/download_fog.py
Writes data/raw/<file>, verifies the MD5 published in the Zenodo record. Raw data is git-ignored.
Standard library only.
"""

from __future__ import annotations

import hashlib
import json
import sys
import urllib.request
from pathlib import Path

RECORD_ID = "10959560"
FILE_KEY = "Competition Dataset.zip"
RAW_DIR = Path(__file__).resolve().parent / "raw"
API_URL = f"https://zenodo.org/api/records/{RECORD_ID}"
CHUNK = 1 << 20


def fetch_expected_md5() -> tuple[int, str]:
    with urllib.request.urlopen(API_URL, timeout=60) as resp:
        record = json.load(resp)
    for entry in record["files"]:
        if entry["key"] == FILE_KEY:
            return int(entry["size"]), entry["checksum"].removeprefix("md5:")
    raise SystemExit(f"{FILE_KEY} not found in Zenodo record {RECORD_ID}")


def download(size: int, dest: Path) -> None:
    url = f"https://zenodo.org/records/{RECORD_ID}/files/{FILE_KEY.replace(' ', '%20')}?download=1"
    part = dest.with_suffix(dest.suffix + ".part")
    done = 0
    with urllib.request.urlopen(url, timeout=60) as resp, part.open("wb") as out:
        while chunk := resp.read(CHUNK):
            out.write(chunk)
            done += len(chunk)
            print(f"\r{done / 1e6:8.1f} / {size / 1e6:.1f} MB", end="", flush=True)
    print()
    part.replace(dest)


def md5_of(path: Path) -> str:
    digest = hashlib.md5()
    with path.open("rb") as f:
        while chunk := f.read(CHUNK):
            digest.update(chunk)
    return digest.hexdigest()


def main() -> int:
    RAW_DIR.mkdir(parents=True, exist_ok=True)
    dest = RAW_DIR / FILE_KEY
    size, expected = fetch_expected_md5()
    if dest.exists() and md5_of(dest) == expected:
        print(f"already present and MD5 matches: {dest}")
        return 0
    download(size, dest)
    actual = md5_of(dest)
    if actual != expected:
        dest.unlink()
        print(f"MD5 mismatch: expected {expected}, got {actual}; file removed", file=sys.stderr)
        return 1
    print(f"ok: {dest} (MD5 {actual})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
