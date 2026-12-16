# AI-DRAFT: written by Claude Code, not reviewed by the team yet.
"""Build the sound track: voice + synthesised effects + light music.

    python sfx.py [sneaky|dark]   build/voice.wav + build/cues.json -> build/mix.wav

Everything except the voice is generated here from sines and noise, so no
third-party samples are involved. Cues come from render.mjs (any mode writes them).
"""

import json
import sys
from pathlib import Path

import numpy as np
import soundfile as sf
from scipy.signal import butter, fftconvolve, resample_poly, sosfilt

SR = 48000
BUILD = Path(__file__).resolve().parent.parent / "build"
RNG = np.random.default_rng(7)


# ---- small synth toolbox ----


def t_(d):
    return np.arange(int(d * SR)) / SR


def noise(d):
    return RNG.uniform(-1, 1, int(d * SR))


def env(d, attack=0.004, decay=6.0):
    """Fast attack, exponential decay that reaches about exp(-decay) at the end."""
    t = t_(d)
    return (
        np.minimum(1, t / attack)
        * np.exp(-decay * t / d)
        * np.minimum(1, (d - t) / 0.006)
    )


def hump(d, peak=0.5):
    """Smooth swell with the maximum at `peak` (0..1)."""
    x = t_(d) / d
    return np.where(
        x < peak,
        np.sin(np.pi / 2 * x / peak),
        np.cos(np.pi / 2 * (x - peak) / (1 - peak)),
    )


def sweep(f0, f1, d, shape="sine", curve=1.0):
    x = (t_(d) / d) ** curve
    phase = 2 * np.pi * np.cumsum(f0 * (f1 / f0) ** x) / SR
    if shape == "tri":
        return 2 / np.pi * np.arcsin(np.sin(phase))
    if shape == "square":
        return np.tanh(4 * np.sin(phase)) * 0.7
    return np.sin(phase)


def band(x, lo, hi, order=2):
    lo, hi = max(lo, 20), min(hi, SR / 2 - 100)
    return sosfilt(butter(order, [lo, hi], "band", fs=SR, output="sos"), x)


def low(x, hz, order=2):
    return sosfilt(butter(order, hz, "low", fs=SR, output="sos"), x)


def moving_band(d, f0, f1, width=0.5, steps=24):
    """Noise whose band glides from f0 to f1: the core of every whoosh."""
    n = int(d * SR)
    src, out = noise(d), np.zeros(n)
    x = np.linspace(0, 1, n)
    for i in range(steps):
        c = (i + 0.5) / steps
        w = np.clip(1 - np.abs(x - c) * steps, 0, 1)
        if i == 0:
            w = np.where(x < c, 1, w)
        if i == steps - 1:
            w = np.where(x > c, 1, w)
        f = f0 * (f1 / f0) ** c
        out += w * band(src, f * (1 - width / 2), f * (1 + width / 2))
    return out / (np.abs(out).max() + 1e-9)


def at(parts, d):
    """Mix [(start, signal)] into one clip of d seconds."""
    out = np.zeros(int(d * SR))
    for start, x in parts:
        i = int(start * SR)
        x = x[: len(out) - i]
        out[i : i + len(x)] += x
    return out


def bell(f, d=0.7, decay=6.0):
    t = t_(d)
    return env(d, 0.002, decay) * (
        np.sin(2 * np.pi * f * t)
        + 0.4 * np.sin(2 * np.pi * 2.76 * f * t) * np.exp(-8 * t)
        + 0.2 * np.sin(2 * np.pi * 5.4 * f * t) * np.exp(-16 * t)
    )


def pluck(f, d=0.35):
    t = t_(d)
    return env(d, 0.003, 7) * sum(
        np.sin(2 * np.pi * f * k * t) / k**1.6 for k in (1, 2, 3, 4)
    )


# ---- effects, peak around 1 before their gain ----


def cut():
    return moving_band(0.24, 500, 4200, 0.8) * hump(0.24, 0.45)


def step():
    return at(
        [
            (0, env(0.09, 0.002, 7) * sweep(150, 70, 0.09)),
            (0, 0.35 * env(0.05, 0.001, 7) * band(noise(0.05), 900, 3000)),
        ],
        0.1,
    )


