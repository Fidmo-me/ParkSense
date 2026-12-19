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
//! * The end is the end of the call, not of the sequence: after a placed call the incident stays
//!   open until the firmware reports [`Incident::call_ended`] (see `modem::is_call_end`), at most
//!   [`DEFAULT_CALL_CAP_MS`] after the sequence finished (decision 29). Once closed, the button
//!   does nothing.
//! * "I'm OK" during the countdown cancels quietly; after the countdown it stops the sequence and
//!   sends the all-clear SMS (decision 25, [`Event::UserCancel`]).
//! * GNSS is switched on only after the countdown (decision 27): the sequence always starts
//!   without a known position and with `gnss_prewarmed = false`, whatever the config says.
//! * The fall record for the app is final only when the incident is closed, because the button
//!   works until then: see [`Incident::fall_cancel`] (decision 31).
//!
//! Like the other core modules it has no clock and no I/O: time comes in through
//! [`Incident::tick`], modem lines through [`Incident::modem_event`].

use crate::alarm::{Alarm, AlarmState};
use crate::modem::{Action, Command, EmergencySequence, Event, Position, SequenceConfig, State};
use crate::proto::FallCancel;

/// Decision 29: the incident stays open at most 10 minutes after the sequence finished while the
/// call may still be up, in case the modem never reports the end of the call.
pub const DEFAULT_CALL_CAP_MS: u32 = 10 * 60 * 1_000;

/// Where the incident is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// No fall yet.
    Idle,
    /// Fall detected, the countdown runs.
    Countdown,
    /// The countdown expired (or "I'm OK" during an open call restarted the sequence): the
    /// modem works.
    Emergency,
    /// The sequence finished after a placed call that may still ring or be connected. Still
    /// active until [`Incident::call_ended`] or the call cap (decision 29).
    CallOpen,
    /// Cancelled in time, or the sequence finished and no call is open. A new fall starts a new
    /// incident; the button does nothing.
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
    call_cap_ms: u32,
    alarm: Alarm,
    seq: EmergencySequence,
    phase: Phase,
    /// The firmware reported the end of the call while the sequence still ran.
    call_over: bool,
    /// Time spent in [`Phase::CallOpen`].
    call_open_ms: u32,
}

impl Incident {
    /// `countdown_ms`: usually `alarm::DEFAULT_COUNTDOWN_MS`. `seq_cfg.gnss_prewarmed` is forced
    /// to `false` (decision 27). `call_cap_ms`: usually [`DEFAULT_CALL_CAP_MS`].
    pub fn new(countdown_ms: u32, seq_cfg: SequenceConfig, call_cap_ms: u32) -> Self {
        let seq_cfg = SequenceConfig {
            gnss_prewarmed: false,
            ..seq_cfg
        };
        Self {
            countdown_ms,
            seq_cfg,
            call_cap_ms,
            alarm: Alarm::new(countdown_ms),
            seq: EmergencySequence::new(seq_cfg, None),
            phase: Phase::Idle,
            call_over: false,
            call_open_ms: 0,
        }
    }

    /// Current phase.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The countdown, the sequence or the call runs: pass this to `power::modem_switch` as
    /// `incident_active` (decisions 26, 28 and 29).
    pub fn active(&self) -> bool {
        matches!(
            self.phase,
            Phase::Countdown | Phase::Emergency | Phase::CallOpen
        )
    }

    /// Countdown state (for the display and the log).
    pub fn countdown(&self) -> AlarmState {
        self.alarm.state()
    }

    /// "I'm OK" was pressed for this incident, during the countdown or after it (the
    /// sequence may still be hanging up and sending the all-clear). Resets with a new fall.
    pub fn cancel_pressed(&self) -> bool {
        self.alarm.state() == AlarmState::Cancelled || self.seq.user_cancelled()
    }

    /// Step of the emergency sequence (for the log).
    pub fn sequence_state(&self) -> State {
        self.seq.state()
    }

    /// Last GNSS fix of the emergency sequence; pass it to
    /// [`atlink::encode`](crate::atlink::encode) when building an SMS body.
    pub fn position(&self) -> Option<Position> {
        self.seq.position()
    }

    /// `value_b` of the fall packet for the app (decision 31). `None` before the first fall and
    /// while the incident is active: the button can still change it, so send the packet after the
    /// incident is closed.
    pub fn fall_cancel(&self) -> Option<FallCancel> {
        if self.phase != Phase::Over {
            return None;
        }
        Some(if self.alarm.state() == AlarmState::Cancelled {
            FallCancel::InTime
        } else if !self.seq.user_cancelled() {
            FallCancel::NotCancelled
        } else if self.seq.alarm_may_have_reached() {
            FallCancel::AfterAlarm
        } else {
            FallCancel::InTime
        })
    }

