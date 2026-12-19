// AI-DRAFT: written by an AI assistant (Claude Code; boot smoke test 2026-12-07, journal and BLE delivery
// 2026-12-17..19, fall incident loop and watchdog 2026-12-19, battery STATUS and charger interlock 2026-12-19, network check 2026-12-20); the team
// must review it.
use parksense_core::alarm::{Alarm, AlarmState, DEFAULT_COUNTDOWN_MS};
use parksense_core::blelink::{BleLink, LinkEvent};
use parksense_core::delivery::{Delivery, Outgoing};
use parksense_core::flashlog::FlashLog;
use parksense_core::status::{network_flags, status_packet, StatusTimer};
use parksense_core::timewait::DEFAULT_WAIT_S;
use parksense_wearable::alert::Alert;
use parksense_wearable::ble::{BleMsg, BleServer};
use parksense_wearable::bus;
use parksense_wearable::fall::FallLoop;
use parksense_wearable::haptic::Haptic;
use parksense_wearable::imu::Imu;
use parksense_wearable::journal_flash::PartitionFlash;
use parksense_wearable::modem_uart::ModemPort;
use parksense_wearable::power::Power;

use esp_idf_svc::hal::gpio::{PinDriver, Pull};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::task::watchdog::{TWDTConfig, TWDTDriver};
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::sys::{EspError, ESP_ERR_INVALID_STATE};
use std::time::{Duration, Instant};

/// Events waiting for the time at once (decision 34).
const WAIT_SLOTS: usize = 8;
/// Main loop period.
const LOOP_PAUSE: Duration = Duration::from_millis(50);
/// Pause of the delivery after a flash or Bluetooth error, so a stuck error does not spin it.
/// The loop itself keeps its pace: the "I'm OK" button must not wait.
const ERROR_PAUSE: Duration = Duration::from_secs(1);
/// The task watchdog reboots the belt if the main loop does not come round for this long.
/// [Prototype] Decision of the AI, team to check: far above the slowest step expected in one pass
/// (a flash sector erase, a UART write), well below the 30 s countdown. A reboot during an alarm
/// stops the SMS and call; the draft record keeps the fall in the journal (decision 41).
const WATCHDOG_TIMEOUT: Duration = Duration::from_secs(10);

