# ParkSense: notes for Claude Code

Student project for the Hardware Control competition: a belt-worn fall / freezing-of-gait
detector (ESP32-S3 + IMU + LTE modem) plus a display-only PWA. The home rehabilitation station
was removed from the project on 2026-12-14 (team decision, see `docs/decisions.md`): do not add
station code or docs back.
Educational prototype, **not a medical device**. Plans: `PLAN.md`, `CODE_PLAN.md` (Russian).
Decisions log: `docs/decisions.md`. Team of three, ~8 h/week each.

## Layout

| Path | What | Language |
|---|---|---|
| `firmware/core` | Hardware-independent logic (alarm, fall incident, BLE packet, modem AT layer, power rules, IMU scaling, windows, PSML reader), `no_std`, host-tested | Rust |
| `firmware/wearable` | Belt module firmware, ESP32-S3, `esp-idf-svc`, **own workspace and `esp` toolchain** | Rust |
| `tools` | Laptop utilities (`verify-model`, `mat-summary`, `latency-summary`, `false-alarm-summary`, `gps-summary`, `battery-summary` and `read-journal` work; datasets are converted in `ml/`, not here) | Rust |
| `ml` | Preprocessing, windowing, LOSO, metrics, model export | Python 3.12 |
| `app` | PWA, zero dependencies, TS stripped by Node at build time | TypeScript |
| `hardware/cad`, `hardware/sculta` | Belt enclosure drafts (OpenSCAD, Sculta) | |
| `videos` | Simulation cartoon and how to make new ones (AI-made, labelled as a simulation) | Python, JS |
| `docs` | BOM, test protocols, research, consent form, devlog (team only), `ai-log/` (AI process logs, disclosure) | |

The root `Cargo.toml` workspace contains only `firmware/core` and `tools`.

## Commands (run before saying "done")

```sh
# Rust host workspace (from repo root)
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# ML (from ml/). ml/.venv has the "dev" extra installed (numpy, scipy, sklearn, pytest, ruff; no torch).
# To rebuild it (needs the user's OK, installs packages): .venv/Scripts/python -m pip install -e ".[dev]"
.venv/Scripts/python -m ruff check .
.venv/Scripts/python -m ruff format --check .
.venv/Scripts/python -m pytest -q

# PWA (from app/, needs Node >= 23.6 for TS type stripping)
npm test
npm run build
npx tsc --noEmit -p .   # types are checked only here; typescript is installed with --no-save
```

CI (`.github/workflows/ci.yml`) runs the same checks on push and PR. It does not build `firmware/wearable`.

### ESP32-S3 firmware build (Windows)

```powershell
& "$HOME\export-esp.ps1"
$env:CARGO_TARGET_DIR = "C:\t"   # short path, else esp-idf-sys fails with "Too long output directory"
cd firmware/wearable; cargo build
```

- Never commit the absolute `C:\t` path into config files.
- If ESP-IDF cloning breaks on network errors, finish it with
  `git submodule update --init --recursive --depth 1` inside the ESP-IDF folder instead of deleting it.
- `build.rs` uses `embuild` and needs `esp-idf-sys` as a direct dependency.

## Rules

- **Competition rule A3.3: the fall/FoG detector and the ML model are written by the team, not by AI.**
  In `ml/` only scaffolding, tests and tooling may be AI-written. Do not implement the detector or
  model logic, even when asked casually; leave stubs and explain.
- Every substantial AI contribution gets a row in `AI_USAGE.md` (rule A3.3.3), including what was
  and was not checked by hand.
- AI-written files carry an `AI-DRAFT` header comment until the team has reviewed them. Keep it.
- AI process logs (overnight runs, AI-written devlog drafts) go to `docs/ai-log/`, never to `docs/devlog/`:
  the devlog is the team's own (A3.5.1).
- No automatic calls to emergency numbers (103/112). Test recipients are team members' phones.
- The PWA only displays data and controls nothing. Trend messages are neutral and say "not a diagnosis".
- Do not install heavy ML deps (torch) on this laptop: they live in the `train` extra.
- Modem AT commands must match the SIMCom A76XX AT Command Manual (see `docs/research/modem-at-check.md`).
- Claims in `docs/research` are marked verified / not verified. Never upgrade a claim to verified
  without reopening the source.
- Project name is **ParkSense** (not ParkinSense). Prices from Kazakh shops are in tenge.

## Workflow

- Work on a branch (`night-work` or a feature branch), never directly on `main`.
- Commit and push only when asked. Commit messages: English, `area: summary` (e.g. `modem: ...`, `ml: ...`, `docs: ...`).
- Code, comments and commit messages in English. Chat with the user in Russian.
- Chat style: informal and friendly, but no slang. Explain in plain words, as to a smart newcomer:
  short sentences, a term gets a one-line explanation the first time, an example helps more than theory.
  Being informal does not mean agreeing: say plainly when an idea is bad. Project documents stay formal.
- Small steps: one change plus its test, run the checks, then move on.
- Do not edit `.env`, secrets or `.claude/settings.local.json` unless asked.
