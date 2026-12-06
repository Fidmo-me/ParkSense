# ParkSense

Educational prototype for monitoring people with Parkinson's disease. It does not diagnose or treat.

- **Wearable belt module**: detects falls and freezing of gait on-device and sends an SMS with coordinates and places a call without a phone.
- **Home rehabilitation station**: daily 10-minute session measuring balance, step reaction time and hand speed.
- **App (PWA)**: shows the log and trends; it controls nothing.

Status: early development. See [PLAN.md](PLAN.md) (project plan, in Russian) and [CODE_PLAN.md](CODE_PLAN.md) (code plan).

## Repository layout

| Path | Contents |
|---|---|
| `ml/` | Python: data, training, evaluation, model export |
| `firmware/core/` | Rust `no_std` library: logic shared by both devices |
| `firmware/wearable/`, `firmware/station/` | Rust ESP32-S3 firmware (added after toolchain setup) |
| `tools/` | Rust laptop utilities |
| `app/` | TypeScript PWA (Web Bluetooth) |
| `hardware/` | Schematics, CAD, STL, bill of materials |
| `docs/` | Development log, test protocols, sources |
| `tests/` | Test data and scripts |

## Quick check

```
cargo test
cargo run -p parksense-tools
```

Build and wiring instructions will be added as the hardware is built.