def snow():
    grains = [
        (RNG.uniform(0, 0.13), env(0.02, 0.001, 5) * band(noise(0.02), 1800, 6500))
        for _ in range(26)
    ]
    return at(grains, 0.17)


def tick():
    return env(0.03, 0.001, 6) * np.sin(2 * np.pi * 2300 * t_(0.03))


def tock():
    return env(0.07, 0.001, 8) * (
        np.sin(2 * np.pi * 900 * t_(0.07)) + 0.5 * np.sin(2 * np.pi * 1420 * t_(0.07))
    )


def boing():
    t = t_(0.55)
    f = 190 * (1 + 0.5 * np.exp(-5 * t) * np.sin(2 * np.pi * 13 * t)) * (1 + 0.6 * t)
    return env(0.55, 0.004, 4) * np.tanh(1.8 * np.sin(2 * np.pi * np.cumsum(f) / SR))


def rattle():
    return at(
        [(i * 0.055, 0.8 * bell(2400 + 500 * (i % 3), 0.12, 7)) for i in range(6)], 0.45
    )


def slide():
    return sweep(1150, 260, 0.5, "tri", 0.8) * hump(0.5, 0.2)


def riser():
    return (
        moving_band(0.85, 300, 5200, 0.7) * 0.7 + 0.4 * sweep(120, 620, 0.85, "tri")
    ) * (t_(0.85) / 0.85) ** 1.6


def pop():
    return env(0.09, 0.002, 5) * sweep(320, 1150, 0.09)


def paper():
    x = moving_band(0.38, 2200, 6000, 1.0) * hump(0.38, 0.6)
    return x * (0.55 + 0.45 * np.sign(np.sin(2 * np.pi * 62 * t_(0.38) ** 1.2)))


def snag():
    return at(
        [
            (0, env(0.16, 0.001, 6) * sweep(700, 160, 0.16, "square")),
            (0, 0.5 * env(0.06, 0.001, 5) * band(noise(0.06), 600, 5000)),
        ],
        0.2,
    )


def fall():
    return sweep(1500, 240, 0.42, "sine", 1.1) * hump(0.42, 0.3)


def slip():
    return sweep(500, 2300, 0.34, "sine", 0.7) * hump(0.34, 0.5)


def thud():
    return np.tanh(
        1.7
        * at(
            [
                (0, env(0.42, 0.002, 7) * sweep(170, 42, 0.42, curve=0.5)),
                (0, 0.6 * env(0.1, 0.001, 6) * band(noise(0.1), 200, 1800)),
            ],
            0.45,
        )
    )


def boom():
    return np.tanh(
        1.6
        * at(
            [
                (0, env(1.0, 0.003, 6) * sweep(115, 34, 1.0, curve=0.5)),
                (0, 0.35 * env(0.5, 0.002, 6) * low(noise(0.5), 900)),
            ],
            1.0,
        )
    )


def blip():
    return env(0.1, 0.003, 4) * np.sin(2 * np.pi * 1250 * t_(0.1))


def flat():
    return 0.8 * hump(0.5, 0.1) * np.sin(2 * np.pi * 520 * t_(0.5))


def beep():
    t = t_(0.12)
    gate = np.minimum(1, np.minimum(t / 0.004, (0.12 - t) / 0.012))
    return gate * (np.sin(2 * np.pi * 2700 * t) + 0.25 * np.sin(2 * np.pi * 5400 * t))


def steam():
    return band(noise(0.55), 2600, 9000) * hump(0.55, 0.25) + 0.3 * hump(
        0.55, 0.3
    ) * sweep(1500, 2500, 0.55)


def click():
    return at(
        [
            (0, env(0.035, 0.001, 6) * band(noise(0.035), 1200, 5000)),
            (0, env(0.06, 0.001, 6) * sweep(380, 190, 0.06)),
            (0.07, 0.5 * env(0.03, 0.001, 6) * band(noise(0.03), 1800, 6000)),
        ],
        0.12,
    )


