// AI-DRAFT: boot smoke test written by an AI assistant (Claude Code, 2026-12-07); the team must review it.
use parksense_core::alarm::{Alarm, AlarmState, DEFAULT_COUNTDOWN_MS};

fn main() {
    // Required by esp-idf-sys: links the runtime patches.
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    log::info!("ParkSense wearable: boot ok");

    // Smoke test that the shared no_std core runs on the device.
    let mut alarm = Alarm::new(DEFAULT_COUNTDOWN_MS);
    alarm.start();
    let state = alarm.tick(DEFAULT_COUNTDOWN_MS);
    log::info!("core alarm after full countdown: {:?}", state);
    assert_eq!(state, AlarmState::Triggered);

    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
