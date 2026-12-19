// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review and understand it before use.
//! Modem supply of the belt: when to power the modem through the AO3401A switch (`MODEM_PWR`),
//! when to press PWRKEY and when to ask "are you there", without ever waiting inside the loop.
//!
//! Decision 24: while a charger is connected and no fall incident runs, the modem stays
//! unpowered ([`crate::power::modem_switch`]). Otherwise the belt keeps it on, so an SMS can go out
//! without a cold start. Each time power comes back (at boot too) the steps are:
//!
//! 1. [`SupplyState::Settling`]: power on, wait [`SETTLE_MS`] for the supply to settle;
//! 2. [`SupplyState::Pressing`]: hold PWRKEY for [`PRESS_MS`] (a modem that is already on stays
//!    on, see `firmware/wearable/src/modem_uart.rs`);
//! 3. [`SupplyState::Booting`]: send a probe (`ATE0`) every [`PROBE_EVERY_MS`] until the caller
//!    reports an `OK` ([`ModemSupply::answered`]) or [`BOOT_WAIT_MS`] runs out;
//! 4. [`SupplyState::Ready`] or [`SupplyState::Silent`]. A silent modem stays powered: the
//!    emergency sequence still tries it and its commands time out.
//!
//! No probe goes out while the emergency sequence owns the line (`line_busy`: SMS, call, GPS).
//! The fall countdown does not count: a fall soon after power-up must not leave the echo on.
//! The sequence ignores modem events during the countdown, so a probe `OK` there is harmless.
//! Times are milliseconds of uptime (`u64`, no wrap in practice).

use crate::power::modem_switch;

/// Supply settling time after the switch closes. Decision of the AI, NOT VERIFIED on the board.
pub const SETTLE_MS: u64 = 500;
/// PWRKEY press, the same 1 s as `PRESS` in `firmware/wearable/src/modem_uart.rs`.
pub const PRESS_MS: u64 = 1_000;
/// How long to probe after the press (same margin as `BOOT_WAIT` in `modem_uart.rs`).
pub const BOOT_WAIT_MS: u64 = 15_000;
/// Gap between probes while booting.
pub const PROBE_EVERY_MS: u64 = 1_000;

/// Where the supply is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupplyState {
    /// Unpowered (charger connected, no incident).
    Off,
    /// Powered, waiting for the supply to settle.
    Settling,
    /// PWRKEY held.
    Pressing,
    /// Probing for an `OK`.
    Booting,
    /// The modem answered.
    Ready,
    /// No answer within [`BOOT_WAIT_MS`]; still powered.
    Silent,
}

/// What the firmware should do this pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupplyOut {
    /// Drive `MODEM_PWR` high and connect the UART pins. When `false`, the UART pins must be
    /// inputs, so they do not back-power the unpowered modem (`docs/hardware/power.md`).
    pub power: bool,
    /// Hold PWRKEY pressed.
    pub key_down: bool,
    /// Send one probe now.
    pub probe: bool,
}

/// The supply steps (see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModemSupply {
    state: SupplyState,
    /// End of the current timed step.
    until_ms: u64,
    /// Next probe while booting.
    next_probe_ms: u64,
}

impl Default for ModemSupply {
    fn default() -> Self {
        Self::new()
    }
}

impl ModemSupply {
    /// Unpowered; the first [`ModemSupply::tick`] starts the power-up unless a charger is seen.
    pub const fn new() -> Self {
        Self {
            state: SupplyState::Off,
            until_ms: 0,
            next_probe_ms: 0,
        }
    }

    /// Current step.
    pub const fn state(&self) -> SupplyState {
        self.state
    }

