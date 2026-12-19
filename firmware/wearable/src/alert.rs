// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review it.
//! Buzzer, LED and vibration of the fall incident, as `parksense_core::signal` says.
//!
//! [Prototype] The buzzer is the active 3 V one (BOM item 13): a high pin sounds it, no PWM.
//! Pins are placeholders (GPIO4 buzzer, GPIO5 LED), the team picks the real ones; NOT VERIFIED
//! on our board, nor whether the buzzer needs a transistor (its current is not checked against
//! the GPIO limit). A pin that fails to set up is logged and left out: the incident still runs.

use esp_idf_svc::hal::gpio::{AnyIOPin, Level, Output, PinDriver};
use parksense_core::incident::Phase;
use parksense_core::signal::{Output as Lights, Signal};

use crate::haptic::Haptic;

/// One output pin, if it set up.
type Pin = Option<PinDriver<'static, Output>>;

/// The buzzer, the LED and their pattern.
pub struct Alert {
    signal: Signal,
    buzzer: Pin,
    led: Pin,
    /// The vibration driver, if it answered at boot.
    haptic: Option<Haptic>,
    /// What the outputs were last set to, so they are written only on change.
    last: Lights,
}

impl Alert {
    /// Set up both pins low.
    pub fn new(
        countdown_ms: u32,
        buzzer: AnyIOPin<'static>,
        led: AnyIOPin<'static>,
        haptic: Option<Haptic>,
    ) -> Self {
        let mut alert = Self {
            signal: Signal::new(countdown_ms),
            buzzer: output("buzzer", buzzer),
            led: output("led", led),
            haptic,
            last: Lights::default(),
        };
        alert.write(Lights::default(), true);
        alert
    }

    /// Run once per loop after the incident tick, with the same `dt_ms`.
    pub fn update(&mut self, phase: Phase, cancel_pressed: bool, dt_ms: u32) {
        let out = self.signal.update(phase, cancel_pressed, dt_ms);
        self.write(out, false);
    }

    fn write(&mut self, out: Lights, force: bool) {
        if force || out.buzzer != self.last.buzzer {
            set("buzzer", &mut self.buzzer, out.buzzer);
        }
        if force || out.led != self.last.led {
            set("led", &mut self.led, out.led);
        }
        if out.vibrate && !self.last.vibrate {
            if let Some(haptic) = self.haptic.as_mut() {
                haptic.pulse();
            }
        }
        self.last = out;
    }
}

fn output(name: &str, pin: AnyIOPin<'static>) -> Pin {
    match PinDriver::output(pin) {
        Ok(pin) => Some(pin),
        Err(e) => {
            log::error!("{name}: cannot set up: {e:?}");
            None
        }
    }
}

fn set(name: &str, pin: &mut Pin, on: bool) {
    if let Some(pin) = pin {
        if let Err(e) = pin.set_level(Level::from(on)) {
            log::error!("{name}: cannot switch: {e:?}");
        }
    }
}