def chord(notes, gap, d=0.7):
    return at(
        [(i * gap, bell(f, d)) for i, f in enumerate(notes)], d + gap * len(notes)
    )


def sip():
    return (
        moving_band(0.4, 900, 3200, 0.5)
        * hump(0.4, 0.7)
        * (0.6 + 0.4 * np.sin(2 * np.pi * 34 * t_(0.4)))
    )


def birds():
    parts = []
    for k in range(5):
        f = RNG.uniform(2900, 3900)
        parts.append(
            (0.17 * k + RNG.uniform(0, 0.05), hump(0.08) * sweep(f, f * 1.3, 0.08))
        )
    return at(parts, 1.1)


def vibro():
    t = t_(0.42)
    gate = np.minimum(1, np.minimum(t / 0.02, (0.42 - t) / 0.03))
    return (
        gate
        * np.tanh(2.5 * np.sin(2 * np.pi * 155 * t))
        * (0.7 + 0.3 * np.sin(140 * t))
    )


def shine():
    return at(
        [(i * 0.045, 0.6 * bell(1800 * 2 ** (i / 4), 0.45)) for i in range(6)], 0.8
    )


def wind():
    return moving_band(1.5, 380, 800, 0.6) * hump(1.5, 0.5)


def power():
    return (
        np.tanh(2 * sweep(70, 520, 0.6, "tri", 1.4))
        * (t_(0.6) / 0.6) ** 0.7
        * hump(0.6, 0.85)
    )


def open_():
    return at(
        [(0, click()), (0.08, 0.7 * moving_band(0.3, 600, 2600, 0.6) * hump(0.3, 0.3))],
        0.42,
    )


def send():
    return 0.7 * moving_band(0.45, 700, 5200, 0.5) * hump(0.45, 0.6) + 0.5 * hump(
        0.45, 0.6
    ) * sweep(420, 1700, 0.45)


def space():
    t = t_(1.2)
    return (
        hump(1.2, 0.35)
        * sum(
            np.sin(2 * np.pi * f * t + np.sin(2 * np.pi * 5 * t))
            for f in (220, 277.2, 330, 440)
        )
        / 3
    )


def ring():
    t = t_(0.8)
    gate = (np.sin(2 * np.pi * 20 * t) > -0.2) * np.minimum(1, (0.8 - t) / 0.03)
    return low(
        gate * (np.sin(2 * np.pi * 1050 * t) + np.sin(2 * np.pi * 1320 * t)) / 1.6, 5000
    )


def car():
    t = t_(1.3)
    f = 62 + 70 * t / 1.3 + 4 * np.sin(2 * np.pi * 8 * t)
    ph = 2 * np.pi * np.cumsum(f) / SR
    eng = low(
        np.tanh(3 * (np.sin(ph) + 0.6 * np.sin(2 * ph) + 0.4 * np.sin(3 * ph))), 1400
    )
    return hump(1.3, 0.55) * (eng + 0.3 * band(noise(1.3), 300, 1500))


def honk():
    t = t_(0.13)
    gate = np.minimum(1, np.minimum(t / 0.006, (0.13 - t) / 0.02))
    h = gate * np.tanh(2 * (np.sin(2 * np.pi * 415 * t) + np.sin(2 * np.pi * 523 * t)))
    return low(at([(0, h), (0.18, h)], 0.33), 3500)


def squelch():
    t = t_(0.3)
    f = 260 + 240 * np.sin(2 * np.pi * 9 * t) * np.exp(-4 * t)
    body = np.sin(2 * np.pi * np.cumsum(f) / SR)
    return env(0.3, 0.004, 4) * (body + 0.6 * band(noise(0.3), 300, 1500))


def stretch():
    t = t_(0.6)
    f = 240 + 260 * (t / 0.6) + 25 * np.sin(2 * np.pi * 26 * t)
    return hump(0.6, 0.7) * np.tanh(2 * np.sin(2 * np.pi * np.cumsum(f) / SR)) * 0.8


def swipe():
    return moving_band(0.22, 1400, 5200, 0.6) * hump(0.22, 0.4)


