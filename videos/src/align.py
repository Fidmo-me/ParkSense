"""AI-DRAFT: refine the estimated word times in build/timeline.json with a speech recogniser.

Usage: python align.py <model download folder>

Also a listening test: prints what was heard, so unclear words can be reworded in narration.json.
"""

import difflib
import json
import re
import sys
from itertools import pairwise
from pathlib import Path

from faster_whisper import WhisperModel

BUILD = Path(__file__).parent.parent / "build"


def norm(w: str) -> str:
    return re.sub(r"[^\w]", "", w.lower().replace("ё", "е")).replace("100", "сто")


def main() -> None:
    model = WhisperModel(
        "small", device="cpu", compute_type="int8", download_root=sys.argv[1]
    )
    segments, _ = model.transcribe(
        str(BUILD / "voice.wav"),
        language="ru",
        word_timestamps=True,
        beam_size=5,
        condition_on_previous_text=False,
    )
    heard = [w for s in segments for w in s.words]
    timeline = json.loads((BUILD / "timeline.json").read_text(encoding="utf-8"))
    words = [(line, w) for line in timeline["lines"] for w in line["words"]]
    matcher = difflib.SequenceMatcher(
        None, [norm(w["w"]) for _, w in words], [norm(h.word) for h in heard], False
    )
    matched = set()
    for tag, i1, i2, j1, j2 in matcher.get_opcodes():
        if tag == "equal" or (tag == "replace" and i2 - i1 == j2 - j1):
            for (line, w), h in zip(words[i1:i2], heard[j1:j2], strict=True):
                if line["start"] - 0.4 < h.start < line["end"] + 0.2:
                    w["a"] = round(max(line["start"], float(h.start)), 3)
                    matched.add(id(w))
        if tag != "equal":
            print(
                "differs:",
                [w["w"] for _, w in words[i1:i2]],
                "->",
                [h.word.strip() for h in heard[j1:j2]],
            )
    for line in timeline["lines"]:
        ws = line["words"]
        ws[0]["a"] = line["start"]
        for p, w in pairwise(ws):  # keep the order even where the two sources disagree
            w["a"] = max(w["a"], p["a"] + 0.06)
            p["b"] = w["a"]
        ws[-1]["b"] = line["end"]
    (BUILD / "timeline.json").write_text(
        json.dumps(timeline, ensure_ascii=False, indent=1), encoding="utf-8"
    )
    print(f"matched {len(matched)} of {len(words)} words")


if __name__ == "__main__":
    main()
