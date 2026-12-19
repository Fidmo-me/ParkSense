// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-15); the team must review and understand it before use.
//! Power rules of the belt module (see `docs/hardware/power.md` and decision 24 in
//! `docs/decisions.md`): battery voltage from the resistor divider, a debounced "charger
//! connected" input, and the interlock that keeps the modem unpowered while charging.

/// Resistor divider from a voltage source to an ADC pin: `pin = source * bottom / (top + bottom)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Divider {
    top_ohm: u32,
    bottom_ohm: u32,
}

/// Battery divider of the belt: 220 kOhm + 220 kOhm (`docs/hardware/power.md`, R5/R6).
pub const BELT_BATTERY_DIVIDER: Divider = Divider {
    top_ohm: 220_000,
    bottom_ohm: 220_000,
};

impl Divider {
    /// `None` if either resistor is 0.
    pub const fn new(top_ohm: u32, bottom_ohm: u32) -> Option<Self> {
        if top_ohm == 0 || bottom_ohm == 0 {
            return None;
        }
        Some(Self {
            top_ohm,
            bottom_ohm,
        })
    }

    /// Source voltage in mV for a pin voltage in mV, rounded to the nearest mV.
    pub fn source_mv(&self, pin_mv: u32) -> u32 {
        let total = self.top_ohm as u64 + self.bottom_ohm as u64;
        let bottom = self.bottom_ohm as u64;
        let mv = (pin_mv as u64 * total + bottom / 2) / bottom;
        u32::try_from(mv).unwrap_or(u32::MAX)
    }
}

/// Battery voltage in mV from a burst of ADC readings at the pin (mV, already calibrated):
/// sort, drop the lowest and the highest quarter (spikes from the modem or the motor), average
/// the rest, then undo `divider`. `None` for an empty burst.
pub fn battery_mv(divider: &Divider, pin_mv: &mut [u16]) -> Option<u32> {
    if pin_mv.is_empty() {
        return None;
    }
    pin_mv.sort_unstable();
    let cut = pin_mv.len() / 4;
    let kept = &pin_mv[cut..pin_mv.len() - cut];
    let sum: u32 = kept.iter().map(|&v| u32::from(v)).sum();
    let n = kept.len() as u32;
    Some(divider.source_mv((sum + n / 2) / n))
}

/// A boolean input that changes only after `needed` equal readings in a row.
#[derive(Debug, Clone, Copy)]
pub struct Debounce {
    stable: bool,
    candidate: bool,
    count: u8,
    needed: u8,
}

impl Debounce {
    /// `needed` is clamped to at least 1.
    pub const fn new(initial: bool, needed: u8) -> Self {
        Self {
            stable: initial,
            candidate: initial,
            count: 0,
            needed: if needed == 0 { 1 } else { needed },
        }
    }

    pub const fn value(&self) -> bool {
        self.stable
    }

    /// Feed one raw reading; returns the debounced value.
    pub fn update(&mut self, raw: bool) -> bool {
        if raw == self.stable {
            self.count = 0;
            self.candidate = raw;
            return self.stable;
        }
        if raw == self.candidate {
            self.count = self.count.saturating_add(1);
        } else {
            self.candidate = raw;
            self.count = 1;
        }
        if self.count >= self.needed {
            self.stable = raw;
            self.count = 0;
        }
        self.stable
    }
}

/// What the firmware should do with the modem power switch (AO3401A, `MODEM_PWR` pin).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModemSwitch {
    /// Drive `MODEM_PWR` high.
    pub on: bool,
    /// The modem was requested but the charger is connected and no incident runs (decision 24).
    pub blocked_by_charger: bool,
}