def tools():
    return at(
        [
            (i * 0.085, 0.8 * env(0.06, 0.001, 5) * band(noise(0.06), 900, 3600))
            for i in range(5)
        ]
        + [(0.45, 0.4 * bell(2100, 0.3))],
        0.75,
    )


# name -> (maker, gain in dB relative to the voice peak, reverb send)
FX = {
    "cut": (cut, -21, 0),
    "step": (step, -14, 0.1),
    "snow": (snow, -15, 0),
    "tick": (tick, -18, 0.1),
    "tock": (tock, -16, 0.15),
    "boing": (boing, -15, 0.1),
    "rattle": (rattle, -20, 0.1),
    "slide": (slide, -19, 0.1),
    "riser": (riser, -15, 0.1),
    "pop": (pop, -13, 0.1),
    "paper": (paper, -14, 0.1),
    "snag": (snag, -13, 0.1),
    "fall": (fall, -15, 0.15),
    "slip": (slip, -14, 0.15),
    "thud": (thud, -5, 0.2),
    "thud2": (thud, -10, 0.2),
    "boom": (boom, -7, 0.25),
    "blip": (blip, -18, 0.2),
    "flat": (flat, -20, 0.1),
    "beep": (beep, -19, 0.05),
    "steam": (steam, -16, 0),
    "click": (click, -8, 0.05),
    "ok": (lambda: chord([784, 1047, 1319], 0.07), -13, 0.25),
    "sip": (sip, -17, 0),
    "ding": (lambda: chord([1319, 1760], 0.11), -13, 0.2),
    "ding2": (lambda: chord([988, 1319], 0.09), -15, 0.2),
    "birds": (birds, -22, 0.3),
    "vibro": (vibro, -14, 0),
    "shine": (shine, -19, 0.3),
    "wind": (wind, -17, 0.1),
    "power": (power, -15, 0.1),
    "open": (open_, -12, 0.1),
    "send": (send, -13, 0.15),
    "space": (space, -19, 0.5),
    "ring": (ring, -19, 0.1),
    "drop": (lambda: sweep(1700, 330, 0.28, curve=1.2) * hump(0.28, 0.3), -15, 0.1),
    "car": (car, -14, 0),
    "honk": (honk, -14, 0.15),
    "squelch": (squelch, -12, 0),
    "stretch": (stretch, -18, 0),
    "strain": (stretch, -20, 0),
    "calm": (lambda: chord([523, 659, 784], 0.12, 0.9), -17, 0.35),
    "swipe": (swipe, -15, 0),
    "tools": (tools, -15, 0.1),
}


# ---- music ----


def midi(n):
    return 440 * 2 ** ((n - 69) / 12)


def curve(points, n):
    """Gain automation: [(seconds, gain)] joined by straight lines."""
    ts, gs = zip(*points, strict=True)
    return np.interp(np.arange(n) / SR, ts, gs)


def drone(notes, n, cutoff, rate=0.11):
    """Low detuned saws with slow beating."""
    t = np.arange(n) / SR
    out = np.zeros(n)
    for i, note in enumerate(notes):
        for cents in (-7, 6):
            f = midi(note + cents / 100)
            saw = sum(np.sin(2 * np.pi * f * k * t + i) / k for k in range(1, 9))
            out += saw * (
                0.75 + 0.25 * np.sin(2 * np.pi * rate * (1 + 0.3 * i) * t + i)
            )
    return low(out, cutoff) / len(notes)


def heart():
    beat = env(0.2, 0.004, 6) * sweep(82, 40, 0.2)
    return at([(0, beat), (0.2, 0.65 * beat)], 0.45)


