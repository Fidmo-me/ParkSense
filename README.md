<!-- AI-DRAFT: README improved by an AI assistant (Claude Code), night run 2026-12-14. The team must review it and keep it accurate. -->

# ParkSense

**ParkSense is an educational monitoring prototype for people with Parkinson's disease. It is not a medical device. It does not diagnose or treat any condition and does not replace medical care or emergency services.**

Student project for the Hardware Control competition. Project plan: [PLAN.md](PLAN.md) (Russian). Code plan: [CODE_PLAN.md](CODE_PLAN.md) (Russian).

**Status: early development (started 2026-12-07).** There is no finished hardware yet and no test results. Everything listed under "What the device does" is the design goal, not something already measured. This page will be updated as parts are built and tested.

## Problem

People with Parkinson's disease are at risk of falls and of "freezing of gait" (suddenly being unable to step forward). A fall of a person who lives alone can go unnoticed, and daily balance and large-step exercises are usually done without any objective record. ParkSense explores two low-cost devices and a simple app:

1. A belt-worn module that can detect a fall on the device itself and call for help without a phone.
2. A home rehabilitation station that guides a 10-minute daily session and measures balance, step reaction time and hand speed.

Sources for the problem statement and the comparison with existing solutions are collected in `docs/research/` (in progress); claims there are marked as verified or unverified.

## What the device does (design goals)

**Wearable belt module** (XIAO ESP32-S3, ICM-42688-P IMU at 100 Hz, SIMCom A7670E LTE modem with GPS, vibration motor, buzzer, big "I'm OK" button):
- classifies fall / freezing of gait / walking / sitting / standing on the device (TinyML);
- after a detected fall: buzzer and vibration, 30-second countdown; the "I'm OK" button cancels;
- otherwise sends an SMS with coordinates and places a call to a relative's number, with no phone needed;
- GPS is switched on only after a fall; events are logged on the device while there is no connection;
- **no automatic calls to emergency numbers (103/112)**. During tests the recipient is a team member's phone.

**Home rehabilitation station**: 4 load cells with 4 HX711 amplifiers (balance and centre of pressure, 30 s standing, eyes open/closed); 6 WS2812B 16-LED rings as step targets with FSR-406 pressure sensors (reaction time); 2 arcade buttons for a 15 s hand-speed test (optional, may be cut); 2.8" TFT and speaker for guidance.

**App (PWA)**: only displays data (event log, trends, CSV/PDF export). It controls nothing. If measures change for a week it shows a neutral message and says it is not a diagnosis.

Minimum viable scope and the order in which features are cut if we fall behind are in [PLAN.md](PLAN.md).

## Architecture

```
 WEARABLE BELT MODULE                                 HOME STATION
 +--------------------------------------+             +-----------------------------+
 | ICM-42688-P IMU --100 Hz--> windows  |             | 4 load cells -> 4 x HX711   |
 |            |                         |             | 6 FSR-406  -> target logic  |
 |            v                         |             | 6 WS2812B rings, TFT, buzzer|
 |   detector + model (on device)       |             +--------------+--------------+
 |            | fall                    |                            |
 |            v                         |                            | BLE (results)
 |  alarm: 30 s countdown, "I'm OK"     |                            v
 |            | not cancelled           |             +-----------------------------+
 |            v                         |   BLE       |  PWA app (display only)     |
 |  A7670E modem: GPS, SMS, call -------+------------>|  log, trends, CSV/PDF export|
 +-----+--------------------------------+  (events)   +-----------------------------+
       | SMS + voice call (LTE)
       v
 relative's phone (never 103/112)

 Shared Rust library firmware/core (no_std, tested on a laptop):
   alarm, balance, steps, modem (AT layer), proto (BLE packet)
 Python (ml/): data preparation, training, LOSO evaluation, model export
```

**BLE packet.** Both devices send fixed 22-byte little-endian packets (version, type, timestamp, two values, latitude and longitude as degrees x 1e7, CRC-16/CCITT-FALSE). The format is meant to be implemented in Rust (`firmware/core/src/proto.rs`) and in TypeScript (`app/`), and both implementations are required to pass the same golden test vectors. A separate protocol document is planned (`firmware/core/PROTOCOL.md`).

## Repository layout

| Path | Contents |
|---|---|
| `firmware/core/` | Rust `no_std` library: logic shared by both devices (`alarm`, `balance`, `steps`, `modem`, `proto`) |
| `firmware/wearable/` | Rust firmware for the belt module (ESP32-S3, own toolchain, own workspace) |
| `firmware/station/` | Rust firmware for the station (not started) |
| `tools/` | Rust laptop utilities (dataset conversion, model parity check, log parsing: planned) |
| `ml/` | Python: data scripts, preprocessing, LOSO evaluation, model export (raw data is not committed) |
| `app/` | TypeScript PWA with a BLE simulator |
| `hardware/` | Schematics, CAD (OpenSCAD) and STL files (drafts) |
| `docs/` | Bill of materials (`bom.md`), test protocols (`test-protocols/`), safety (`safety.md`), consent form template, development log (`devlog/`), defense preparation, research notes (`research/`) |
| `tests/` | Test data and scripts (empty for now) |
| `AI_USAGE.md` | Disclosure of AI assistance |

