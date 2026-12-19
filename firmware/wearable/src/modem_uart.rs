// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review it.
//! The A7670E modem on a UART: writes the commands of the emergency sequence and turns the
//! replies into events (`parksense_core::atlink`).
//!
//! The modem is used only when the relative's number was given at build time:
//! `PARKSENSE_SMS_TO=+7XXXXXXXXXX cargo build`. The number stays out of the repository, and
//! without it the UART pins are not touched at all.
//!
//! NOT VERIFIED on the board:
//! - pins: GPIO17 (TX to the modem RX) and GPIO18 (RX from the modem TX) are placeholders until
//!   the team fixes the wiring;
//! - logic level: A76xx pins may be 1.8 V (docs/bom.md, item 3). Without a level shifter the
//!   modem board must NOT be wired to the ESP32 directly;
//! - 115200 baud, the A76XX default as far as we know;
//! - power-up: nothing switches the modem on (PWRKEY) yet, it must already be running. If it
//!   does not answer `AT` at boot, the port stays open (it may still be booting) and a warning
//!   is logged. A dead modem then makes a bench fall run through every timeout: about 16
//!   minutes with the default `SequenceConfig`, new falls are ignored meanwhile.

use parksense_core::atlink::{classify, encode, Chunk, LineSplitter, DEFAULT_SMS_TEXTS};
use parksense_core::modem::{
    echo_off, gnss_power, Command, Event, FinalResult, PhoneNumber, Position,
};
use std::time::{Duration, Instant};

use esp_idf_svc::hal::delay::NON_BLOCK;
use esp_idf_svc::hal::gpio::AnyIOPin;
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
/// How long to wait for the `OK` to the boot probe.
const PROBE_WAIT: Duration = Duration::from_secs(1);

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
}

impl ModemPort {
    /// Open the port and switch the command echo off. `None` (logged) when no number was
    /// given at build time, the number is invalid or the UART does not start.
    pub fn open(
        uart: impl Uart + 'static,
        tx: AnyIOPin<'static>,
        rx: AnyIOPin<'static>,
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
        let mut port = Self {
            uart,
            lines: LineSplitter::new(),
            to,
        };
        // Echo off doubles as the "are you there" probe.
        let mut buf = [0u8; 8];
        match echo_off(&mut buf) {
            Ok(bytes) => {
                if let Err(e) = port.write_all(bytes) {
                    log::error!("modem: cannot switch the echo off: {e:?}");
                }
            }
            Err(e) => log::error!("modem: {e:?}"),
        }
        if port.wait_ok(PROBE_WAIT) {
            log::info!("modem: port open, modem answers");
        } else {
            log::warn!("modem: no OK to ATE0, modem off or still booting (port kept open)");
        }
        Some(port)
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