    /// Call every loop pass. `charger`: debounced, both charger inputs OR-ed. `incident_active`:
    /// a fall incident runs (countdown included). `line_busy`: the emergency sequence sends
    /// commands (after the countdown).
    pub fn tick(
        &mut self,
        now_ms: u64,
        charger: bool,
        incident_active: bool,
        line_busy: bool,
    ) -> SupplyOut {
        let wanted = modem_switch(charger, true, incident_active).on;
        if !wanted {
            self.state = SupplyState::Off;
        } else {
            self.advance(now_ms);
        }
        let probe =
            self.state == SupplyState::Booting && !line_busy && now_ms >= self.next_probe_ms;
        if probe {
            self.next_probe_ms = now_ms + PROBE_EVERY_MS;
        }
        SupplyOut {
            power: self.state != SupplyState::Off,
            key_down: self.state == SupplyState::Pressing,
            probe,
        }
    }

    /// The modem sent `OK` while the line was not busy. Counts only while booting.
    pub fn answered(&mut self) {
        if self.state == SupplyState::Booting {
            self.state = SupplyState::Ready;
        }
    }

    /// Step forward while power is wanted. A step that ends moves on in the same call, so after
    /// a long loop stall the next pass releases PWRKEY at once (the pin itself stays pressed
    /// during the stall: one longer than about 2.5 s would switch the modem off again).
    fn advance(&mut self, now_ms: u64) {
        loop {
            match self.state {
                SupplyState::Off => {
                    self.state = SupplyState::Settling;
                    self.until_ms = now_ms + SETTLE_MS;
                }
                SupplyState::Settling if now_ms >= self.until_ms => {
                    self.state = SupplyState::Pressing;
                    self.until_ms = now_ms + PRESS_MS;
                    return;
                }
                SupplyState::Pressing if now_ms >= self.until_ms => {
                    self.state = SupplyState::Booting;
                    self.until_ms = now_ms + BOOT_WAIT_MS;
                    self.next_probe_ms = now_ms;
                    return;
                }
                SupplyState::Booting if now_ms >= self.until_ms => {
                    self.state = SupplyState::Silent;
                    return;
                }
                _ => return,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFF: SupplyOut = SupplyOut {
        power: false,
        key_down: false,
        probe: false,
    };
    const POWERED: SupplyOut = SupplyOut {
        power: true,
        key_down: false,
        probe: false,
    };
    const PRESSED: SupplyOut = SupplyOut {
        power: true,
        key_down: true,
        probe: false,
    };
    const PROBE: SupplyOut = SupplyOut {
        power: true,
        key_down: false,
        probe: true,
    };

    /// Power-up with no charger from `t0` to the first probe; returns the time of that probe.
    fn power_up(s: &mut ModemSupply, t0: u64) -> u64 {
        assert_eq!(s.tick(t0, false, false, false), POWERED);
        assert_eq!(s.state(), SupplyState::Settling);
        assert_eq!(s.tick(t0 + SETTLE_MS - 1, false, false, false), POWERED);
        assert_eq!(s.tick(t0 + SETTLE_MS, false, false, false), PRESSED);
        assert_eq!(
            s.tick(t0 + SETTLE_MS + PRESS_MS - 1, false, false, false),
            PRESSED
        );
        let t = t0 + SETTLE_MS + PRESS_MS;
        assert_eq!(s.tick(t, false, false, false), PROBE);
        assert_eq!(s.state(), SupplyState::Booting);
        t
    }

    #[test]
    fn powers_up_presses_and_probes_until_ok() {
        let mut s = ModemSupply::new();
        let t = power_up(&mut s, 0);
        assert_eq!(s.tick(t + PROBE_EVERY_MS - 1, false, false, false), POWERED);
        assert_eq!(s.tick(t + PROBE_EVERY_MS, false, false, false), PROBE);
        s.answered();
        assert_eq!(s.state(), SupplyState::Ready);
        assert_eq!(s.tick(t + 2 * PROBE_EVERY_MS, false, false, false), POWERED);
        assert_eq!(s.tick(t + BOOT_WAIT_MS + 1, false, false, false), POWERED);
        assert_eq!(s.state(), SupplyState::Ready);
    }

    #[test]
    fn a_silent_modem_stays_powered_without_probes() {
        let mut s = ModemSupply::new();
        let t = power_up(&mut s, 0);
        assert!(s.tick(t + BOOT_WAIT_MS - 1, false, false, false).probe);
        assert_eq!(s.tick(t + BOOT_WAIT_MS, false, false, false), POWERED);
        assert_eq!(s.state(), SupplyState::Silent);
        assert_eq!(
            s.tick(t + BOOT_WAIT_MS + 5_000, false, false, false),
            POWERED
        );
        s.answered();
        assert_eq!(s.state(), SupplyState::Silent);
    }

    #[test]
    fn a_charger_keeps_it_off_from_boot() {
        let mut s = ModemSupply::new();
        assert_eq!(s.tick(0, true, false, false), OFF);
        assert_eq!(s.tick(60_000, true, false, false), OFF);
        assert_eq!(s.state(), SupplyState::Off);
    }

    #[test]
    fn a_charger_cuts_power_in_any_step_and_unplugging_starts_over() {
        let steps = [
            (SupplyState::Settling, 0),
            (SupplyState::Pressing, SETTLE_MS),
            (SupplyState::Booting, SETTLE_MS + PRESS_MS),
        ];
        for n in 0..steps.len() {
            let mut s = ModemSupply::new();
            for &(_, at) in &steps[..=n] {
                s.tick(at, false, false, false);
            }
            let (state, at) = steps[n];
            assert_eq!(s.state(), state);
            assert_eq!(s.tick(at + 10, true, false, false), OFF, "cut in {state:?}");
            power_up(&mut s, at + 1_000);
        }
        let mut s = ModemSupply::new();
        power_up(&mut s, 0);
        s.answered();
        assert_eq!(s.tick(30_000, true, false, false), OFF);
        power_up(&mut s, 40_000);
    }

    #[test]
    fn an_incident_keeps_power_on_a_charger() {
        let mut s = ModemSupply::new();
        let t = power_up(&mut s, 0);
        s.answered();
        assert_eq!(s.tick(t + 100, true, true, true), POWERED);
        assert_eq!(s.state(), SupplyState::Ready);
        // Over: the charger wins again.
        assert_eq!(s.tick(t + 200, true, false, false), OFF);
    }

    #[test]
    fn no_probe_while_the_sequence_owns_the_line() {
        let mut s = ModemSupply::new();
        let t = power_up(&mut s, 0);
        assert_eq!(s.tick(t + PROBE_EVERY_MS, false, true, true), POWERED);
        assert_eq!(s.tick(t + 3 * PROBE_EVERY_MS, false, true, true), POWERED);
        // Probing resumes after the incident.
        assert_eq!(
            s.tick(t + 3 * PROBE_EVERY_MS + 1, false, false, false),
            PROBE
        );
    }

    #[test]
    fn the_countdown_does_not_stop_the_probes() {
        let mut s = ModemSupply::new();
        let t = power_up(&mut s, 0);
        // A fall right after power-up: the countdown runs, the line is still free.
        assert_eq!(s.tick(t + PROBE_EVERY_MS, true, true, false), PROBE);
        s.answered();
        assert_eq!(s.state(), SupplyState::Ready);
    }

    #[test]
    fn a_long_stall_does_not_hold_the_key() {
        let mut s = ModemSupply::new();
        s.tick(0, false, false, false);
        // The loop stalls past settling and the whole press.
        assert_eq!(
            s.tick(SETTLE_MS + PRESS_MS + 5_000, false, false, false),
            PRESSED
        );
        assert_eq!(
            s.tick(SETTLE_MS + PRESS_MS + 5_001, false, false, false),
            PRESSED
        );
        let end = SETTLE_MS + PRESS_MS + 5_000 + PRESS_MS;
        assert_eq!(s.tick(end, false, false, false), PROBE);
    }

    #[test]
    fn answered_counts_only_while_booting() {
        let mut s = ModemSupply::new();
        s.answered();
        assert_eq!(s.state(), SupplyState::Off);
        s.tick(0, false, false, false);
        s.answered();
        assert_eq!(s.state(), SupplyState::Settling);
        s.tick(SETTLE_MS, false, false, false);
        s.answered();
        assert_eq!(s.state(), SupplyState::Pressing);
    }
}