Files starting with an `AI-DRAFT` marker were drafted by an AI assistant and must be reviewed and understood by the team before they are relied on.

## Running the tests that exist today

Rust (host, no hardware needed), from the repository root:

```
cargo test -p parksense-core
cargo run -p parksense-tools
```

The Rust workspace contains `firmware/core` and `tools` only. `firmware/wearable` has its own workspace and is not built by these commands.

Python (training and evaluation code; scaffold, run on the machine that trains the model). The command sequence below follows `ml/pyproject.toml` but has not been verified end to end on a clean machine:

```
cd ml
python -m venv .venv
.venv\Scripts\activate          # Windows; use "source .venv/bin/activate" on Linux/macOS
pip install -e ".[dev]"
pytest
```

The deep-learning stack (`torch`) is an optional extra (`.[train]`) and is installed only where the model is trained.

App (TypeScript PWA scaffold, Node.js, no dependencies), from `app/`:

```
npm test
npm run build
```

See `app/README.md` for details. The scaffold has not yet been verified against real hardware.

## Building the firmware (belt module)

The firmware targets ESP32-S3 (`xtensa-esp32s3-espidf`) with Rust `std` on ESP-IDF (`esp-idf-svc`, `esp-idf-hal`). It needs the Espressif Rust toolchain, not plain `rustup` stable.

1. Install the Xtensa Rust toolchain with `espup` and `espflash` (follow the esp-rs documentation; link to be added after the team checks it). `espup` writes an environment script (`export-esp.ps1` on Windows, `export-esp.sh` on Linux/macOS). Run it in each new shell before building.
2. `firmware/wearable/rust-toolchain.toml` selects the `esp` toolchain; `firmware/wearable/.cargo/config.toml` sets the target, linker and `build-std`.
3. **Windows: use a short target directory.** The build of `esp-idf-sys` can fail with `Too long output directory` if the Cargo `target` folder is inside the project path. Set a short path before building, for example in PowerShell:

```
& "$HOME\export-esp.ps1"
$env:CARGO_TARGET_DIR = "C:/t"
cd firmware/wearable
cargo build
```

   (Use any short path; do not commit absolute paths.)
4. The first build downloads ESP-IDF (v5.5.x was used so far) automatically. This needs a stable network connection; one attempt on 2026-12-07 was interrupted by a network error and had to be repeated.

**Honest status:** the `firmware/wearable` crate has not yet been built to completion. Docker and WSL are not needed.

## Hardware and assembly

- Bill of materials: [docs/bom.md](docs/bom.md) (prices and suppliers still to be filled in).
- Wiring diagrams and assembly instructions: to be added in `hardware/` as the hardware is built.
- CAD and STL files: `hardware/cad/` (drafts).

## Testing

Eleven planned tests, with procedures, data sheets and pass criteria, are in [docs/test-protocols/](docs/test-protocols/). Targets are guidelines, and the real measured numbers will be reported whatever they are. **No test has been run yet.**

## Limitations (expected)

- Prototype only; not clinically validated; no medical claims.
- Models are trained on public datasets recorded with other sensors and on other people, and are validated leave-one-subject-out; transfer to our sensor and to people with Parkinson's disease has not been shown.
- Volunteers for the planned tests are not typical users (healthy, younger). Sample sizes are small; confidence intervals will be reported.
- SMS and calls depend on the mobile network and on GPS visibility; GPS indoors is limited.
- Battery life target (at least 24 h, fallback 12 h) is not yet measured.
- The app only displays data.

## Safety

See [docs/safety.md](docs/safety.md): Li-Po handling, falls only on a gym mat with a supervisor and written consent, mains power for the station only through a closed power supply, no automatic 103/112 calls. The consent form in [docs/consent-form-template.md](docs/consent-form-template.md) is a template and must be reviewed by the supervisor and the school before use.

## Disclaimer

ParkSense is an educational prototype. It is provided as is, without warranty of any kind. It must not be used to make medical decisions, and it must not be relied on as the only means of calling for help.

## License

`[LICENSE NOT CHOSEN YET: the team must pick one. Third-party datasets and libraries keep their own licenses; they are listed with versions and licenses in the report and in docs/research/licenses.md.]`

## Use of AI

AI assistance (Claude Code) was used for plan review, repository scaffolding, research notes, test scaffolds, draft documents and CAD drafts. The fall and freezing detectors and the ML model are the team's own work. Every AI use is logged in [AI_USAGE.md](AI_USAGE.md), and AI-drafted files carry an `AI-DRAFT` marker.

## Team and supervisor

Supervisor: Mr. X (title and contact: to be added). Team roles: A (hardware), B (machine learning and belt firmware), C (app and testing). Individual contributions and hours: see the report.
