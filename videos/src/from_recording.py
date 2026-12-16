"""AI-DRAFT: use a ready voice recording (e.g. from ElevenLabs) instead of tts.py and align.py.

Usage: python from_recording.py <recording> <faster-whisper model folder>

Finds every word of narration.json in the recording and writes build/voice.wav and
build/timeline.json. Anything after the last word of the narration is cut off.
"""

import difflib
import json
import re
import subprocess
import sys
from itertools import pairwise
from pathlib import Path

import numpy as np
import soundfile as sf
from faster_whisper import WhisperModel

SR = 48000
HERE = Path(__file__).parent
BUILD = HERE.parent / "build"
TAIL_S = 2.8  # silence for the end card
HOP = 240  # 5 ms
DIGITS = {"100": "сто", "30": "тридцать", "20": "двадцать", "10": "десять"}


def norm(w: str) -> str:
    w = re.sub(r"[^\w]", "", w.lower().replace("ё", "е"))
    return DIGITS.get(w, w)


def pauses(x: np.ndarray, shortest: float = 0.15) -> list[tuple[float, float]]:
    n = len(x) // HOP
    quiet = np.sqrt((x[: n * HOP].reshape(n, HOP) ** 2).mean(axis=1)) < 0.012
    edges = np.flatnonzero(np.diff(np.r_[0, quiet.astype(int), 0]))
    spans = edges.reshape(-1, 2) * HOP / SR
    return [(float(a), float(b)) for a, b in spans if b - a >= shortest]


def main() -> None:
    BUILD.mkdir(exist_ok=True)
    wav = BUILD / "voice.wav"
    subprocess.run(
        ["ffmpeg", "-y", "-v", "error", "-i", sys.argv[1]]
        + ["-vn", "-ac", "1", "-ar", str(SR), str(wav)],
        check=True,
    )
    x, _ = sf.read(wav)
    x = np.pad(x, (0, SR // 2))  # so that the last word always ends with a pause
    model = WhisperModel(
        "small", device="cpu", compute_type="int8", download_root=sys.argv[2]
    )
    segments, _ = model.transcribe(
        str(wav),
        language="ru",
        word_timestamps=True,
        beam_size=5,
        condition_on_previous_text=False,
    )
    heard = [w for s in segments for w in s.words]

    lines = json.loads((HERE / "narration.json").read_text(encoding="utf-8"))
    words = []
    for line in lines:
        for i, w in enumerate(line["say"].split()):
            cap = w.split("|")[-1].replace("+", "")
            words.append({"id": line["id"], "first": i == 0, "w": cap})
    matcher = difflib.SequenceMatcher(
        None, [norm(w["w"]) for w in words], [norm(h.word) for h in heard], False
    )
    for tag, i1, i2, j1, j2 in matcher.get_opcodes():
        if tag == "equal" or (tag == "replace" and i2 - i1 == j2 - j1):
            for w, h in zip(words[i1:i2], heard[j1:j2], strict=True):
                w["a"], w["b"] = float(h.start), float(h.end)
        if tag != "equal":
            print("differs:", words[i1:i2], "->", [h.word for h in heard[j1:j2]])
    missing = [w["w"] for w in words if "a" not in w]
    if missing:
        raise SystemExit(f"not found in the recording: {missing}")

    # The recogniser is vague around pauses, so phrase edges come from the sound itself.
    quiet = pauses(x)
    for p, w in pairwise(words):
        p["b"] = w["a"]
        if w["first"] or re.search(r"[.,:!?]$", p["w"]):
            near = min(quiet, key=lambda q: abs(q[1] - w["a"]))
            if abs(near[1] - w["a"]) < 0.7 and near[0] > p["a"]:
                p["b"], w["a"] = near
            else:
                print("no pause before:", w)
    last = words[-1]
    last["b"] = next(q[0] for q in quiet if q[0] > last["a"] + 0.3)
    for p, w in pairwise(words):
        if not p["a"] < p["b"] <= w["a"]:
            raise SystemExit(f"words out of order: {p} {w}")

    cut = int((last["b"] + 0.08) * SR)
    print(f"cut off: {len(x) / SR - cut / SR:.1f} s after the last word")
    x = x[:cut]
    x[-int(0.06 * SR) :] *= np.linspace(1, 0, int(0.06 * SR))
    x = x / np.sqrt((x[np.abs(x) > 0.02] ** 2).mean()) * 0.16
    x = np.tanh(x * 1.3) / 1.3  # same level and soft limiting as tts.py
    x = np.pad(x, (0, int(TAIL_S * SR)))
    sf.write(wav, x, SR)

    out = []
    for line in lines:
        ws = [w for w in words if w["id"] == line["id"]]
        out.append(
            {
                "id": line["id"],
                "start": round(ws[0]["a"], 3),
                "end": round(ws[-1]["b"], 3),
                "words": [
                    {"w": w["w"], "a": round(w["a"], 3), "b": round(w["b"], 3)}
                    for w in ws
                ],
            }
        )
        print(line["id"], " ".join(f"{w['w']}@{w['a']:.2f}" for w in ws))
    (BUILD / "timeline.json").write_text(
        json.dumps(
            {"duration": round(len(x) / SR, 3), "lines": out},
            ensure_ascii=False,
            indent=1,
        ),
        encoding="utf-8",
    )
    print("duration", round(len(x) / SR, 2))


if __name__ == "__main__":
    main()
