# AI-DRAFT: tooling written by an AI assistant. Review and understand it before use (rule A3.3).
"""Print per-subject counts for the Kaggle FoG training files (tdcsfog and defog).

Usage (from ml/):  python data/inventory_fog.py [PATH/TO/"Competition Dataset"]
Default path: data/raw/competition/Competition Dataset (git-ignored raw data).
Counts only; see src/fog_inventory.py for what is and is not decided here.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "src"))

from fog_inventory import FileSummary, SubjectTotals, summarize_columns, totals_by_subject
from fog_io import read_fog_csv, read_subject_map

DEFAULT_ROOT = Path(__file__).resolve().parent / "raw" / "competition" / "Competition Dataset"
FAMILIES = {"tdcsfog": "tdcsfog_metadata.csv", "defog": "defog_metadata.csv"}


def inventory(root: Path, family: str) -> dict[str, SubjectTotals]:
    subject_map = read_subject_map(root / FAMILIES[family])
    summaries: dict[str, FileSummary] = {}
    for path in sorted((root / "train" / family).glob("*.csv")):
        summaries[path.stem] = summarize_columns(read_fog_csv(path))
    return totals_by_subject(summaries, subject_map)


def print_table(family: str, totals: dict[str, SubjectTotals]) -> None:
    print(f"\n== {family}: {len(totals)} subjects, {sum(t.n_files for t in totals.values())} files")
    print(f"{'subject':<10}{'files':>6}{'rows':>10}{'any-class rows':>16}{'valid & any':>13}")
    for subject, t in sorted(totals.items()):
        valid = "-" if t.any_valid_rows is None else str(t.any_valid_rows)
        print(f"{subject:<10}{t.n_files:>6}{t.n_rows:>10}{t.any_rows:>16}{valid:>13}")
    without = sorted(s for s, t in totals.items() if t.any_rows == 0)
    print(f"subjects with no annotated rows in any file: {len(without)} {without}")


def main(argv: list[str]) -> int:
    root = Path(argv[1]) if len(argv) > 1 else DEFAULT_ROOT
    if not root.is_dir():
        print(f"not a folder: {root}", file=sys.stderr)
        return 2
    for family in FAMILIES:
        print_table(family, inventory(root, family))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