fn main() {
    // Required by esp-idf-sys: links the runtime patches.
    esp_idf_svc::sys::link_patches();
    // Uptime for `Delivery`, counted from power-on.
    let started = Instant::now();
    esp_idf_svc::log::EspLogger::initialize_default();

    // A watchdog reboot shows up here as a task watchdog reset.
    // SAFETY: plain query of the last reset cause, no arguments.
    let reset = unsafe { esp_idf_svc::sys::esp_reset_reason() };
    log::info!("ParkSense wearable: boot ok, reset reason {reset}");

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

    // "I'm OK" button. [Prototype] The BOOT button (GPIO0 on ESP32-S3 DevKit boards, pressed =
    // low; NOT VERIFIED on our board) until the arcade button gets its pin.
    let button = match PinDriver::input(peripherals.pins.gpio0, Pull::Up) {
        Ok(pin) => Some(pin),
        Err(e) => {
            log::error!("button: cannot set up: {e:?}");
            None
        }
    };
    let mut was_down = false;
    // [Prototype] Modem pins are placeholders, see `modem_uart`. NOT VERIFIED on our board.
    let modem = ModemPort::open(
        peripherals.uart1,
        peripherals.pins.gpio17.into(),
        peripherals.pins.gpio18.into(),
        peripherals.pins.gpio6.into(),
        peripherals.pins.gpio10.into(),
    );
    // [Prototype] Placeholder pins, see `alert` and `haptic`. NOT VERIFIED on our board.
    let i2c = bus::open(
        peripherals.i2c0,
        peripherals.pins.gpio8.into(),
        peripherals.pins.gpio9.into(),
    );
    let mut imu = i2c.clone().and_then(Imu::open);
    let haptic = i2c.and_then(Haptic::open);
    let alert = Alert::new(
        DEFAULT_COUNTDOWN_MS,
        peripherals.pins.gpio4.into(),
        peripherals.pins.gpio5.into(),
        haptic,
    );
    let mut fall = FallLoop::new(Instant::now(), modem, alert);
    // [Prototype] Placeholder pins, see `power`. NOT VERIFIED on our board.
    let mut power = Power::open(
        peripherals.adc1,
        peripherals.pins.gpio1,
        peripherals.pins.gpio2.into(),
        peripherals.pins.gpio7.into(),
    );
    match power.battery_mv() {
        Some(mv) => log::info!("power: battery {mv} mV"),
        None => log::warn!("power: battery voltage unknown"),
    }
    // STATUS for the app: on subscribe, then every 30 min (decision 43).
    let mut status_timer = StatusTimer::new();
    let mut sent_flags = None;
    if cfg!(feature = "fake-fall-button") {
        log::warn!("test build: the button fakes a fall while nothing runs");
    }

    // No delivery before this moment (after an error).
    let mut deliver_at = Instant::now();

    // Last thing before the loop: setup above may wait (IMU reset), the loop must not.
    let watchdog_config = TWDTConfig {
        duration: WATCHDOG_TIMEOUT,
        panic_on_trigger: true,
        ..Default::default()
    };
    let mut watchdog = TWDTDriver::new(peripherals.twdt, &watchdog_config)
        .inspect_err(|e| log::error!("watchdog: cannot set up: {e:?}"))
        .ok();
    let mut watch = watchdog.as_mut().and_then(|w| {
        w.watch_current_task()
            .inspect_err(|e| log::error!("watchdog: {e:?}"))
            .ok()
    });

    loop {
        if let Some(watch) = watch.as_mut() {
            // Errors here are not logged: the loop would flood the log at 20 Hz.
            let _ = watch.feed();
        }
        let now_s = started.elapsed().as_secs() as u32;

        // The fall incident first, so a new record can go out in the same pass.
        let down = button.as_ref().is_some_and(|b| b.is_low());
        let pressed = down && !was_down;
        was_down = down;
        let charging = power.charger_connected();
        fall.poll(&mut journal, &mut delivery, now_s, pressed, charging);

        if let Some(imu) = imu.as_mut() {
            // The team's detector takes the samples here (rule A3.3); until then they only go
            // to the rate log inside `Imu`.
            imu.poll(|_sample| {});
        }

        let Some(ble) = &ble else {
            std::thread::sleep(LOOP_PAUSE);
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
                        deliver_at = Instant::now() + ERROR_PAUSE;
                    }
                    if !ok {
                        // The phone refused it; `Delivery` resends, but not at loop speed.
                        deliver_at = Instant::now() + ERROR_PAUSE;
                    }
                }
                BleMsg::Disconnected(conn) if sent.is_some_and(|(c, _)| c == conn) => sent = None,
                _ => {}
            }
        }
        let flags = network_flags(fall.network());
        if sent_flags.is_some_and(|f| f != flags) {
            // The network state changed since the last STATUS: show it now, not in 30 min.
            status_timer.soon(now_s);
        }
        if status_timer.due(link.subscribed(), now_s) {
            // Not during a fall alarm: buzzer, motor and modem pull the battery down and the app
            // would show a false low battery. A failed read is retried too (in a minute).
            let mv = if fall.active() {
                None
            } else {
                power.battery_mv()
            };
            match mv {
                Some(mv) => {
                    log::info!("power: battery {mv} mV, flags 0x{flags:x}, STATUS queued");
                    delivery.queue_status(status_packet(mv, flags, now_s, None));
                    status_timer.done(now_s);
                    sent_flags = Some(flags);
                }
                _ => status_timer.retry(now_s),
            }
        }

        if let Some(journal) = journal.as_mut().filter(|_| Instant::now() >= deliver_at) {
            // No clock source yet: the belt does not know the time (`unix_now` is None).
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
                    deliver_at = Instant::now() + ERROR_PAUSE;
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
                            deliver_at = Instant::now() + ERROR_PAUSE;
                        }
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    log::error!("delivery: {e:?}");
                    deliver_at = Instant::now() + ERROR_PAUSE;
                }
            }
        }
        std::thread::sleep(LOOP_PAUSE);
    }
}
