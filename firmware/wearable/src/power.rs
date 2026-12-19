// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19, charger interlock the same day); the
// team must review it.
//! Battery voltage and charger inputs of the belt (`docs/hardware/power.md`).
//!
//! - `VBAT_SENSE`: the battery through the R5/R6 divider (half) on an ADC1 pin, 12 dB attenuation,
//!   curve-fitting calibration of the chip (without calibration eFuses: raw conversion, logged,
//!   less accurate). A burst of readings is trimmed and averaged
//!   (`parksense_core::power::battery_mv`). That removes single bad readings, not a sag: the burst
//!   takes under a millisecond, so a modem transmission or the motor would pull all of it down.
//!   The caller therefore does not measure during a fall alarm.
//! - `USB_DET` (TP4056 input) and `XIAO_USB_DET` (the XIAO's own USB): digital inputs with
//!   their external dividers, no internal pull (a pull-down would drag the divider output below
//!   the input-high threshold). Debounced; the charger counts as connected if either is high.
//!
//! [Prototype] Placeholder pins: GPIO1 (ADC1 channel 0 on ESP32-S3) for `VBAT_SENSE`, GPIO2 and
//! GPIO7 for the charger inputs; the team picks the real ones. NOT VERIFIED on our board: the
//! divider values, the ADC accuracy at 1.7-2.1 V.
//!
//! The charger inputs drive the modem interlock of decision 24 (`crate::fall`). An input without
//! its divider floats and may show a charger that is not there, which would switch the modem off
//! and ignore falls. So until the team solders both dividers and sets [`CHARGER_SENSE_WIRED`],
//! the inputs are only logged and the belt counts as off the charger: a mistake then costs the
//! charging cut-off, never the emergency SMS (decision of the AI).

use esp_idf_svc::hal::adc::attenuation::DB_12;
use esp_idf_svc::hal::adc::oneshot::config::{AdcChannelConfig, Calibration};
use esp_idf_svc::hal::adc::oneshot::{AdcChannelDriver, AdcDriver};
use esp_idf_svc::hal::adc::{ADC1, ADCU1};
use esp_idf_svc::hal::gpio::{ADCPin, AnyIOPin, Gpio1, Input, PinDriver, Pull};
use parksense_core::power::{battery_mv, Debounce, BELT_BATTERY_DIVIDER};

/// Both charger dividers (R3/R4, R9/R10) are soldered to the pins: only then the charger
/// inputs count. NOT the case on the bench yet.
const CHARGER_SENSE_WIRED: bool = false;

/// Readings per battery measurement.
const BURST: usize = 16;
/// Equal readings in a row before a charger input changes (at 50 ms per loop pass, 150 ms).
const DEBOUNCE: u8 = 3;

type VbatChannel =
    AdcChannelDriver<'static, <Gpio1<'static> as ADCPin>::AdcChannel, AdcDriver<'static, ADCU1>>;

/// One charger input, left out if its pin failed to set up.
struct Detect {
    name: &'static str,
    pin: Option<PinDriver<'static, Input>>,
    state: Debounce,
}

impl Detect {
    fn open(name: &'static str, pin: AnyIOPin<'static>) -> Self {
        let pin = PinDriver::input(pin, Pull::Floating)
            .inspect_err(|e| log::error!("power: {name} input: {e:?}"))
            .ok();
        let initial = pin.as_ref().is_some_and(|p| p.is_high());
        Self {
            name,
            pin,
            state: Debounce::new(initial, DEBOUNCE),
        }
    }

    fn poll(&mut self) -> bool {
        let Some(pin) = self.pin.as_ref() else {
            return false;
        };
        let before = self.state.value();
        let now = self.state.update(pin.is_high());
        if now != before {
            log::info!("power: {} {}", self.name, if now { "high" } else { "low" });
        }
        now
    }
}

/// Battery and charger state.
pub struct Power {
    vbat: Option<VbatChannel>,
    usb: Detect,
    xiao_usb: Detect,
}

impl Power {
    /// Set up the ADC and both inputs. A part that fails is logged and left out.
    pub fn open(
        adc: ADC1<'static>,
        vbat: Gpio1<'static>,
        usb_det: AnyIOPin<'static>,
        xiao_usb_det: AnyIOPin<'static>,
    ) -> Self {
        let config = |calibration| AdcChannelConfig {
            attenuation: DB_12,
            calibration,
            ..Default::default()
        };
        let vbat = match AdcDriver::new(adc)
            .and_then(|adc| AdcChannelDriver::new(adc, vbat, &config(Calibration::Curve)))
        {
            Ok(channel) => Some(channel),
            Err(e) => {
                // Most likely no calibration eFuses on this chip. Both drivers were dropped with
                // the error, so the ADC and the pin are free again.
                log::warn!("power: calibrated ADC failed ({e:?}), trying uncalibrated");
                // SAFETY: `adc` and `vbat` were moved into the failed attempt above and dropped
                // with it; nothing else owns ADC1 or GPIO1.
                let (adc, pin) = unsafe { (ADC1::steal(), Gpio1::steal()) };
                AdcDriver::new(adc)
                    .and_then(|adc| AdcChannelDriver::new(adc, pin, &config(Calibration::None)))
                    .inspect_err(|e| log::error!("power: battery ADC: {e:?}"))
                    .ok()
            }
        };
        if !CHARGER_SENSE_WIRED {
            log::warn!("power: charger inputs only logged, CHARGER_SENSE_WIRED is off");
        }
        Self {
            vbat,
            usb: Detect::open("USB_DET", usb_det),
            xiao_usb: Detect::open("XIAO_USB_DET", xiao_usb_det),
        }
    }

    /// Battery voltage in mV, `None` (logged) if the ADC is missing or a read fails. Blocks for
    /// the burst, well under a millisecond.
    pub fn battery_mv(&mut self) -> Option<u32> {
        let Some(vbat) = self.vbat.as_mut() else {
            log::warn!("power: no battery ADC");
            return None;
        };
        let mut burst = [0u16; BURST];
        for reading in burst.iter_mut() {
            match vbat.read() {
                Ok(mv) => *reading = mv,
                Err(e) => {
                    log::error!("power: battery read failed: {e:?}");
                    return None;
                }
            }
        }
        battery_mv(&BELT_BATTERY_DIVIDER, &mut burst)
    }

    /// Call each loop pass. `true` while a charger is connected to either input (debounced) and
    /// [`CHARGER_SENSE_WIRED`] is set; changes go to the log in any case.
    pub fn charger_connected(&mut self) -> bool {
        // Both inputs are polled every pass, so both debouncers stay current.
        let usb = self.usb.poll();
        let xiao = self.xiao_usb.poll();
        CHARGER_SENSE_WIRED && (usb || xiao)
    }
}
