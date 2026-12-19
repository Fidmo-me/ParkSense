// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19, PWRKEY the same day); the team must
// review it.
//! The A7670E modem on a UART: writes the commands of the emergency sequence and turns the
//! replies into events (`parksense_core::atlink`).
//!
//! The modem is used only when the relative's number was given at build time:
//! `PARKSENSE_SMS_TO=+7XXXXXXXXXX cargo build`. The number stays out of the repository, and
//! without it the UART and PWRKEY pins are not touched at all.
//!
//! NOT VERIFIED on the board:
//! - pins: GPIO17 (TX to the modem RX) and GPIO18 (RX from the modem TX) are placeholders until
//!   the team fixes the wiring;
//! - logic level: A76xx pins may be 1.8 V (docs/bom.md, item 3). Without a level shifter the
//!   modem board must NOT be wired to the ESP32 directly;
//! - 115200 baud, the A76XX default as far as we know;
//! - power-up through PWRKEY (see [`PRESS`]): if the modem does not answer the boot probe, the
//!   belt presses PWRKEY once and probes again for up to [`BOOT_WAIT`]. PWRKEY is pulled up to
//!   VBAT inside the module (50 kOhm, Hardware Design V1.03 p. 18, read by an AI subagent from a
//!   Waveshare mirror of the SIMCom PDF, see `docs/research/modem-at-check.md`), above the ESP32 pin limit, so the pin drives it through an NPN
//!   transistor: pin high = PWRKEY low ([`PWRKEY_ACTIVE_HIGH`], decision of the AI, the team
//!   fixes the circuit; breakout boards may already invert it). Placeholder pin GPIO6;
//! - a modem that still does not answer keeps the port open and logs a warning. A dead modem
//!   then makes a bench fall run through every timeout: about 16 minutes with the default
//!   `SequenceConfig`, new falls are ignored meanwhile.

use parksense_core::atlink::{classify, encode, Chunk, LineSplitter, DEFAULT_SMS_TEXTS};
use parksense_core::modem::{
    echo_off, gnss_power, Command, Event, FinalResult, PhoneNumber, Position, SMS_CANCEL,
};
use std::time::{Duration, Instant};

use esp_idf_svc::hal::delay::NON_BLOCK;
use esp_idf_svc::hal::gpio::{AnyIOPin, Level, Output, PinDriver};
use esp_idf_svc::hal::uart::{config::Config, Uart, UartDriver};
use esp_idf_svc::hal::units::Hertz;
use esp_idf_svc::sys::EspError;

/// The relative's number, from the build environment.
const SMS_TO: Option<&str> = option_env!("PARKSENSE_SMS_TO");
/// Baud rate [НЕ ПРОВЕРЕНО НА МОДЕМЕ].
const BAUD: u32 = 115_200;
/// Longest reply line kept; `+CGNSSINFO:` lines are about 100 bytes.
const LINE_MAX: usize = 160;
/// Software receive buffer. The loop reads every 50 ms (about 575 bytes at 115200 baud) and
/// may stall longer while the flash erases, so keep a margin.
const RX_BUFFER: usize = 1024;
/// How long to wait for the `OK` to one probe.
const PROBE_WAIT: Duration = Duration::from_secs(1);
/// PWRKEY press to switch on. Hardware Design V1.03 Table 10 (p. 30): 50 ms typical low pulse;
/// power-off needs at least 2.5 s (Table 11, p. 31). Both verified on the Waveshare mirror; the
/// minimum on-pulse was not readable. 1 s is far above the typical on-pulse and far below the
/// off-press, so a modem that is already on stays on. Decision of the AI. Page numbers: read by an
/// AI subagent from the mirror, no human has opened it.
pub const PRESS: Duration = Duration::from_secs(1);
/// How long to probe after the press. Table 10 gives 7 to 9 s until STATUS / UART / USB are
/// ready, but which number belongs to which line was not readable (NOT VERIFIED): keep a margin.
pub const BOOT_WAIT: Duration = Duration::from_secs(15);
/// The pin level that pulls PWRKEY low (through an NPN transistor). NOT VERIFIED on the board.
const PWRKEY_ACTIVE_HIGH: bool = true;

/// Why a command did not reach the modem.
#[derive(Debug)]
pub enum SendError {
    /// The command could not be built (bad text or number).
    Encode(parksense_core::modem::ModemError),
    /// The UART refused the bytes or took only part of them.
    Uart(Option<EspError>),
}

/// The modem port.
pub struct ModemPort {
    uart: UartDriver<'static>,
    lines: LineSplitter<LINE_MAX>,
    to: PhoneNumber<'static>,
    /// PWRKEY, held at "released" between presses.
    pwrkey: Option<PinDriver<'static, Output>>,
}

