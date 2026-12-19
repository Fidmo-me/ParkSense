// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review it.
//! The I2C bus shared by the vibration driver and, later, the IMU.
//!
//! The main loop runs on one task, so a plain `Rc<RefCell<_>>` is enough: each driver borrows
//! the bus for one transaction and gives it back.
//!
//! [Prototype] Placeholder pins (GPIO8 SDA, GPIO9 SCL) and 100 kHz: NOT VERIFIED on our board,
//! nor whether the breakouts carry the pull-ups the bus needs.

use std::cell::RefCell;
use std::rc::Rc;

use esp_idf_svc::hal::gpio::AnyIOPin;
use esp_idf_svc::hal::i2c::{I2c, I2cConfig, I2cDriver};
use esp_idf_svc::hal::units::Hertz;

/// Bus speed: standard mode, the safe choice on a breadboard.
const BAUD: u32 = 100_000;

/// A handle to the shared bus.
pub type Bus = Rc<RefCell<I2cDriver<'static>>>;

/// Start the bus. `None` (logged) if the driver does not start.
pub fn open(
    i2c: impl I2c + 'static,
    sda: AnyIOPin<'static>,
    scl: AnyIOPin<'static>,
) -> Option<Bus> {
    let config = I2cConfig::new().baudrate(Hertz(BAUD));
    match I2cDriver::new(i2c, sda, scl, &config) {
        Ok(driver) => Some(Rc::new(RefCell::new(driver))),
        Err(e) => {
            log::error!("i2c: bus does not start: {e:?}");
            None
        }
    }
}
