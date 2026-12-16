"""AI-DRAFT: voice the narration with a local Silero model (CC BY-NC) and write the timeline.

Usage: python tts.py <path to v5_5_ru.pt> [speaker]

In narration.json a "+" marks the stressed vowel and "say|cap" splits the spoken form of a word
from the caption. The model gives no word times, so they are estimated: the longest silences of a
line are matched to its punctuation, and words inside a phrase share its time by length.
"""

import json
import re
import sys
from pathlib import Path

import numpy as np
import soundfile as sf
import torch

SR = 48000
HERE = Path(__file__).parent
BUILD = HERE.parent / "build"
TAIL_S = 2.2  # silence for the end card
PUNCT = re.compile(r"[.,:!?]+$")


def envelope(x: np.ndarray, hop: int = 240) -> np.ndarray:
    n = len(x) // hop
    return np.sqrt((x[: n * hop].reshape(n, hop) ** 2).mean(axis=1))


def trim(x: np.ndarray) -> np.ndarray:
    loud = np.flatnonzero(np.abs(x) > 0.012)
    pad = int(0.02 * SR)
    return x[max(0, loud[0] - pad) : loud[-1] + 2 * pad]


def silences(x: np.ndarray) -> list[tuple[float, float]]:
    quiet = envelope(x) < 0.015
    out, start = [], None
    for i, q in enumerate([*quiet, False]):
        if q and start is None:
            start = i
        elif not q and start is not None:
            if i - start >= 8:  # 40 ms
                out.append((start * 0.005, i * 0.005))
            start = None
    return [s for s in out if s[0] > 0.05 and s[1] < len(x) / SR - 0.05]


def word_times(words: list[str], x: np.ndarray) -> list[dict]:
    phrases: list[list[str]] = [[]]
    for w in words:
        phrases[-1].append(w)
        if PUNCT.search(w):
            phrases.append([])
    phrases = [p for p in phrases if p]
    gaps = sorted(silences(x), key=lambda s: s[0] - s[1])[: len(phrases) - 1]
    gaps.sort()
    if len(gaps) < len(phrases) - 1:  # fewer pauses than punctuation: one long phrase
        phrases, gaps = [words], []
    edges = [0.0, *[v for g in gaps for v in g], len(x) / SR]
    out = []
    for i, phrase in enumerate(phrases):
        a, b = edges[2 * i], edges[2 * i + 1]
        weight = [len(re.sub(r"[^\w]", "", w.split("|")[0])) + 1 for w in phrase]
        t = a
        for w, k in zip(phrase, weight, strict=True):
            d = (b - a) * k / sum(weight)
            cap = (w.split("|")[1] if "|" in w else w).replace("+", "")
            out.append({"w": cap, "a": round(t, 3), "b": round(t + d, 3)})
            t += d
    return out


def main() -> None:
    speaker = sys.argv[2] if len(sys.argv) > 2 else "aidar"
    torch.set_num_threads(6)
    model = torch.package.PackageImporter(sys.argv[1]).load_pickle(
        "tts_models", "model"
    )
    model.to(torch.device("cpu"))
    lines = json.loads((HERE / "narration.json").read_text(encoding="utf-8"))
    t, parts, timeline = 0.0, [], []
    for line in lines:
        # "100 раз" -> say "сто"; trailing punctuation stays with the caption side when split
        words = line["say"].split()
        spoken = " ".join(
            w.split("|")[0] + ("".join(PUNCT.findall(w)) if "|" in w else "")
            for w in words
        )
        ssml = f'<speak><prosody rate="fast" pitch="high">{spoken}</prosody></speak>'
        x = trim(
            model.apply_tts(ssml_text=ssml, speaker=speaker, sample_rate=SR).numpy()
        )
        x = x / np.sqrt((x[np.abs(x) > 0.02] ** 2).mean()) * 0.16
        x = np.tanh(x * 1.3) / 1.3  # soft limiting of peaks
        t += line["gap"]
        ws = word_times(words, x)
        timeline.append(
            {
                "id": line["id"],
                "start": round(t, 3),
                "end": round(t + len(x) / SR, 3),
                "words": [
                    {"w": w["w"], "a": round(t + w["a"], 3), "b": round(t + w["b"], 3)}
                    for w in ws
                ],
            }
        )
        parts.append((int(t * SR), x))
        t += len(x) / SR
    voice = np.zeros(int((t + TAIL_S) * SR), dtype=np.float32)
    for i, x in parts:
        voice[i : i + len(x)] += x
    BUILD.mkdir(exist_ok=True)
    sf.write(BUILD / "voice.wav", voice, SR)
    out = {"duration": round(len(voice) / SR, 3), "lines": timeline}
    (BUILD / "timeline.json").write_text(
        json.dumps(out, ensure_ascii=False, indent=1), encoding="utf-8"
    )
    for x in timeline:
        print(
            x["id"],
            x["start"],
            x["end"],
            " ".join(f"{w['w']}@{w['a']:.1f}" for w in x["words"]),
        )
    print("duration", out["duration"])


if __name__ == "__main__":
    main()