impl ModemPort {
    /// Open the port, switch the modem on if it is silent, and switch the command echo off.
    /// `None` (logged) when no number was given at build time, the number is invalid or the
    /// UART does not start. Blocks up to about 18 s with a silent modem (first probe, [`PRESS`],
    /// then [`BOOT_WAIT`] plus one last probe), on every boot: call before the watchdog starts.
    pub fn open(
        uart: impl Uart + 'static,
        tx: AnyIOPin<'static>,
        rx: AnyIOPin<'static>,
        pwrkey: AnyIOPin<'static>,
    ) -> Option<Self> {
        let Some(number) = SMS_TO else {
            log::warn!("modem: PARKSENSE_SMS_TO not set at build time, modem off");
            return None;
        };
        let to = match PhoneNumber::new(number) {
            Ok(to) => to,
            Err(e) => {
                log::error!("modem: PARKSENSE_SMS_TO refused ({e:?}), modem off");
                return None;
            }
        };
        let config = Config::default()
            .baudrate(Hertz(BAUD))
            .rx_fifo_size(RX_BUFFER);
        let uart = match UartDriver::new(
            uart,
            tx,
            rx,
            Option::<AnyIOPin>::None,
            Option::<AnyIOPin>::None,
            &config,
        ) {
            Ok(uart) => uart,
            Err(e) => {
                log::error!("modem: UART does not start: {e:?}");
                return None;
            }
        };
        let pwrkey = match PinDriver::output(pwrkey) {
            Ok(mut pin) => match pin.set_level(Level::from(!PWRKEY_ACTIVE_HIGH)) {
                Ok(()) => Some(pin),
                Err(e) => {
                    log::error!("modem: PWRKEY pin: {e:?}");
                    None
                }
            },
            Err(e) => {
                log::error!("modem: PWRKEY pin: {e:?}");
                None
            }
        };
        let mut port = Self {
            uart,
            lines: LineSplitter::new(),
            to,
            pwrkey,
        };
        // A reboot while the modem waited for an SMS body leaves it at the `>` prompt, where
        // `ATE0` would become SMS text: ESC cancels that SMS (as `Command::SmsCancel` does).
        if let Err(e) = port.write_all(&[SMS_CANCEL]) {
            log::error!("modem: cannot send ESC: {e:?}");
        }
        if port.probe() {
            log::info!("modem: port open, modem answers");
            return Some(port);
        }
        if port.press() {
            log::info!("modem: silent, PWRKEY pressed, waiting for it to boot");
            let end = Instant::now() + BOOT_WAIT;
            while Instant::now() < end {
                if port.probe() {
                    log::info!("modem: switched on, answers");
                    return Some(port);
                }
            }
        }
        log::warn!("modem: no OK to ATE0, modem off or broken (port kept open)");
        Some(port)
    }

    /// Send `ATE0` (echo off doubles as "are you there") and wait [`PROBE_WAIT`] for `OK`.
    fn probe(&mut self) -> bool {
        let mut buf = [0u8; 8];
        match echo_off(&mut buf) {
            Ok(bytes) => {
                if let Err(e) = self.write_all(bytes) {
                    log::error!("modem: cannot switch the echo off: {e:?}");
                }
            }
            Err(e) => log::error!("modem: {e:?}"),
        }
        self.wait_ok(PROBE_WAIT)
    }

    /// Hold PWRKEY low for [`PRESS`]. `false` when there is no pin or it cannot switch.
    fn press(&mut self) -> bool {
        let Some(pin) = self.pwrkey.as_mut() else {
            return false;
        };
        let pressed = pin.set_level(Level::from(PWRKEY_ACTIVE_HIGH));
        std::thread::sleep(PRESS);
        // Release in any case: a key held 2.5 s switches the modem off again.
        let released = pin.set_level(Level::from(!PWRKEY_ACTIVE_HIGH));
        match pressed.and(released) {
            Ok(()) => true,
            Err(e) => {
                log::error!("modem: PWRKEY press: {e:?}");
                false
            }
        }
    }

    /// Write `cmd`. `position` is the incident's last fix, used in SMS bodies.
    pub fn send(&mut self, cmd: Command, position: Option<Position>) -> Result<(), SendError> {
        let mut buf = [0u8; 256];
        let bytes = encode(&mut buf, cmd, self.to, &DEFAULT_SMS_TEXTS, position)
            .map_err(SendError::Encode)?;
        self.write_all(bytes)
    }

    /// Switch GNSS off after the sequence (it never does that itself). The `OK` arrives when no
    /// sequence runs and is ignored.
    pub fn gnss_off(&mut self) {
        let mut buf = [0u8; 20];
        let result = match gnss_power(&mut buf, false) {
            Ok(bytes) => self.write_all(bytes),
            Err(e) => Err(SendError::Encode(e)),
        };
        if let Err(e) = result {
            log::error!("modem: cannot switch GNSS off: {e:?}");
        }
    }

    /// Read what has arrived, without waiting, and hand every piece to `f`.
    pub fn read(&mut self, mut f: impl FnMut(Chunk<'_>)) {
        let mut buf = [0u8; 64];
        loop {
            let n = match self.uart.read(&mut buf, NON_BLOCK) {
                Ok(n) => n,
                Err(e) => {
                    log::error!("modem: UART read: {e:?}");
                    return;
                }
            };
            if n == 0 {
                return;
            }
            for &b in &buf[..n] {
                if let Some(chunk) = self.lines.push(b) {
                    if let Chunk::Line(line) = chunk {
                        log::debug!("modem: <- {}", String::from_utf8_lossy(line));
                    }
                    f(chunk);
                }
            }
        }
    }

    /// Poll for an `OK` for up to `wait`; other lines are dropped (nothing runs at boot).
    fn wait_ok(&mut self, wait: Duration) -> bool {
        let end = Instant::now() + wait;
        let mut ok = false;
        while !ok && Instant::now() < end {
            self.read(|chunk| ok |= classify(chunk) == Some(Event::Final(FinalResult::Ok)));
            std::thread::sleep(Duration::from_millis(20));
        }
        ok
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        match self.uart.write(bytes) {
            Ok(n) if n == bytes.len() => Ok(()),
            Ok(_) => Err(SendError::Uart(None)),
            Err(e) => Err(SendError::Uart(Some(e))),
        }
    }
}
