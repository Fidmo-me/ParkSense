# AI-DRAFT: tooling written by an AI assistant. Review and understand it before use (rule A3.3).
"""Unpack a manually downloaded SisFall archive into ml/data/raw/sisfall/.

Usage (from ml/):  python data/prepare_sisfall.py PATH/TO/SisFall.zip

SisFall has no official download API (the authors' page is gone, see docs/research/licenses.md),
so the team downloads the zip by hand from the third-party release cited there. This script
prints the SHA-256 of the archive (record it in the devlog so everyone works on the same bytes),
unpacks it and counts trial files. Raw data is git-ignored. Standard library only.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "src"))

from sisfall_archive import extract_sisfall, sha256_of

DEST = Path(__file__).resolve().parent / "raw" / "sisfall"


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    archive = Path(argv[1])
    if not archive.is_file():
        print(f"not a file: {archive}", file=sys.stderr)
        return 2
    print(f"SHA-256 of {archive.name}: {sha256_of(archive)}")
    n_trials = extract_sisfall(archive, DEST)
    print(f"unpacked to {DEST}: {n_trials} trial files")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
