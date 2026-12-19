// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review it.
//
//! Buzzer and LED patterns of the fall incident. Pure logic: the firmware passes the incident
//! state and the time since the last call and switches the pins as told.
//!
//! Pattern (chosen by the user on 2026-12-19, timings are AI placeholders for the team):
//! * countdown: a short beep and a blink every second, twice a second in the last 10 s;
//! * after the countdown (SMS, call, open call): a short beep every 5 s, the LED blinks every
//!   second, until the incident is over;
//! * "I'm OK" pressed: one long beep as confirmation, then silence, also while the sequence still
//!   hangs up and sends the all-clear;
//! * sequence over without a press, or nothing running: off.
//!
//! Vibration: a pulse with every countdown beep and nothing else (chosen by the user on
//! 2026-12-19): after the countdown sound and light are enough, and the battery lasts longer.

use crate::incident::Phase;

/// Beep length in the countdown, ms.
pub const COUNTDOWN_BEEP_MS: u32 = 100;
/// Beep period in the countdown, ms.
pub const COUNTDOWN_PERIOD_MS: u32 = 1_000;
/// Faster beep period in the last [`FAST_LAST_MS`] of the countdown, ms.
pub const COUNTDOWN_FAST_PERIOD_MS: u32 = 500;
/// The countdown beeps faster in its last this many ms.
pub const FAST_LAST_MS: u32 = 10_000;
/// Beep length after the countdown, ms.
pub const ALARM_BEEP_MS: u32 = 150;
/// Beep period after the countdown, ms.
pub const ALARM_PERIOD_MS: u32 = 5_000;
/// LED blink period after the countdown, ms (on for half of it).
pub const ALARM_LED_PERIOD_MS: u32 = 1_000;
/// Length of the confirmation beep after "I'm OK", ms.
pub const CONFIRM_MS: u32 = 1_000;

/// What the pins should show now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Output {
    /// Buzzer on.
    pub buzzer: bool,
    /// LED on.
    pub led: bool,
    /// Vibration pulse wanted: only in the countdown, together with its beeps (chosen by the user
    /// on 2026-12-19). The firmware plays one short effect on each rising edge.
    pub vibrate: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Quiet,
    Countdown,
    Alarm,
}

/// Pattern state.
#[derive(Debug, Clone)]
pub struct Signal {
    countdown_ms: u32,
    mode: Mode,
    /// Time in the current mode, ms.
    t_ms: u32,
    confirm_left_ms: u32,
    /// `cancel_pressed` on the last call: the confirmation follows its rising edge.
    was_cancel: bool,
}

impl Signal {
    /// `countdown_ms` must be the countdown of the incident, for the fast last seconds.
    pub const fn new(countdown_ms: u32) -> Self {
        Self {
            countdown_ms,
            mode: Mode::Quiet,
            t_ms: 0,
            confirm_left_ms: 0,
            was_cancel: false,
        }
    }

