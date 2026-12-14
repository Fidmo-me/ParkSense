# AI usage log

Disclosure of AI assistance (competition rule A3.3.3). Add one row per substantial use.

| Date | Who | Tool | What it was used for | What was checked by hand |
|---|---|---|---|---|
| 2026-12-07 | team | Claude Code | Project plan review, code plan, initial repository skeleton | Reviewed and edited by the team |
| 2026-12-07 | team | Claude Code | Toolchain setup for ESP32-S3 Rust (espup, espflash, ldproxy), draft of `firmware/wearable` (boot log + core Alarm smoke test) | Build result checked; code not yet reviewed line by line by the team |
| 2026-12-14 | Claude Code (multi-agent overnight run, unattended) | Claude Code + subagents | Research drafts: `docs/research/{novelty,licenses,hardware-risks}.md`. Sources are marked read vs snippet-only; many numbers are NOT verified | NOT yet checked by the team: every cited source must be reopened before it is used in the report |
| 2026-12-14 | same | same | Rust core modules `balance.rs`, `steps.rs`, `proto.rs`, `modem.rs`, `PROTOCOL.md` (CoP metrics, step-target logic, 22-byte BLE packet + CRC, AT-command layer) | 91 host tests pass; AT formats NOT verified against the A7670E manual; score weights are placeholders; team must read and understand each file |
| 2026-12-14 | same | same | Python ML scaffold (`ml/src`: preprocessing, windowing, LOSO, metrics, PSML export). The fall/FoG detector and the model are NOT written by AI (stubs only) | 39 tests on synthetic data; team writes detector and model itself (A3.3) |
| 2026-12-14 | same | same | PWA skeleton `app/` (decoder, store, trends, CSV, simulator, BLE wrapper) | 53 tests; BLE wrapper and IndexedDB adapter untested; GATT UUIDs are placeholders |
| 2026-12-14 | same | same | OpenSCAD drafts `hardware/cad/` (belt module, target pad, load-cell mount, button stand), STL and PNG renders | Renders looked at; fit is UNVERIFIED until real parts are measured |
| 2026-12-14 | same | same | Docs: BOM, 11 test protocols, consent-form TEMPLATE, safety notes, README, defense prep, report outline, devlog drafts | Not reviewed by the team or the supervisor; consent form needs school/supervisor review; devlog drafts must be rewritten by the team in its own words |
| 2026-12-14 | team + Claude Code | Claude Code + subagents | Research drafts `docs/research/ble-mtu.md` (BLE MTU, Web Bluetooth, ESP-IDF) and `docs/research/imu-axes.md` (IMU axis and unit conventions of SisFall, Kaggle FoG, Daphnet, ICM-42688-P); decisions log `docs/decisions.md` | NOT yet checked by the team: pages were read via summaries, many items are marked NOT VERIFIED; must be confirmed on real hardware and real data |
| 2026-12-14 | team + Claude Code | Claude Code | Checked the modem AT layer against SIMCom A76XX AT Command Manual V1.12, Sleep Mode Note and A7670 Hardware Design V1.00 (`docs/research/modem-at-check.md`); fixed hang-up (`AT+CHUP` instead of `ATH`), the `+CGNSSINFO` parser and the command timeout in `firmware/core/src/modem.rs`; clean consent form `docs/consent-form.md` | 93 Rust tests pass; still NOT checked on a real modem; documents are unofficial mirrors |
