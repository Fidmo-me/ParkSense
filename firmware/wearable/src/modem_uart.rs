// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19, PWRKEY and MODEM_PWR the same day); the team must
// review it.
//! The A7670E modem on a UART: writes the commands of the emergency sequence and turns the
//! replies into events (`parksense_core::atlink`).
//!
//! The modem is used only when the relative's number was given at build time:
//! `PARKSENSE_SMS_TO=+7XXXXXXXXXX cargo build`. The number stays out of the repository, and
//! without it the UART, PWRKEY and MODEM_PWR pins are not touched at all (the modem stays
//! unpowered: R2 holds the switch off, `docs/hardware/power.md`).
//!
//! Power, PWRKEY and the boot probe follow `parksense_core::modemsupply` step by step
//! ([`ModemPort::apply`]), so nothing here waits: the modem is switched on at boot and again
//! each time the charger is unplugged (decision 24).
//!
//! NOT VERIFIED on the board:
//! - pins: GPIO17 (TX to the modem RX) and GPIO18 (RX from the modem TX) are placeholders until
//!   the team fixes the wiring;
//! - logic level: A76xx pins may be 1.8 V (docs/bom.md, item 3). Without a level shifter the
//!   modem board must NOT be wired to the ESP32 directly;
//! - 115200 baud, the A76XX default as far as we know;
//! - `MODEM_PWR` (placeholder GPIO10): pin high = modem powered through 2N7002 and AO3401A
//!   (`docs/hardware/power.md`). While unpowered, TX and RX are floating inputs, so the ESP32 does
//!   not back-power the modem through its UART pins;
//! - power-up through PWRKEY (one press of `modemsupply::PRESS_MS` after every power-on, then
//!   probes for up to `modemsupply::BOOT_WAIT_MS`). PWRKEY is pulled up to
//!   VBAT inside the module (50 kOhm, Hardware Design V1.03 p. 18, read by an AI subagent from a
//!   Waveshare mirror of the SIMCom PDF, see `docs/research/modem-at-check.md`), above the ESP32 pin limit, so the pin drives it through an NPN
//!   transistor: pin high = PWRKEY low ([`PWRKEY_ACTIVE_HIGH`], decision of the AI, the team
//!   fixes the circuit; breakout boards may already invert it). Placeholder pin GPIO6;
//! - a modem that still does not answer keeps the port open and logs a warning. A dead modem
//!   then makes a bench fall run through every timeout: about 16 minutes with the default
//!   `SequenceConfig`, new falls are ignored meanwhile.

use parksense_core::atlink::{encode, Chunk, LineSplitter, DEFAULT_SMS_TEXTS};
use parksense_core::modem::{
    cs_registration, echo_off, eps_registration, gnss_power, Command, PhoneNumber, Position,
    SMS_CANCEL,
};
use parksense_core::modemsupply::SupplyOut;
use parksense_core::netcheck::Query;

use esp_idf_svc::hal::delay::NON_BLOCK;
use esp_idf_svc::hal::gpio::{AnyIOPin, Level, Output, Pin, PinDriver};
use esp_idf_svc::hal::uart::{config::Config, Uart, UartDriver};
use esp_idf_svc::hal::units::Hertz;
use esp_idf_svc::sys::{
    esp, gpio_mode_t_GPIO_MODE_INPUT, gpio_pull_mode_t_GPIO_FLOATING, gpio_set_direction,
    gpio_set_pull_mode, uart_flush_input, uart_set_pin, EspError, UART_PIN_NO_CHANGE,
};

