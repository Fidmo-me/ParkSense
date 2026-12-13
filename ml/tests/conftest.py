# AI-DRAFT: scaffold written by an AI assistant. Review and understand it before use (rule A3.3).
"""Make ``ml/src`` importable as top-level modules (preprocess, windowing, loso, export)."""

import sys
from pathlib import Path

SRC = Path(__file__).resolve().parents[1] / "src"
if str(SRC) not in sys.path:
    sys.path.insert(0, str(SRC))