def music(dur, at_line, mood="sneaky"):
    """Score that follows the story. at_line: line id -> (start, end) in seconds.

    sneaky: tiptoe bass and plucks in the calm scenes; dark: only the drone there.
    Both go silent just before each fall and turn dark while nobody answers.
    """
    n = int(dur * SR)
    out = np.zeros(n)
    fall1, fall2 = at_line["a2"][0], at_line["b2"][0]
    cancel, tue = at_line["a6"][1], at_line["b1"][0]
    act, safe = at_line["b5"][0], at_line["b8"][0]
    wed, end = at_line["c1"][0], at_line["e1"][0]

    def add(t, x, g):
        i = int(t * SR)
        if 0 <= i < n:
            x = x[: n - i]
            out[i : i + len(x)] += g * x

    calm = 0.5 if mood == "sneaky" else 1.0
    bed = curve(
        [
            (0, 1.2),
            (3, calm),
            (fall1 - 0.35, calm),
            (fall1 - 0.15, 0),
            (fall1 + 0.5, 0),
            (fall1 + 1.5, 1.3),
            (cancel - 0.6, 1.3),
            (cancel, 0.3 * calm),
            (tue + 2, calm),
            (fall2 - 0.6, 1.2),
            (fall2 - 0.4, 0),
            (fall2 + 0.6, 0),
            (fall2 + 1.6, 1.5),
            (act, 1.9),
            (safe, 1.0),
            (safe + 2, 0.4 * calm),
            (wed + 2, calm),
            (end - 1.5, 0.8),
            (end + 1, 0),
            (dur, 0),
        ],
        n,
    )
    air = low(noise(dur)[:n], 320) * 0.5
    out += (
        bed
        * (drone([38, 45, 50], n, 260) + 0.28 * drone([51, 57], n, 520, 0.17) + air)
        * 0.5
    )

    # Nobody answers: a heart that speeds up and a thin high cluster that grows.
    t, gap = fall2 + 1.3, 0.95
    while t < act - 0.2:
        add(t, heart(), 1.5)
        t += gap
        gap = max(0.48, gap * 0.9)
    span = act - fall2 - 1.3
    tt = t_(span)
    cluster = sum(np.sin(2 * np.pi * midi(k) * tt) for k in (74, 75, 81)) / 3
    cluster = cluster * (0.65 + 0.35 * np.sin(2 * np.pi * 9 * tt)) * (tt / span) ** 1.5
    add(fall2 + 1.3, cluster, 0.3)

    # The belt acts: driving low eighths.
    step_s, k = 60 / 132 / 2, 0
    while act + k * step_s < safe:
        note = [38, 38, 50, 38, 41, 38, 45, 43][k % 8]
        add(act + k * step_s, pluck(midi(note), 0.3), 1.15 if k % 4 == 0 else 0.75)
        if k % 4 == 0:
            add(act + k * step_s, env(0.18, 0.002, 6) * sweep(120, 46, 0.18), 0.8)
        k += 1

    # Calm scenes.
    beat = 60 / 104
    snap = env(0.05, 0.001, 6) * band(noise(0.05), 1500, 4200)
    tiptoe = [
        (0, 50),
        (1, 53),
        (1.5, 52),
        (2, 51),
        (3, 50),
        (4, 45),
        (5, 48),
        (5.5, 47),
        (6, 46),
        (7, 45),
    ]
    for lo, hi in [
        (0.4, fall1 - 0.3),
        (cancel, tue),
        (tue + 0.5, fall2 - 0.6),
        (safe + 0.4, end - 0.2),
    ]:
        bar = 0
        while lo + bar * 8 * beat < hi:
            t0 = lo + bar * 8 * beat
            for when, note in (
                tiptoe if mood == "sneaky" else [(0, 74), (2.5, 77), (5, 75)]
            ):
                if t0 + when * beat < hi:
                    if mood == "sneaky":
                        add(t0 + when * beat, pluck(midi(note), 0.28), 1.0)
                        if when in (1.5, 5.5):
                            add(t0 + when * beat, pluck(midi(note + 24), 0.2), 0.22)
                    else:
                        add(t0 + when * beat, bell(midi(note), 1.4, 5), 0.16)
            if mood == "sneaky":
                for when in (1, 3, 5, 7):
                    if t0 + when * beat < hi:
                        add(t0 + when * beat, snap, 0.22)
            bar += 1

    # Ending: the same D, but major and warm.
    tail = dur - end
    if tail > 0:
        warm = drone([38, 50, 54, 57, 62], int(tail * SR), 900, 0.2)
        out[n - len(warm) :] += warm * 0.5 * np.clip(t_(tail)[: len(warm)] / 1.2, 0, 1)
        for i in range(int(tail / beat)):
            add(end + i * beat, bell(midi([74, 78, 81, 78][i % 4]), 1.1), 0.13)
    return out


