// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-16); the team must review and understand it before use.
//! One fall incident: countdown, then the emergency sequence, with the team's rules in one place.
//!
//! The detector (written by the team, rule A3.3) only reports "fall detected"; this module does
//! not look at sensor data. It glues [`Alarm`] and [`EmergencySequence`] together:
//!
//! * A fall reported while the charger is connected is ignored: on charge the ESP32 runs in
//!   low-power mode and no help is called (decision 24, `docs/safety.md` rule 2a).
//! * A fall detected without the charger runs to the end even if the charger is plugged in during
//!   the countdown or the sequence (decisions 26 and 28): pass [`Incident::active`] to
//!   `power::modem_switch` as `incident_active`.
//! * "I'm OK" during the countdown cancels quietly; after the countdown it stops the sequence and
//!   sends the all-clear SMS (decision 25, [`Event::UserCancel`]).
//! * GNSS is switched on only after the countdown (decision 27): the sequence always starts
//!   without a known position and with `gnss_prewarmed = false`, whatever the config says.
//!
//! Like the other core modules it has no clock and no I/O: time comes in through
//! [`Incident::tick`], modem lines through [`Incident::modem_event`].

use crate::alarm::{Alarm, AlarmState};
use crate::modem::{Action, EmergencySequence, Event, SequenceConfig, State};

/// Where the incident is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// No fall yet.
    Idle,
    /// Fall detected, the countdown runs.
    Countdown,
    /// The countdown expired (or "I'm OK" after the end reopened the sequence): the modem works.
    Emergency,
    /// Cancelled in time, or the sequence finished. A new fall starts a new incident.
    Over,
}

/// What the firmware must do next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Nothing to do.
    None,
    /// Fall accepted: start the local alert (buzzer, vibration, LED) and show the countdown.
    CountdownStarted,
    /// "I'm OK" was pressed in time: stop the local alert and record a cancelled fall. The modem
    /// was not used.
    CancelledInTime,
    /// Do what the emergency sequence asks. Power the modem first (`power::modem_switch` with
    /// [`Incident::active`]). [`Action::Finished`] carries the outcome to record.
    Modem(Action),
}

/// One fall incident at a time. See the module documentation for the rules.
#[derive(Debug, Clone, Copy)]
pub struct Incident {
    countdown_ms: u32,
    seq_cfg: SequenceConfig,
    alarm: Alarm,
    seq: EmergencySequence,
    phase: Phase,
}

impl Incident {
    /// `countdown_ms`: usually `alarm::DEFAULT_COUNTDOWN_MS`. `seq_cfg.gnss_prewarmed` is forced
    /// to `false` (decision 27).
    pub fn new(countdown_ms: u32, seq_cfg: SequenceConfig) -> Self {
        let seq_cfg = SequenceConfig {
            gnss_prewarmed: false,
            ..seq_cfg
        };
        Self {
            countdown_ms,
            seq_cfg,
            alarm: Alarm::new(countdown_ms),
            seq: EmergencySequence::new(seq_cfg, None),
            phase: Phase::Idle,
        }
    }

    /// Current phase.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The countdown or the sequence runs: pass this to `power::modem_switch` as
    /// `incident_active` (decisions 26 and 28).
    pub fn active(&self) -> bool {
        matches!(self.phase, Phase::Countdown | Phase::Emergency)
    }

    /// Countdown state (for the display and the log).
    pub fn countdown(&self) -> AlarmState {
        self.alarm.state()
    }

    /// Step of the emergency sequence (for the log).
    pub fn sequence_state(&self) -> State {
        self.seq.state()
    }

    /// The team's detector reports a fall. Ignored on charge (decision 24) and while an incident
    /// runs; otherwise a new incident starts with a fresh countdown and sequence.
    pub fn fall_detected(&mut self, charger_connected: bool) -> Step {
        if charger_connected || self.active() {
            return Step::None;
        }
        self.alarm = Alarm::new(self.countdown_ms);
        self.seq = EmergencySequence::new(self.seq_cfg, None);
        self.alarm.start();
        self.phase = Phase::Countdown;
        Step::CountdownStarted
    }

    /// Time passed. When the countdown runs out, the emergency sequence starts.
    pub fn tick(&mut self, dt_ms: u32) -> Step {
        if self.phase != Phase::Countdown {
            return Step::None;
        }
        if self.alarm.tick(dt_ms) == AlarmState::Triggered {
            self.phase = Phase::Emergency;
            return self.forward(Event::Start);
        }
        Step::None
    }

    /// The "I'm OK" button. During the countdown it cancels quietly; after it, the sequence
    /// hangs up and sends the all-clear SMS (decision 25), also after the sequence finished.
    pub fn button(&mut self) -> Step {
        match self.phase {
            Phase::Idle => Step::None,
            Phase::Countdown => {
                self.alarm.cancel();
                self.phase = Phase::Over;
                Step::CancelledInTime
            }
            // After a cancel in time the sequence never started and ignores the press itself.
            Phase::Emergency | Phase::Over => self.forward(Event::UserCancel),
        }
    }

