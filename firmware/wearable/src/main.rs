// AI-DRAFT: written by an AI assistant (Claude Code; boot smoke test 2026-12-07, journal and BLE delivery
// 2026-12-17..19); the team must review it.
use parksense_core::alarm::{Alarm, AlarmState, DEFAULT_COUNTDOWN_MS};
use parksense_core::blelink::{BleLink, LinkEvent};
use parksense_core::delivery::{Delivery, Outgoing};
use parksense_core::flashlog::FlashLog;
use parksense_core::timewait::DEFAULT_WAIT_S;
use parksense_wearable::ble::{BleMsg, BleServer};
use parksense_wearable::journal_flash::PartitionFlash;

use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::sys::{EspError, ESP_ERR_INVALID_STATE};
use std::time::{Duration, Instant};

/// Events waiting for the time at once (decision 34).
const WAIT_SLOTS: usize = 8;
/// Main loop period.
const LOOP_PAUSE: Duration = Duration::from_millis(50);
/// Pause after a flash or Bluetooth error, so a stuck error does not spin the loop.
const ERROR_PAUSE: Duration = Duration::from_secs(1);

fn main() {
    // Required by esp-idf-sys: links the runtime patches.
    esp_idf_svc::sys::link_patches();
    // Uptime for `Delivery`, counted from power-on.
    let started = Instant::now();
    esp_idf_svc::log::EspLogger::initialize_default();

    log::info!("ParkSense wearable: boot ok");

    // Smoke test that the shared no_std core runs on the device.
    let mut alarm = Alarm::new(DEFAULT_COUNTDOWN_MS);
    alarm.start();
    let state = alarm.tick(DEFAULT_COUNTDOWN_MS);
    log::info!("core alarm after full countdown: {:?}", state);
    assert_eq!(state, AlarmState::Triggered);

    // Open the event journal (decision 33). Nothing is written at boot.
    // [Prototype] Without the journal the belt carries on; once events depend on it, treat
    // this as a fault.
    let mut journal = match PartitionFlash::open_journal() {
        Ok(flash) => match FlashLog::open(flash) {
            Ok(journal) => {
                log::info!(
                    "journal: {} slots, next seq {}, boot {}",
                    journal.capacity(),
                    journal.next_seq(),
                    journal.next_boot()
                );
                Some(journal)
            }
            Err(e) => {
                log::error!("journal: cannot open the log: {e:?}");
                None
            }
        },
        Err(e) => {
            log::error!("journal: no partition: {e:?}");
            None
        }
    };

    // Event delivery over BLE (decision 36): unsent journal records go to the app.
    let peripherals = Peripherals::take().expect("peripherals are taken once, here");
    let nvs = EspDefaultNvsPartition::take().ok();
    let ble = match BleServer::start(peripherals.modem, nvs) {
        Ok(ble) => Some(ble),
        Err(e) => {
            log::error!("ble: cannot start: {e:?}");
            None
        }
    };
    let boot = journal.as_ref().map_or(0, |j| j.next_boot());
    let mut delivery = Delivery::<WAIT_SLOTS>::new(boot, DEFAULT_WAIT_S);
    let mut link = BleLink::new();
    // The indication sent and not answered yet, with its connection.
    let mut sent: Option<(u16, Outgoing)> = None;

    loop {
        let mut pause = LOOP_PAUSE;
        let Some(ble) = &ble else {
            std::thread::sleep(pause);
            continue;
        };
        // Drain the channel even without a journal, so it does not grow.
        while let Some(msg) = ble.try_recv() {
            if let Some(event) = msg.link_event() {
                link.apply(event);
                delivery.set_link(link.subscribed(), link.mtu());
            }
            match msg {
                BleMsg::Confirm { conn, ok } => {
                    let Some((_, out)) = sent.filter(|(c, _)| *c == conn) else {
                        continue;
                    };
                    sent = None;
                    let Some(journal) = journal.as_mut() else {
                        continue;
                    };
                    if let Err(e) = delivery.confirmed(journal, &out, ok) {
                        log::error!("delivery: cannot mark sent: {e:?}");
                        pause = ERROR_PAUSE;
                    }
                    if !ok {
                        // The phone refused it; `Delivery` resends, but not at loop speed.
                        pause = ERROR_PAUSE;
                    }
                }
                BleMsg::Disconnected(conn) if sent.is_some_and(|(c, _)| c == conn) => sent = None,
                _ => {}
            }
        }

        if let Some(journal) = journal.as_mut() {
            // No clock source yet: the belt does not know the time (`unix_now` is None).
            let now_s = started.elapsed().as_secs() as u32;
            match delivery.poll(journal, now_s, None) {
                Ok(Some(out)) if sent.is_some() => {
                    // `Delivery` gave up waiting for the answer (CONFIRM_TIMEOUT_S), but the
                    // stack still holds that indication and would refuse a new one on this
                    // connection. Drop the link; the record goes again after a reconnect.
                    let _ = delivery.confirmed(journal, &out, false);
                    if let Some((conn, _)) = sent.take() {
                        log::warn!("ble: no answer to an indication, closing the link");
                        if let Err(e) = ble.close(conn) {
                            // [Prototype] The phone stays connected but gets nothing more
                            // until it reconnects.
                            log::error!("ble: cannot close the link: {e:?}");
                        }
                        // Treat it as gone now: the disconnect event comes later, and nothing
                        // more must go to this connection meanwhile.
                        link.apply(LinkEvent::Disconnected { conn });
                        delivery.set_link(link.subscribed(), link.mtu());
                    }
                    pause = ERROR_PAUSE;
                }
                Ok(Some(out)) => {
                    let result = match link.conn() {
                        Some(conn) => ble.indicate(conn, out.bytes()).map(|()| conn),
                        // Not reachable: `Delivery` sends only while subscribed.
                        None => Err(EspError::from_infallible::<ESP_ERR_INVALID_STATE>()),
                    };
                    match result {
                        Ok(conn) => sent = Some((conn, out)),
                        Err(e) => {
                            log::error!("ble: indicate failed: {e:?}");
                            // Give the record back: it goes again on a later poll.
                            let _ = delivery.confirmed(journal, &out, false);
                            pause = ERROR_PAUSE;
                        }
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    log::error!("delivery: {e:?}");
                    pause = ERROR_PAUSE;
                }
            }
        }
        std::thread::sleep(pause);
    }
}