/// Decision 24: while the charger is connected the modem stays unpowered, whatever is asked.
/// Nobody wears the belt on charge; the price is that no emergency call is possible then.
///
/// Exception, decisions 26 and 28: `incident_active` = a fall was detected WITHOUT the charger and
/// its countdown or emergency sequence is not over yet. Then the alarm wins and the modem stays
/// powered even if the charger is plugged in meanwhile. A fall is not handled while charging, so
/// no new incident starts on charge.
///
/// `charger_connected` must cover BOTH chargers: the TP4056 input (`USB_DET`) and the XIAO's
/// own USB port (`XIAO_USB_DET`), each through its own `Debounce`, OR-ed together
/// (`docs/hardware/power.md`). Before switching the modem off, put the UART pins to the modem
/// into input mode so they do not back-power it.
pub const fn modem_switch(
    charger_connected: bool,
    modem_requested: bool,
    incident_active: bool,
) -> ModemSwitch {
    let blocked = charger_connected && !incident_active;
    ModemSwitch {
        on: modem_requested && !blocked,
        blocked_by_charger: modem_requested && blocked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_mv_drops_spikes_and_doubles() {
        let mut burst = [1900, 1901, 1899, 1900, 50, 3000, 1900, 1900];
        assert_eq!(battery_mv(&BELT_BATTERY_DIVIDER, &mut burst), Some(3800));
        let mut one = [2000];
        assert_eq!(battery_mv(&BELT_BATTERY_DIVIDER, &mut one), Some(4000));
        assert_eq!(battery_mv(&BELT_BATTERY_DIVIDER, &mut []), None);
    }

    #[test]
    fn battery_mv_rounds_the_average() {
        // 1900 and 1901 average to 1900.5 -> 1901 at the pin -> 3802 mV
        let mut burst = [1900, 1901];
        assert_eq!(battery_mv(&BELT_BATTERY_DIVIDER, &mut burst), Some(3802));
    }

    #[test]
    fn divider_rejects_zero_resistors() {
        assert!(Divider::new(0, 100).is_none());
        assert!(Divider::new(100, 0).is_none());
        assert!(Divider::new(100, 100).is_some());
    }

    #[test]
    fn belt_divider_doubles_the_pin_voltage() {
        // power.md: 4.2 V -> 2.10 V and 3.4 V -> 1.70 V at the pin
        assert_eq!(BELT_BATTERY_DIVIDER.source_mv(2100), 4200);
        assert_eq!(BELT_BATTERY_DIVIDER.source_mv(1700), 3400);
        assert_eq!(BELT_BATTERY_DIVIDER.source_mv(0), 0);
    }

    #[test]
    fn unequal_divider_and_rounding() {
        // USB detect divider 47k / 68k: 5000 mV -> 2957 mV at the pin
        let d = Divider::new(47_000, 68_000).unwrap();
        assert_eq!(d.source_mv(2957), 5001); // 2957 * 115 / 68 = 5000.8 -> 5001 (nearest)
        assert_eq!(d.source_mv(3100), 5243); // 5242.6 -> 5243
    }

    #[test]
    fn divider_does_not_overflow_on_large_values() {
        let d = Divider::new(4_000_000_000, 1).unwrap();
        assert_eq!(d.source_mv(1), 4_000_000_001);
        assert_eq!(d.source_mv(2), u32::MAX); // 8e9 saturates instead of wrapping
    }

    #[test]
    fn debounce_needs_consecutive_equal_readings() {
        let mut d = Debounce::new(false, 3);
        assert!(!d.update(true));
        assert!(!d.update(true));
        assert!(d.update(true)); // third in a row
        assert!(d.value());
    }

    #[test]
    fn debounce_ignores_a_glitch() {
        let mut d = Debounce::new(false, 3);
        d.update(true);
        d.update(true);
        assert!(!d.update(false)); // glitch resets the count
        assert!(!d.update(true));
        assert!(!d.update(true));
        assert!(d.update(true));
    }

    #[test]
    fn debounce_goes_back_down_the_same_way() {
        let mut d = Debounce::new(true, 2);
        assert!(d.update(false));
        assert!(!d.update(false));
    }

    #[test]
    fn debounce_with_needed_zero_behaves_like_one() {
        let mut d = Debounce::new(false, 0);
        assert!(d.update(true));
        assert!(!d.update(false));
    }

    #[test]
    fn modem_is_on_only_when_requested_and_not_charging() {
        assert_eq!(
            modem_switch(false, true, false),
            ModemSwitch {
                on: true,
                blocked_by_charger: false
            }
        );
        assert_eq!(
            modem_switch(false, false, false),
            ModemSwitch {
                on: false,
                blocked_by_charger: false
            }
        );
    }

    #[test]
    fn charger_blocks_the_modem_and_says_so() {
        assert_eq!(
            modem_switch(true, true, false),
            ModemSwitch {
                on: false,
                blocked_by_charger: true
            }
        );
        assert_eq!(
            modem_switch(true, false, false),
            ModemSwitch {
                on: false,
                blocked_by_charger: false
            }
        );
    }

    #[test]
    fn a_running_incident_keeps_the_modem_on_despite_the_charger() {
        // decision 26: once a fall was detected without the charger, plugging it in does not stop
        // the alarm; the modem stays powered until the incident is over
        assert_eq!(
            modem_switch(true, true, true),
            ModemSwitch {
                on: true,
                blocked_by_charger: false
            }
        );
        assert_eq!(
            modem_switch(false, true, true),
            ModemSwitch {
                on: true,
                blocked_by_charger: false
            }
        );
        // the incident alone does not switch the modem on
        assert_eq!(
            modem_switch(true, false, true),
            ModemSwitch {
                on: false,
                blocked_by_charger: false
            }
        );
    }
}