    /// A parsed modem line, a timeout or an elapsed delay (see [`Event`]). Ignored unless the
    /// sequence runs, so even a stray [`Event::Start`] cannot skip the countdown.
    pub fn modem_event(&mut self, event: Event) -> Step {
        if self.phase != Phase::Emergency {
            return Step::None;
        }
        self.forward(event)
    }

    fn forward(&mut self, event: Event) -> Step {
        match self.seq.handle(event) {
            Action::None => Step::None,
            action @ Action::Finished(_) => {
                self.phase = Phase::Over;
                Step::Modem(action)
            }
            action => {
                self.phase = Phase::Emergency;
                Step::Modem(action)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alarm::DEFAULT_COUNTDOWN_MS;
    use crate::modem::{Command, FinalResult, Outcome, SmsKind};
    use crate::power::modem_switch;

    const SECOND: u32 = 1_000;

    fn incident() -> Incident {
        Incident::new(DEFAULT_COUNTDOWN_MS, SequenceConfig::default())
    }

    fn send(cmd: Command, timeout_ms: u32) -> Step {
        Step::Modem(Action::Send { cmd, timeout_ms })
    }

    fn ok() -> Event {
        Event::Final(FinalResult::Ok)
    }

    #[test]
    fn a_fall_on_charge_is_ignored() {
        let mut inc = incident();
        assert_eq!(inc.fall_detected(true), Step::None);
        assert_eq!(inc.phase(), Phase::Idle);
        assert!(!inc.active());
        // and no countdown runs
        assert_eq!(inc.tick(DEFAULT_COUNTDOWN_MS), Step::None);
        assert_eq!(inc.phase(), Phase::Idle);
    }

    #[test]
    fn im_ok_during_the_countdown_cancels_without_the_modem() {
        let mut inc = incident();
        assert_eq!(inc.fall_detected(false), Step::CountdownStarted);
        assert_eq!(inc.phase(), Phase::Countdown);
        assert!(inc.active());
        assert_eq!(inc.tick(10 * SECOND), Step::None);
        assert_eq!(inc.button(), Step::CancelledInTime);
        assert_eq!(inc.phase(), Phase::Over);
        assert!(!inc.active());
        // the cancelled countdown never reaches the modem
        assert_eq!(inc.tick(DEFAULT_COUNTDOWN_MS), Step::None);
        assert_eq!(inc.modem_event(ok()), Step::None);
    }

    #[test]
    fn the_countdown_expiry_starts_the_sequence_once() {
        let cfg = SequenceConfig::default();
        let mut inc = incident();
        inc.fall_detected(false);
        assert_eq!(inc.tick(DEFAULT_COUNTDOWN_MS - 1), Step::None);
        assert_eq!(inc.tick(1), send(Command::SmsTextMode, cfg.cmd_timeout_ms));
        assert_eq!(inc.phase(), Phase::Emergency);
        assert!(inc.active());
        // later ticks do not restart it
        assert_eq!(inc.tick(DEFAULT_COUNTDOWN_MS), Step::None);
        assert_eq!(
            inc.modem_event(ok()),
            send(Command::SmsBegin, cfg.cmd_timeout_ms)
        );
    }

    #[test]
    fn gnss_is_never_prewarmed_whatever_the_config_says() {
        let cfg = SequenceConfig {
            gnss_prewarmed: true,
            ..SequenceConfig::default()
        };
        let mut inc = Incident::new(DEFAULT_COUNTDOWN_MS, cfg);
        inc.fall_detected(false);
        inc.tick(DEFAULT_COUNTDOWN_MS);
        inc.modem_event(ok());
        inc.modem_event(Event::Prompt);
        // after the alarm SMS GNSS is switched on first (decision 27), not straight to the call
        assert_eq!(
            inc.modem_event(ok()),
            send(Command::GnssPowerOn, cfg.cmd_timeout_ms)
        );
    }

    #[test]
    fn im_ok_after_the_countdown_goes_to_the_sequence() {
        let cfg = SequenceConfig::default();
        let mut inc = incident();
        inc.fall_detected(false);
        inc.tick(DEFAULT_COUNTDOWN_MS);
        inc.modem_event(ok());
        inc.modem_event(Event::Prompt); // alarm body handed to the modem
        assert_eq!(inc.button(), Step::None); // waits for the SMS result
        assert_eq!(
            inc.modem_event(ok()),
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
        inc.modem_event(ok());
        assert_eq!(
            inc.modem_event(Event::Prompt),
            send(Command::SmsBody(SmsKind::AllClear), cfg.sms_timeout_ms)
        );
        let done = inc.modem_event(ok());
        let Step::Modem(Action::Finished(out)) = done else {
            panic!("expected the end of the sequence, got {done:?}");
        };
        assert!(out.sms_sent && out.user_cancelled && out.all_clear_sms_sent);
        assert_eq!(inc.phase(), Phase::Over);
        assert!(!inc.active());
    }

    fn run_to_finish(inc: &mut Incident) -> Outcome {
        inc.fall_detected(false);
        let mut step = inc.tick(DEFAULT_COUNTDOWN_MS);
        for _ in 0..20 {
            step = match step {
                Step::Modem(Action::Finished(out)) => return out,
                Step::Modem(Action::Send { cmd, .. }) => match cmd {
                    Command::SmsBegin => inc.modem_event(Event::Prompt),
                    _ => inc.modem_event(ok()),
                },
                Step::Modem(Action::Wait { .. }) => inc.modem_event(Event::DelayElapsed),
                other => panic!("unexpected {other:?}"),
            };
        }
        panic!("sequence did not finish");
    }

    #[test]
    fn the_button_after_the_end_still_hangs_up_and_reopens_the_incident() {
        let cfg = SequenceConfig {
            followup_max_polls: 0,
            ..SequenceConfig::default()
        };
        let mut inc = Incident::new(DEFAULT_COUNTDOWN_MS, cfg);
        let out = run_to_finish(&mut inc);
        assert!(out.sms_sent && out.call_placed && !out.user_cancelled);
        assert_eq!(inc.phase(), Phase::Over);
        assert!(!inc.active());
        // decision 25: the call may still ring; the press hangs up and the modem is needed again
        assert_eq!(inc.button(), send(Command::Hangup, cfg.cmd_timeout_ms));
        assert_eq!(inc.phase(), Phase::Emergency);
        assert!(inc.active());
    }

    #[test]
    fn a_second_fall_does_not_restart_a_running_incident() {
        let cfg = SequenceConfig::default();
        let mut inc = incident();
        inc.fall_detected(false);
        inc.tick(20 * SECOND);
        assert_eq!(inc.fall_detected(false), Step::None);
        // the countdown was not restarted: 10 s more are enough
        assert_eq!(
            inc.tick(10 * SECOND),
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
        assert_eq!(inc.fall_detected(false), Step::None);
        assert_eq!(inc.phase(), Phase::Emergency);
    }

    #[test]
    fn a_new_fall_after_the_end_starts_a_new_incident() {
        let cfg = SequenceConfig {
            followup_max_polls: 0,
            ..SequenceConfig::default()
        };
        let mut inc = Incident::new(DEFAULT_COUNTDOWN_MS, cfg);
        run_to_finish(&mut inc);
        assert_eq!(inc.fall_detected(false), Step::CountdownStarted);
        assert_eq!(inc.phase(), Phase::Countdown);
        // a fresh sequence: it starts again with the alarm SMS
        assert_eq!(
            inc.tick(DEFAULT_COUNTDOWN_MS),
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
        // after a cancel in time a new fall also counts
        let mut inc = incident();
        inc.fall_detected(false);
        inc.button();
        assert_eq!(inc.fall_detected(false), Step::CountdownStarted);
        // but not on charge
        let mut inc = incident();
        inc.fall_detected(false);
        inc.button();
        assert_eq!(inc.fall_detected(true), Step::None);
        assert_eq!(inc.phase(), Phase::Over);
    }

    #[test]
    fn modem_events_cannot_skip_the_countdown() {
        let mut inc = incident();
        inc.fall_detected(false);
        assert_eq!(inc.modem_event(Event::Start), Step::None);
        assert_eq!(inc.phase(), Phase::Countdown);
        assert_eq!(inc.sequence_state(), State::Idle);
        // nor restart anything after a cancel in time
        inc.button();
        assert_eq!(inc.modem_event(Event::Start), Step::None);
        assert_eq!(inc.button(), Step::None);
        assert_eq!(inc.phase(), Phase::Over);
    }

    #[test]
    fn nothing_happens_before_a_fall() {
        let mut inc = incident();
        assert_eq!(inc.button(), Step::None);
        assert_eq!(inc.tick(DEFAULT_COUNTDOWN_MS), Step::None);
        assert_eq!(inc.modem_event(ok()), Step::None);
        assert_eq!(inc.phase(), Phase::Idle);
    }

    #[test]
    fn the_charger_cannot_stop_a_running_incident() {
        // decisions 26 and 28, through power::modem_switch
        let mut inc = incident();
        inc.fall_detected(false);
        // charger plugged in during the countdown: the modem may still be powered
        assert!(modem_switch(true, true, inc.active()).on);
        inc.tick(DEFAULT_COUNTDOWN_MS);
        assert!(modem_switch(true, true, inc.active()).on);
        // after a cancel in time the interlock applies again
        let mut inc = incident();
        inc.fall_detected(false);
        inc.button();
        assert!(!modem_switch(true, true, inc.active()).on);
    }

    #[test]
    fn the_sequence_state_is_visible_for_logging() {
        let mut inc = incident();
        assert_eq!(inc.sequence_state(), State::Idle);
        inc.fall_detected(false);
        inc.tick(DEFAULT_COUNTDOWN_MS);
        assert_eq!(inc.sequence_state(), State::SmsTextMode);
        assert_eq!(inc.countdown(), AlarmState::Triggered);
    }
}