    /// The team's detector reports a fall. Ignored on charge (decision 24) and while an incident
    /// runs; otherwise a new incident starts with a fresh countdown and sequence.
    pub fn fall_detected(&mut self, charger_connected: bool) -> Step {
        if charger_connected || self.active() {
            return Step::None;
        }
        self.alarm = Alarm::new(self.countdown_ms);
        self.seq = EmergencySequence::new(self.seq_cfg, None);
        self.call_over = false;
        self.call_open_ms = 0;
        self.alarm.start();
        self.phase = Phase::Countdown;
        Step::CountdownStarted
    }

    /// Time passed. When the countdown runs out, the emergency sequence starts; while the call
    /// is open, the call cap runs.
    pub fn tick(&mut self, dt_ms: u32) -> Step {
        match self.phase {
            Phase::Countdown => {
                if self.alarm.tick(dt_ms) == AlarmState::Triggered {
                    self.phase = Phase::Emergency;
                    return self.forward(Event::Start);
                }
            }
            Phase::CallOpen => {
                self.call_open_ms = self.call_open_ms.saturating_add(dt_ms);
                if self.call_open_ms >= self.call_cap_ms {
                    self.phase = Phase::Over;
                }
            }
            Phase::Idle | Phase::Emergency | Phase::Over => {}
        }
        Step::None
    }

    /// The modem reported that the voice call is over (`modem::is_call_end`). Closes an open
    /// call; during the sequence it is remembered so the incident closes when the sequence ends.
    pub fn call_ended(&mut self) -> Step {
        match self.phase {
            Phase::Emergency => self.call_over = true,
            Phase::CallOpen => self.phase = Phase::Over,
            Phase::Idle | Phase::Countdown | Phase::Over => {}
        }
        Step::None
    }