/// The relative's number, from the build environment.
const SMS_TO: Option<&str> = option_env!("PARKSENSE_SMS_TO");
/// Baud rate [НЕ ПРОВЕРЕНО НА МОДЕМЕ].
const BAUD: u32 = 115_200;
/// Longest reply line kept; `+CGNSSINFO:` lines are about 100 bytes.
const LINE_MAX: usize = 160;
/// Software receive buffer. The loop reads every 50 ms (about 575 bytes at 115200 baud) and
/// may stall longer while the flash erases, so keep a margin.
const RX_BUFFER: usize = 1024;
/// The pin level that pulls PWRKEY low (through an NPN transistor). NOT VERIFIED on the board.
/// Only for the NPN circuit: the pin stays at "released" while the modem is unpowered, which with
/// the NPN is low (transistor off). Wired directly, released would be 3.3 V and would feed the
/// unpowered modem through its 50 kOhm PWRKEY pull-up: then float the pin in `unpower` instead.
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
    /// `MODEM_PWR`, high = modem powered.
    power: Option<PinDriver<'static, Output>>,
    /// GPIO numbers of TX and RX, to float them while the modem is unpowered.
    tx_gpio: i32,
    rx_gpio: i32,
    /// UART pins connected and `MODEM_PWR` high.
    powered: bool,
    /// ESC already sent since power-on.
    escaped: bool,
}

impl ModemPort {
    /// Open the port with the modem unpowered; [`ModemPort::apply`] switches it on. `None`
    /// (logged) when no number was given at build time, the number is invalid or the UART does
    /// not start. Does not wait.
    pub fn open(
        uart: impl Uart + 'static,
        tx: AnyIOPin<'static>,
        rx: AnyIOPin<'static>,
        pwrkey: AnyIOPin<'static>,
        modem_pwr: AnyIOPin<'static>,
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
        let (tx_gpio, rx_gpio) = (i32::from(tx.pin()), i32::from(rx.pin()));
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
        let pwrkey = output("PWRKEY", pwrkey, Level::from(!PWRKEY_ACTIVE_HIGH));
        let power = output("MODEM_PWR", modem_pwr, Level::Low);
        let mut port = Self {
            uart,
            lines: LineSplitter::new(),
            to,
            pwrkey,
            power,
            tx_gpio,
            rx_gpio,
            powered: true,
            escaped: false,
        };
        // The UART driver made TX an output: float it before anything else.
        port.unpower();
        log::info!("modem: port open, modem unpowered until the supply steps switch it on");
        Some(port)
    }

    /// Follow one pass of `parksense_core::modemsupply`: power, PWRKEY and the probe.
    pub fn apply(&mut self, out: SupplyOut) {
        if out.power && !self.powered {
            self.power_up();
        } else if !out.power && self.powered {
            self.unpower();
        }
        if let Some(pin) = self.pwrkey.as_mut() {
            let level = Level::from(out.key_down == PWRKEY_ACTIVE_HIGH);
            if let Err(e) = pin.set_level(level) {
                log::error!("modem: PWRKEY: {e:?}");
            }
        }
        if out.probe {
            self.probe();
        }
    }

    /// `MODEM_PWR` high, then connect the UART pins again.
    fn power_up(&mut self) {
        if let Some(pin) = self.power.as_mut() {
            if let Err(e) = pin.set_high() {
                log::error!("modem: MODEM_PWR on: {e:?}");
            }
        }
        // SAFETY: plain ESP-IDF call on the port and pins this driver owns.
        let attached = esp!(unsafe {
            uart_set_pin(
                self.uart.port(),
                self.tx_gpio,
                self.rx_gpio,
                UART_PIN_NO_CHANGE,
                UART_PIN_NO_CHANGE,
            )
        });
        if let Err(e) = attached {
            log::error!("modem: UART pins: {e:?}");
        }
        // Drop the noise the floating RX left in the driver buffer.
        // SAFETY: plain ESP-IDF call on the port this driver owns.
        if let Err(e) = esp!(unsafe { uart_flush_input(self.uart.port()) }) {
            log::error!("modem: UART flush: {e:?}");
        }
        self.lines = LineSplitter::new();
        self.escaped = false;
        self.powered = true;
        log::info!("modem: powered, pressing PWRKEY");
    }

