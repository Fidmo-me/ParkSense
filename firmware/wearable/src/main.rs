// AI-DRAFT: boot smoke test written by an AI assistant (Claude Code, 2026-12-07); the team must review it.
use parksense_core::alarm::{Alarm, AlarmState, DEFAULT_COUNTDOWN_MS};
use parksense_core::flashlog::FlashLog;
use parksense_wearable::journal_flash::PartitionFlash;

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

    // Open the event journal (decision 33). Only reads: nothing is written at boot.
    // [Prototype] Without the journal the belt carries on; once events depend on it, treat
    // this as a fault.
    match PartitionFlash::open_journal() {
        Ok(flash) => match FlashLog::open(flash) {
            Ok(journal) => log::info!(
                "journal: {} slots, next seq {}, boot {}",
                journal.capacity(),
                journal.next_seq(),
                journal.next_boot()
            ),
            Err(e) => log::error!("journal: cannot open the log: {e:?}"),
        },
        Err(e) => log::error!("journal: no partition: {e:?}"),
    }

    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