# ---- mix ----


def db(x):
    return 10 ** (x / 20)


def follow(x, attack=0.02, release=0.35):
    """Envelope of the voice, for ducking."""
    step_n = SR // 200
    lvl = np.array([np.abs(x[i : i + step_n]).max() for i in range(0, len(x), step_n)])
    out, y = np.zeros_like(lvl), 0.0
    ka, kr = np.exp(-1 / (200 * attack)), np.exp(-1 / (200 * release))
    for i, v in enumerate(lvl):
        k = ka if v > y else kr
        y = k * y + (1 - k) * v
        out[i] = y
    return np.interp(np.arange(len(x)), np.arange(len(out)) * step_n, out)


def main():
    cues = json.loads((BUILD / "cues.json").read_text(encoding="utf-8"))
    timeline = json.loads((BUILD / "timeline.json").read_text(encoding="utf-8"))
    voice, sr = sf.read(BUILD / "voice.wav")
    if sr != SR:
        voice = resample_poly(voice, SR, sr)
    n = int(cues["duration"] * SR)
    voice = np.pad(voice, (0, max(0, n - len(voice))))[:n]
    voice = voice / np.abs(voice).max()

    dry, wet = np.zeros((n, 2)), np.zeros(n)
    cache = {}
    for i, (name, when) in enumerate(cues["cues"]):
        if name not in FX:
            raise SystemExit(f"no sound for cue {name!r}")
        make, gain, send_lvl = FX[name]
        if name not in cache:
            x = make()
            cache[name] = x / np.abs(x).max()
        x = cache[name] * db(gain)
        a = int(max(0, when) * SR)
        x = x[: n - a]
        pan = (
            0.0 if name in ("thud", "boom", "click", "beep", "ok") else 0.3 * (-1) ** i
        )
        dry[a : a + len(x), 0] += x * np.sqrt((1 - pan) / 2) * np.sqrt(2)
        dry[a : a + len(x), 1] += x * np.sqrt((1 + pan) / 2) * np.sqrt(2)
        wet[a : a + len(x)] += x * send_lvl

    room = np.stack(
        [
            low(noise(0.7), 5000) * np.exp(-9 * t_(0.7)) * (t_(0.7) > 0.012)
            for _ in range(2)
        ],
        1,
    )
    room /= np.sqrt((room**2).sum(0))
    fx = dry + np.stack([fftconvolve(wet, room[:, c])[:n] for c in range(2)], 1)

    mood = sys.argv[1] if len(sys.argv) > 1 else "sneaky"
    spans = {x["id"]: (x["start"], x["end"]) for x in timeline["lines"]}
    tune = music(cues["duration"], spans, mood)
    tune = np.tanh(tune / np.sqrt((tune**2).mean()) * 0.5) * 2
    voiced = np.abs(voice) > 0.02
    voice_rms = np.sqrt((voice[voiced] ** 2).mean())
    duck = follow(voice)
    duck = duck / duck.max()
    tune = tune * voice_rms * db(-13) * (1 - 0.4 * np.clip(duck * 1.6, 0, 1))
    fade = np.clip((cues["duration"] - np.arange(n) / SR) / 1.8, 0, 1)
    fx *= (1 - 0.3 * np.clip(duck * 1.6, 0, 1))[:, None]

    mix = voice[:, None] + fx + (tune * fade)[:, None]
    # Soft limiter; the final loudness is set by ffmpeg loudnorm.
    mix = np.tanh(mix * 0.9) * 0.9
    sf.write(BUILD / "mix.wav", mix, SR, subtype="PCM_24")
    names = sorted({c[0] for c in cues["cues"]})
    print(
        f"{len(cues['cues'])} cues, {len(names)} kinds, {n / SR:.2f} s, peak {np.abs(mix).max():.3f}"
    )


if __name__ == "__main__":
    main()