    /// Call every loop with `Incident::phase`, `Incident::cancel_pressed` and the ms since the
    /// last call.
    pub fn update(&mut self, phase: Phase, cancel_pressed: bool, dt_ms: u32) -> Output {
        let want = if cancel_pressed {
            Mode::Quiet
        } else {
            match phase {
                Phase::Countdown => Mode::Countdown,
                Phase::Emergency | Phase::CallOpen => Mode::Alarm,
                Phase::Idle | Phase::Over => Mode::Quiet,
            }
        };
        if cancel_pressed && !self.was_cancel {
            self.confirm_left_ms = CONFIRM_MS;
        }
        self.was_cancel = cancel_pressed;
        if want == self.mode {
            self.t_ms = self.t_ms.saturating_add(dt_ms);
        } else {
            if want == Mode::Countdown {
                // A new fall: its countdown, not the rest of the last confirmation.
                self.confirm_left_ms = 0;
            }
            self.mode = want;
            self.t_ms = 0;
        }

        if self.confirm_left_ms > 0 {
            self.confirm_left_ms = self.confirm_left_ms.saturating_sub(dt_ms);
            return Output {
                buzzer: true,
                led: true,
                vibrate: false,
            };
        }
        let t = self.t_ms;
        match self.mode {
            Mode::Quiet => Output::default(),
            Mode::Countdown => {
                let period = if t >= self.countdown_ms.saturating_sub(FAST_LAST_MS) {
                    COUNTDOWN_FAST_PERIOD_MS
                } else {
                    COUNTDOWN_PERIOD_MS
                };
                let phase = t % period;
                Output {
                    buzzer: phase < COUNTDOWN_BEEP_MS,
                    led: phase < period / 2,
                    vibrate: phase < COUNTDOWN_BEEP_MS,
                }
            }
            Mode::Alarm => Output {
                buzzer: t % ALARM_PERIOD_MS < ALARM_BEEP_MS,
                led: t % ALARM_LED_PERIOD_MS < ALARM_LED_PERIOD_MS / 2,
                vibrate: false,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COUNTDOWN: u32 = 30_000;
    const STEP: u32 = 50;

    /// Run `ms` in `STEP` slices; count buzzer on-edges and ms with the buzzer on.
    fn run(s: &mut Signal, phase: Phase, cancel: bool, ms: u32) -> (u32, u32, u32) {
        let (mut beeps, mut on_ms, mut led_ms) = (0, 0, 0);
        let mut was = false;
        let mut t = 0;
        while t < ms {
            let out = s.update(phase, cancel, if t == 0 { 0 } else { STEP });
            if out.buzzer && !was {
                beeps += 1;
            }
            was = out.buzzer;
            on_ms += if out.buzzer { STEP } else { 0 };
            led_ms += if out.led { STEP } else { 0 };
            t += STEP;
        }
        (beeps, on_ms, led_ms)
    }

    #[test]
    fn nothing_running_is_silent() {
        let mut s = Signal::new(COUNTDOWN);
        assert_eq!(run(&mut s, Phase::Idle, false, 10_000), (0, 0, 0));
        assert_eq!(run(&mut s, Phase::Over, false, 10_000), (0, 0, 0));
    }

    #[test]
    fn the_countdown_beeps_every_second_then_twice_a_second() {
        let mut s = Signal::new(COUNTDOWN);
        // first 20 s: one beep a second, beginning at once
        let first = s.update(Phase::Countdown, false, 0);
        assert!(first.buzzer && first.led);
        let (beeps, on_ms, led_ms) = run_continue(&mut s, Phase::Countdown, 20_000 - STEP);
        assert_eq!(beeps + 1, 20);
        assert!(on_ms <= 20 * COUNTDOWN_BEEP_MS);
        assert!(led_ms >= 9_000);
        // last 10 s: two a second
        let (beeps, _, _) = run_continue(&mut s, Phase::Countdown, 10_000);
        assert_eq!(beeps, 20);
    }

    /// Like `run` but the first slice also advances time.
    fn run_continue(s: &mut Signal, phase: Phase, ms: u32) -> (u32, u32, u32) {
        let (mut beeps, mut on_ms, mut led_ms) = (0, 0, 0);
        let mut was = s.update(phase, false, 0).buzzer;
        let mut t = 0;
        while t < ms {
            let out = s.update(phase, false, STEP);
            if out.buzzer && !was {
                beeps += 1;
            }
            was = out.buzzer;
            on_ms += if out.buzzer { STEP } else { 0 };
            led_ms += if out.led { STEP } else { 0 };
            t += STEP;
        }
        (beeps, on_ms, led_ms)
    }

    #[test]
    fn after_the_countdown_it_beeps_every_five_seconds() {
        let mut s = Signal::new(COUNTDOWN);
        let (beeps, on_ms, led_ms) = run(&mut s, Phase::Emergency, false, 20_000);
        assert_eq!(beeps, 4);
        assert_eq!(on_ms, 4 * ALARM_BEEP_MS);
        assert_eq!(led_ms, 10_000);
        // the open call keeps the same pattern, without restarting it
        let (beeps, _, _) = run_continue(&mut s, Phase::CallOpen, 10_000);
        assert_eq!(beeps, 2);
    }

    #[test]
    fn im_ok_in_the_countdown_gives_one_long_beep_then_silence() {
        let mut s = Signal::new(COUNTDOWN);
        run(&mut s, Phase::Countdown, false, 5_000);
        let (beeps, on_ms, _) = run_continue_cancel(&mut s, Phase::Over, 10_000);
        assert_eq!(beeps, 1);
        assert_eq!(on_ms, CONFIRM_MS);
    }

    #[test]
    fn im_ok_after_the_alarm_silences_it_while_the_all_clear_goes_out() {
        let mut s = Signal::new(COUNTDOWN);
        run(&mut s, Phase::CallOpen, false, 7_000);
        // the sequence hangs up and sends the all-clear: phase Emergency again
        let (beeps, on_ms, _) = run_continue_cancel(&mut s, Phase::Emergency, 20_000);
        assert_eq!((beeps, on_ms), (1, CONFIRM_MS));
        // the incident then closes: still silent, no second confirmation
        let (beeps, _, _) = run_continue_cancel(&mut s, Phase::Over, 5_000);
        assert_eq!(beeps, 0);
    }

    #[test]
    fn the_end_of_the_sequence_without_a_press_is_silent() {
        let mut s = Signal::new(COUNTDOWN);
        run(&mut s, Phase::Emergency, false, 3_000);
        let (beeps, on_ms, led_ms) = run(&mut s, Phase::Over, false, 10_000);
        assert_eq!((beeps, on_ms, led_ms), (0, 0, 0));
    }

    #[test]
    fn a_new_fall_after_a_cancel_counts_down_again() {
        let mut s = Signal::new(COUNTDOWN);
        run(&mut s, Phase::Countdown, false, 2_000);
        run_continue_cancel(&mut s, Phase::Over, 3_000);
        let out = s.update(Phase::Countdown, false, STEP);
        assert!(out.buzzer, "the new countdown beeps at once");
    }

    fn run_continue_cancel(s: &mut Signal, phase: Phase, ms: u32) -> (u32, u32, u32) {
        let (mut beeps, mut on_ms, mut led_ms) = (0, 0, 0);
        let mut was = true; // a beep may be on from before; count only new ones
        let mut first = true;
        let mut t = 0;
        while t < ms {
            let out = s.update(phase, true, STEP);
            if out.buzzer && (!was || first) {
                beeps += 1;
            }
            first = false;
            was = out.buzzer;
            on_ms += if out.buzzer { STEP } else { 0 };
            led_ms += if out.led { STEP } else { 0 };
            t += STEP;
        }
        (beeps, on_ms, led_ms)
    }
    #[test]
    fn a_press_seen_first_in_quiet_still_confirms() {
        // The press lands in the same pass as the fall: the first update already sees it.
        let mut s = Signal::new(COUNTDOWN);
        // `run` starts with dt 0, so the tone spans one sample more.
        let on = CONFIRM_MS + STEP;
        assert_eq!(run(&mut s, Phase::Over, true, 2_000), (1, on, on));
        // Held: no second confirmation.
        assert_eq!(run_continue_cancel(&mut s, Phase::Over, 2_000), (0, 0, 0));
    }

    #[test]
    fn a_new_fall_cuts_the_confirmation_short() {
        let mut s = Signal::new(COUNTDOWN);
        run(&mut s, Phase::Countdown, false, 5_000);
        s.update(Phase::Countdown, true, STEP); // confirmation starts
        // A new fall 100 ms later: the countdown pattern, not a solid tone.
        s.update(Phase::Countdown, true, 100);
        let out = s.update(Phase::Countdown, false, STEP);
        assert_eq!(
            out,
            Output {
                buzzer: true,
                led: true,
                vibrate: true,
            }
        ); // first countdown beep
        let out = s.update(Phase::Countdown, false, COUNTDOWN_BEEP_MS);
        assert!(
            !out.buzzer,
            "the beep must end after {COUNTDOWN_BEEP_MS} ms"
        );
    }

    /// Rising edges of `vibrate` while `phase` lasts `ms`, starting with dt 0.
    fn pulses(s: &mut Signal, phase: Phase, cancel: bool, ms: u32) -> u32 {
        let (mut n, mut was, mut t) = (0, false, 0);
        while t < ms {
            let v = s
                .update(phase, cancel, if t == 0 { 0 } else { STEP })
                .vibrate;
            n += u32::from(v && !was);
            was = v;
            t += STEP;
        }
        n
    }

    #[test]
    fn vibration_pulses_with_every_countdown_beep_only() {
        let mut s = Signal::new(COUNTDOWN);
        // 20 s at 1 per second, then 10 s at 2 per second.
        assert_eq!(pulses(&mut s, Phase::Countdown, false, COUNTDOWN), 20 + 20);
        assert_eq!(pulses(&mut s, Phase::Emergency, false, 20_000), 0);
        assert_eq!(pulses(&mut s, Phase::CallOpen, false, 20_000), 0);
        // The confirmation beep does not vibrate.
        assert_eq!(pulses(&mut s, Phase::CallOpen, true, 3_000), 0);
        assert_eq!(pulses(&mut s, Phase::Over, true, 3_000), 0);
    }
}
