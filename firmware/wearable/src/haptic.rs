// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review it.
//! DRV2605L vibration driver: sends the register writes of `parksense_core::haptic` over the
//! shared I2C bus.
//!
//! [Prototype] NOT VERIFIED on the board: the breakout's EN pin, and whether the chosen ROM
//! effect is felt through the belt. If the chip does not identify itself at boot, the belt
//! carries on without vibration (logged): sound and light still run. During the countdown a
//! failed pulse is logged once, not on every pulse.

use parksense_core::haptic::{self, Effect, Write};

use esp_idf_svc::hal::delay::TickType;
use esp_idf_svc::sys::EspError;

use crate::bus::Bus;

/// Timeout of one transaction. A write is 2 bytes, about 0.2 ms at 100 kHz.
const TIMEOUT: TickType = TickType::new_millis(10);
/// Effect of one countdown pulse (decision of the AI, team to check on the motor).
const PULSE: Effect = Effect::StrongClick;

/// The vibration driver.
pub struct Haptic {
    bus: Bus,
    /// Whether the last pulse failed, so a dead chip is logged once and not 40 times.
    failing: bool,
}

impl Haptic {
    /// Check that a DRV2605L answers and set it up. `None` (logged) if it does not.
    pub fn open(bus: Bus) -> Option<Self> {
        let mut status = [0u8; 1];
        let read = bus.borrow_mut().write_read(
            haptic::ADDRESS,
            &[haptic::REG_STATUS],
            &mut status,
            TIMEOUT.ticks(),
        );
        match read {
            Ok(()) if haptic::is_drv2605l(status[0]) => {}
            Ok(()) => {
                log::warn!(
                    "haptic: STATUS 0x{:02X} is not a DRV2605L (EN pin low?), no vibration",
                    status[0]
                );
                return None;
            }
            Err(e) => {
                log::warn!(
                    "haptic: no DRV2605L at 0x{:02X}: {e:?}, no vibration",
                    haptic::ADDRESS
                );
                return None;
            }
        }
        let mut driver = Self {
            bus,
            failing: false,
        };
        match driver.write_all(&haptic::INIT) {
            Ok(()) => {
                log::info!("haptic: DRV2605L ready");
                Some(driver)
            }
            Err(e) => {
                log::warn!("haptic: setup failed: {e:?}, no vibration");
                None
            }
        }
    }

    /// Start one pulse; it plays on its own.
    pub fn pulse(&mut self) {
        match self.write_all(&haptic::play(PULSE)) {
            Ok(()) => {
                if self.failing {
                    log::info!("haptic: pulses work again");
                }
                self.failing = false;
            }
            Err(e) => {
                if !self.failing {
                    log::error!("haptic: pulse failed: {e:?} (further failures not logged)");
                }
                self.failing = true;
            }
        }
    }

    fn write_all(&mut self, writes: &[Write]) -> Result<(), EspError> {
        let mut bus = self.bus.borrow_mut();
        for &(reg, value) in writes {
            bus.write(haptic::ADDRESS, &[reg, value], TIMEOUT.ticks())?;
        }
        Ok(())
    }
}