    /// Float TX and RX first (no back-powering), then `MODEM_PWR` low.
    fn unpower(&mut self) {
        for gpio in [self.tx_gpio, self.rx_gpio] {
            // SAFETY: plain ESP-IDF calls on pins this driver owns; the UART stays installed
            // and `power_up` routes the pins back to it.
            let floated = esp!(unsafe { gpio_set_direction(gpio, gpio_mode_t_GPIO_MODE_INPUT) })
                .and_then(|()| {
                    esp!(unsafe { gpio_set_pull_mode(gpio, gpio_pull_mode_t_GPIO_FLOATING) })
                });
            if let Err(e) = floated {
                log::error!("modem: cannot float GPIO{gpio}: {e:?}");
            }
        }
        if let Some(pin) = self.power.as_mut() {
            if let Err(e) = pin.set_low() {
                log::error!("modem: MODEM_PWR off: {e:?}");
            }
        }
        self.powered = false;
        log::info!("modem: unpowered");
    }

    /// Send `ATE0` (echo off doubles as "are you there"); the `OK` comes back through
    /// [`ModemPort::read`]. The first probe after power-on starts with ESC: should the modem have
    /// kept power through an ESP32 reboot at the `>` prompt of an SMS, `ATE0` would become SMS
    /// text (ESC cancels that SMS, as `Command::SmsCancel` does).
    fn probe(&mut self) {
        if !self.escaped {
            self.escaped = true;
            if let Err(e) = self.write_all(&[SMS_CANCEL]) {
                log::error!("modem: cannot send ESC: {e:?}");
            }
        }
        let mut buf = [0u8; 8];
        match echo_off(&mut buf) {
            Ok(bytes) => {
                if let Err(e) = self.write_all(bytes) {
                    log::error!("modem: cannot switch the echo off: {e:?}");
                }
            }
            Err(e) => log::error!("modem: {e:?}"),
        }
    }

    /// Write `cmd`. `position` is the incident's last fix, used in SMS bodies.
    pub fn send(&mut self, cmd: Command, position: Option<Position>) -> Result<(), SendError> {
        let mut buf = [0u8; 256];
        let bytes = encode(&mut buf, cmd, self.to, &DEFAULT_SMS_TEXTS, position)
            .map_err(SendError::Encode)?;
        self.write_all(bytes)
    }

    /// Ask for the network registration (decision 44); the answer comes through
    /// [`ModemPort::read`] and goes to `parksense_core::netcheck::NetCheck::line`.
    pub fn query(&mut self, q: Query) {
        let mut buf = [0u8; 12];
        let bytes = match q {
            Query::Creg => cs_registration(&mut buf),
            Query::Cereg => eps_registration(&mut buf),
        };
        let result = match bytes {
            Ok(bytes) => self.write_all(bytes),
            Err(e) => Err(SendError::Encode(e)),
        };
        if let Err(e) = result {
            log::error!("modem: cannot ask for registration: {e:?}");
        }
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

    /// Read what has arrived, without waiting, and hand every piece to `f`. Nothing while
    /// unpowered (floating RX gives noise).
    pub fn read(&mut self, mut f: impl FnMut(Chunk<'_>)) {
        if !self.powered {
            return;
        }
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

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        match self.uart.write(bytes) {
            Ok(n) if n == bytes.len() => Ok(()),
            Ok(_) => Err(SendError::Uart(None)),
            Err(e) => Err(SendError::Uart(Some(e))),
        }
    }
}

/// An output pin at `level`, or `None` (logged).
fn output(name: &str, pin: AnyIOPin<'static>, level: Level) -> Option<PinDriver<'static, Output>> {
    let mut pin = PinDriver::output(pin)
        .inspect_err(|e| log::error!("modem: {name} pin: {e:?}"))
        .ok()?;
    pin.set_level(level)
        .inspect_err(|e| log::error!("modem: {name} pin: {e:?}"))
        .ok()?;
    Some(pin)
}