    /// The "I'm OK" button. During the countdown it cancels quietly; after it, the sequence
    /// hangs up and sends the all-clear SMS (decision 25), also while the call is open. Once the
    /// incident is closed it does nothing.
    pub fn button(&mut self) -> Step {
        match self.phase {
            Phase::Idle | Phase::Over => Step::None,
            Phase::Countdown => {
                self.alarm.cancel();
                self.phase = Phase::Over;
                Step::CancelledInTime
            }
            Phase::Emergency | Phase::CallOpen => self.forward(Event::UserCancel),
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
            action @ Action::Finished(out) => {
                // A cancel hangs up; otherwise a placed call may outlive the sequence.
                let call_may_be_up = out.call_placed && !out.user_cancelled && !self.call_over;
                self.phase = if call_may_be_up {
                    self.call_open_ms = 0;
                    Phase::CallOpen
                } else {
                    Phase::Over
                };
                Step::Modem(action)
            }
            action => {
                if let Action::Send {
                    cmd: Command::Dial, ..
                } = action
                {
                    // a new call: an end reported for an earlier attempt no longer counts
                    self.call_over = false;
                }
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
    use crate::proto::FallCancel;

    const SECOND: u32 = 1_000;

    fn incident() -> Incident {
        Incident::new(
            DEFAULT_COUNTDOWN_MS,
            SequenceConfig::default(),
            DEFAULT_CALL_CAP_MS,
        )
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
    fn cancel_pressed_follows_the_button_and_resets_with_a_new_fall() {
        let mut inc = incident();
        assert!(!inc.cancel_pressed());
        inc.fall_detected(false);
        assert!(!inc.cancel_pressed());
        inc.button();
        assert!(inc.cancel_pressed());
        // a new fall, this time the press comes after the countdown
        inc.fall_detected(false);
        assert!(!inc.cancel_pressed());
        inc.tick(DEFAULT_COUNTDOWN_MS);
        assert!(!inc.cancel_pressed());
        inc.button();
        assert!(inc.cancel_pressed());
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
        let mut inc = Incident::new(DEFAULT_COUNTDOWN_MS, cfg, DEFAULT_CALL_CAP_MS);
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
    fn the_button_while_the_call_is_open_hangs_up() {
        let cfg = SequenceConfig {
            followup_max_polls: 0,
            ..SequenceConfig::default()
        };
        let mut inc = Incident::new(DEFAULT_COUNTDOWN_MS, cfg, DEFAULT_CALL_CAP_MS);
        let out = run_to_finish(&mut inc);
        assert!(out.sms_sent && out.call_placed && !out.user_cancelled);
        // the sequence is over but the call may still ring (decision 29)
        assert_eq!(inc.phase(), Phase::CallOpen);
        assert!(inc.active());
        // decision 25: the press hangs up and sends the all-clear
        assert_eq!(inc.button(), send(Command::Hangup, cfg.cmd_timeout_ms));
        assert_eq!(inc.phase(), Phase::Emergency);
        assert!(inc.active());
        inc.modem_event(ok()); // hung up -> all-clear SMS
        inc.modem_event(ok());
        inc.modem_event(Event::Prompt);
        let done = inc.modem_event(ok());
        let Step::Modem(Action::Finished(out)) = done else {
            panic!("expected the end of the sequence, got {done:?}");
        };
        assert!(out.call_placed && out.user_cancelled && out.all_clear_sms_sent);
        // the belt hung up itself: no open call, the incident is closed
        assert_eq!(inc.phase(), Phase::Over);
        assert!(!inc.active());
    }

    #[test]
    fn the_incident_stays_active_until_the_call_ends() {
        // decisions 26, 28, 29: charger plugged in during the countdown; the sequence finishes
        // right after ATD -> OK while the relative's phone still rings
        let cfg = SequenceConfig {
            followup_max_polls: 0,
            ..SequenceConfig::default()
        };
        let mut inc = Incident::new(DEFAULT_COUNTDOWN_MS, cfg, DEFAULT_CALL_CAP_MS);
        run_to_finish(&mut inc);
        assert!(modem_switch(true, true, inc.active()).on);
        // a new fall is not a new incident while the call is open
        assert_eq!(inc.fall_detected(false), Step::None);
        assert_eq!(inc.call_ended(), Step::None);
        assert_eq!(inc.phase(), Phase::Over);
        assert!(!modem_switch(true, true, inc.active()).on);
        // once the incident is closed the button does nothing, even hours later
        assert_eq!(inc.button(), Step::None);
        assert_eq!(inc.phase(), Phase::Over);
    }

    #[test]
    fn the_call_cap_closes_the_incident() {
        let cfg = SequenceConfig {
            followup_max_polls: 0,
            ..SequenceConfig::default()
        };
        let cap = 5 * SECOND;
        let mut inc = Incident::new(DEFAULT_COUNTDOWN_MS, cfg, cap);
        run_to_finish(&mut inc);
        assert_eq!(inc.tick(cap - 1), Step::None);
        assert_eq!(inc.phase(), Phase::CallOpen);
        assert_eq!(inc.tick(1), Step::None);
        assert_eq!(inc.phase(), Phase::Over);
        assert!(!inc.active());
        assert_eq!(inc.button(), Step::None);
        assert_eq!(DEFAULT_CALL_CAP_MS, 600_000); // decision 29: 10 minutes
    }

    #[test]
    fn a_call_that_ended_during_the_sequence_closes_it_at_once() {
        let cfg = SequenceConfig {
            followup_max_polls: 1,
            ..SequenceConfig::default()
        };
        let mut inc = Incident::new(DEFAULT_COUNTDOWN_MS, cfg, DEFAULT_CALL_CAP_MS);
        inc.fall_detected(false);
        inc.tick(DEFAULT_COUNTDOWN_MS);
        inc.modem_event(ok());
        inc.modem_event(Event::Prompt);
        inc.modem_event(ok()); // alarm SMS -> GNSS on
        inc.modem_event(ok()); // -> dial
        inc.modem_event(ok()); // call placed -> GNSS query
        // the relative hangs up while the belt still looks for a position
        assert_eq!(inc.call_ended(), Step::None);
        assert_eq!(inc.phase(), Phase::Emergency);
        inc.modem_event(Event::GnssInfo(None));
        let done = inc.modem_event(ok()); // no fix after the only poll -> finished
        assert!(matches!(done, Step::Modem(Action::Finished(_))));
        assert_eq!(inc.phase(), Phase::Over);
    }

    #[test]
    fn a_call_end_before_a_redial_does_not_close_the_new_call() {
        let cfg = SequenceConfig {
            followup_max_polls: 0,
            ..SequenceConfig::default()
        }; // 2 call attempts
        let mut inc = Incident::new(DEFAULT_COUNTDOWN_MS, cfg, DEFAULT_CALL_CAP_MS);
        inc.fall_detected(false);
        inc.tick(DEFAULT_COUNTDOWN_MS);
        inc.modem_event(ok());
        inc.modem_event(Event::Prompt);
        inc.modem_event(ok()); // alarm SMS -> dial (no GNSS: no follow-up polls)
        // first call fails with NO CARRIER, which the firmware also reports as a call end
        assert_eq!(inc.call_ended(), Step::None);
        assert_eq!(
            inc.modem_event(Event::Final(FinalResult::NoCarrier)),
            send(Command::Hangup, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            inc.modem_event(ok()),
            send(Command::Dial, cfg.call_timeout_ms)
        );
        // the redial goes through: this call may be up, the old report does not count
        let done = inc.modem_event(ok());
        assert!(matches!(done, Step::Modem(Action::Finished(_))));
        assert_eq!(inc.phase(), Phase::CallOpen);
    }

    #[test]
    fn without_a_placed_call_the_incident_closes_with_the_sequence() {
        let cfg = SequenceConfig {
            followup_max_polls: 0,
            call_max_attempts: 0,
            ..SequenceConfig::default()
        };
        let mut inc = Incident::new(DEFAULT_COUNTDOWN_MS, cfg, DEFAULT_CALL_CAP_MS);
        let out = run_to_finish(&mut inc);
        assert!(out.sms_sent && !out.call_placed);
        assert_eq!(inc.phase(), Phase::Over);
        assert!(!inc.active());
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
        let mut inc = Incident::new(DEFAULT_COUNTDOWN_MS, cfg, DEFAULT_CALL_CAP_MS);
        run_to_finish(&mut inc);
        inc.call_ended();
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
        assert_eq!(inc.call_ended(), Step::None);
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
    fn a_cancel_during_the_countdown_is_recorded_as_in_time() {
        let mut inc = incident();
        inc.fall_detected(false);
        inc.button();
        assert_eq!(inc.fall_cancel(), Some(FallCancel::InTime));
    }

    #[test]
    fn an_uncancelled_fall_is_recorded_only_after_the_call() {
        let mut inc = incident();
        assert_eq!(inc.fall_cancel(), None); // no fall yet
        inc.fall_detected(false);
        assert_eq!(inc.fall_cancel(), None); // the button may still be pressed
        let cfg = SequenceConfig {
            followup_max_polls: 0,
            ..SequenceConfig::default()
        };
        let mut inc = Incident::new(DEFAULT_COUNTDOWN_MS, cfg, DEFAULT_CALL_CAP_MS);
        run_to_finish(&mut inc);
        assert_eq!(inc.phase(), Phase::CallOpen);
        assert_eq!(inc.fall_cancel(), None); // the button still works (decision 29)
        inc.call_ended();
        assert_eq!(inc.fall_cancel(), Some(FallCancel::NotCancelled));
    }

    #[test]
    fn a_cancel_after_the_alarm_sms_is_recorded_as_after_alarm() {
        let mut inc = incident();
        inc.fall_detected(false);
        inc.tick(DEFAULT_COUNTDOWN_MS);
        inc.modem_event(ok());
        inc.modem_event(Event::Prompt); // alarm body handed to the modem
        inc.button();
        assert_eq!(inc.fall_cancel(), None); // the all-clear SMS still has to go out
        // the modem never confirms anything, but the relative may have got the alarm
        for _ in 0..20 {
            if inc.active() {
                inc.modem_event(Event::Timeout);
            }
        }
        assert_eq!(inc.phase(), Phase::Over);
        assert_eq!(inc.fall_cancel(), Some(FallCancel::AfterAlarm));
    }

    #[test]
    fn a_cancel_after_only_a_dial_is_recorded_as_after_alarm() {
        let cfg = SequenceConfig {
            followup_max_polls: 0,
            sms_max_attempts: 0,
            ..SequenceConfig::default()
        };
        let mut inc = Incident::new(DEFAULT_COUNTDOWN_MS, cfg, DEFAULT_CALL_CAP_MS);
        inc.fall_detected(false);
        assert_eq!(
            inc.tick(DEFAULT_COUNTDOWN_MS),
            send(Command::Dial, cfg.call_timeout_ms)
        );
        inc.button();
        inc.modem_event(ok()); // dialled -> hang up
        inc.modem_event(ok()); // hung up -> no SMS attempts in this config
        assert_eq!(inc.phase(), Phase::Over);
        assert_eq!(inc.fall_cancel(), Some(FallCancel::AfterAlarm));
    }

    #[test]
    fn a_cancel_before_anything_left_the_belt_is_recorded_as_in_time() {
        // the countdown expired, but no alarm text reached the modem and nothing was dialled
        let mut inc = incident();
        inc.fall_detected(false);
        inc.tick(DEFAULT_COUNTDOWN_MS);
        inc.button();
        let done = inc.modem_event(ok());
        assert!(matches!(done, Step::Modem(Action::Finished(_))));
        assert_eq!(inc.fall_cancel(), Some(FallCancel::InTime));
    }

    #[test]
    fn a_new_fall_clears_the_old_cancel_record() {
        let mut inc = incident();
        inc.fall_detected(false);
        inc.button();
        inc.fall_detected(false);
        assert_eq!(inc.fall_cancel(), None);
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
