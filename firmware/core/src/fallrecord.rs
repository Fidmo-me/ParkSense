// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review and understand it before use.
//! The fall record for the journal: what the app gets about one fall incident.
//!
//! This is glue, not detection (rule A3.3): the team's detector reports "fall detected" and its
//! duration; [`crate::incident::Incident`] runs the countdown and the modem. This module only
//! collects, for the fall packet:
//! - the event time: uptime at detection and the clock if it was known then
//!   ([`crate::proto::event_timestamp`]);
//! - `duration_ms` (`value_a`), given by the detector (team decision 2026-12-19); 0 until the
//!   detector exists;
//! - the position from the end of the emergency sequence, if the modem found one. It is found
//!   after the call (decision 27), up to minutes after the fall: where the person was then, not
//!   necessarily where they fell;
//! - the "I'm OK" outcome (`value_b`, decision 31), known only when the incident is closed.
//!
//! Firmware order: pass the result of `Incident::fall_detected` to
//! [`FallRecorder::fall_detected`] and store the draft it returns with `Delivery::record_draft`
//! (decision 41); keep the seq it returns. Pass every other `Step` to [`FallRecorder::step`], and after each call into the
//! incident try [`FallRecorder::take`] with `Incident::fall_cancel()`. A ready record goes to
//! `Delivery::finish_draft` with that seq and `ready_s` = now (decision 34: the wait for the time starts when
//! the alarm is over); on a flash error keep it and call again. `take` must follow every call, `tick` included: the call cap
//! closes the incident with a plain `Step::None`.
//!
//! A reset during the alarm (brown-out when the modem transmits, watchdog) loses the RAM state;
//! the draft in the journal then tells the app that a fall happened with an unknown outcome
//! (decision 41, the team chose this on 2026-12-19).

use crate::incident::Step;
use crate::modem::{Action, Position};
use crate::proto::{COORD_UNKNOWN, FallCancel, Packet, PacketType, event_timestamp};

/// A closed fall incident, ready for `Delivery::record`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FallReady {
    /// Uptime in seconds when the fall was detected (the journal's `event_s`).
    pub event_s: u32,
    /// The fall packet.
    pub packet: Packet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Open {
    event_s: u32,
    timestamp_s: u32,
    duration_ms: u32,
    position: Option<Position>,
}

/// Collects one fall record at a time. See the module documentation for the order of calls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FallRecorder {
    open: Option<Open>,
}

impl FallRecorder {
    /// Nothing recorded.
    pub const fn new() -> Self {
        Self { open: None }
    }

    /// The incident answered a detected fall with `step`. Only [`Step::CountdownStarted`] opens
    /// a record; a fall ignored on charge or during a running incident records nothing.
    /// `uptime_s` and `clock` (Unix seconds, if known) must be read at detection.
    ///
    /// Returns the draft to store at once with `Delivery::record_draft` (decision 41): the same
    /// fall with the outcome [`FallCancel::Unknown`] and no position. It reaches the app only if
    /// the belt restarts before the incident is closed.
    pub fn fall_detected(
        &mut self,
        step: Step,
        uptime_s: u32,
        clock: Option<u32>,
        duration_ms: u32,
    ) -> Option<FallReady> {
        if step != Step::CountdownStarted {
            return None;
        }
        let open = Open {
            event_s: uptime_s,
            timestamp_s: event_timestamp(clock, uptime_s),
            duration_ms,
            position: None,
        };
        self.open = Some(open);
        Some(open.ready(FallCancel::Unknown))
    }

    /// Any other step of the incident: keeps the position from the end of the sequence.
    pub fn step(&mut self, step: Step) {
        if let (Some(open), Step::Modem(Action::Finished(outcome))) = (&mut self.open, step) {
            open.position = outcome.position;
        }
    }

    /// The record, once the incident is closed. Pass `Incident::fall_cancel()`: it is `None`
    /// while the button can still change the outcome. Returns the record once.
    pub fn take(&mut self, cancel: Option<FallCancel>) -> Option<FallReady> {
        let cancel = cancel?;
        Some(self.open.take()?.ready(cancel))
    }
}

impl Open {
    fn ready(&self, cancel: FallCancel) -> FallReady {
        let (lat_e7, lon_e7) = match self.position {
            Some(p) => (p.lat_e7, p.lon_e7),
            None => (COORD_UNKNOWN, COORD_UNKNOWN),
        };
        FallReady {
            event_s: self.event_s,
            packet: Packet {
                ptype: PacketType::FallEvent,
                timestamp_s: self.timestamp_s,
                value_a: self.duration_ms,
                lat_e7,
                lon_e7,
                value_b: cancel as u16,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modem::MIN_PLAUSIBLE_UNIX_S;
    use crate::modem::Outcome;

    const NOW_UNIX: u32 = 1_800_000_000;

    fn finished(position: Option<Position>) -> Step {
        Step::Modem(Action::Finished(Outcome {
            sms_sent: true,
            call_placed: true,
            position,
            sms_ref: None,
            followup_sms_sent: false,
            user_cancelled: false,
            all_clear_sms_sent: false,
        }))
    }

    fn here() -> Position {
        Position {
            lat_e7: 512_345_678,
            lon_e7: 714_567_890,
        }
    }

    #[test]
    fn the_draft_has_the_unknown_outcome_and_no_position() {
        let mut rec = FallRecorder::new();
        let draft = rec.fall_detected(Step::CountdownStarted, 100, Some(NOW_UNIX), 4_500);
        assert_eq!(
            draft,
            Some(FallReady {
                event_s: 100,
                packet: Packet {
                    ptype: PacketType::FallEvent,
                    timestamp_s: NOW_UNIX,
                    value_a: 4_500,
                    lat_e7: COORD_UNKNOWN,
                    lon_e7: COORD_UNKNOWN,
                    value_b: FallCancel::Unknown as u16,
                },
            })
        );
        // the final record differs only in what the incident found out
        rec.step(finished(Some(here())));
        let ready = rec.take(Some(FallCancel::NotCancelled)).unwrap();
        assert_eq!(ready.event_s, 100);
        assert_eq!(ready.packet.timestamp_s, NOW_UNIX);
        assert_eq!(ready.packet.value_a, 4_500);
    }

    #[test]
    fn an_ignored_fall_has_no_draft() {
        let mut rec = FallRecorder::new();
        assert_eq!(rec.fall_detected(Step::None, 100, None, 0), None);
    }

    #[test]
    fn nothing_before_a_fall() {
        let mut rec = FallRecorder::new();
        assert_eq!(rec.take(Some(FallCancel::NotCancelled)), None);
    }

    #[test]
    fn a_fall_cancelled_in_time_without_clock_or_position() {
        let mut rec = FallRecorder::new();
        rec.fall_detected(Step::CountdownStarted, 100, None, 4_500);
        rec.step(Step::CancelledInTime);
        assert_eq!(
            rec.take(Some(FallCancel::InTime)),
            Some(FallReady {
                event_s: 100,
                packet: Packet {
                    ptype: PacketType::FallEvent,
                    timestamp_s: 100,
                    value_a: 4_500,
                    lat_e7: COORD_UNKNOWN,
                    lon_e7: COORD_UNKNOWN,
                    value_b: FallCancel::InTime as u16,
                },
            })
        );
    }

    #[test]
    fn the_record_waits_for_the_closed_incident_and_is_given_once() {
        let mut rec = FallRecorder::new();
        rec.fall_detected(Step::CountdownStarted, 7, None, 0);
        assert_eq!(rec.take(None), None);
        assert!(rec.take(Some(FallCancel::NotCancelled)).is_some());
        assert_eq!(rec.take(Some(FallCancel::NotCancelled)), None);
    }

    #[test]
    fn a_known_clock_gives_the_unix_time() {
        let mut rec = FallRecorder::new();
        rec.fall_detected(Step::CountdownStarted, 100, Some(NOW_UNIX), 0);
        let ready = rec.take(Some(FallCancel::NotCancelled)).unwrap();
        assert_eq!(ready.event_s, 100);
        assert_eq!(ready.packet.timestamp_s, NOW_UNIX);
        assert!(ready.packet.has_time());
    }

    #[test]
    fn an_implausible_clock_is_not_a_time() {
        let mut rec = FallRecorder::new();
        rec.fall_detected(
            Step::CountdownStarted,
            100,
            Some(MIN_PLAUSIBLE_UNIX_S - 1),
            0,
        );
        let ready = rec.take(Some(FallCancel::NotCancelled)).unwrap();
        assert_eq!(ready.packet.timestamp_s, 100);
        assert!(!ready.packet.has_time());
    }

    #[test]
    fn the_position_from_the_end_of_the_sequence_is_used() {
        let mut rec = FallRecorder::new();
        rec.fall_detected(Step::CountdownStarted, 100, None, 0);
        rec.step(Step::Modem(Action::Wait { ms: 1_000 }));
        rec.step(finished(Some(here())));
        let ready = rec.take(Some(FallCancel::NotCancelled)).unwrap();
        assert_eq!(ready.packet.lat_e7, here().lat_e7);
        assert_eq!(ready.packet.lon_e7, here().lon_e7);
        assert!(ready.packet.has_position());
    }

    #[test]
    fn a_sequence_without_a_fix_leaves_the_position_unknown() {
        let mut rec = FallRecorder::new();
        rec.fall_detected(Step::CountdownStarted, 100, None, 0);
        rec.step(finished(None));
        let ready = rec.take(Some(FallCancel::NotCancelled)).unwrap();
        assert!(!ready.packet.has_position());
    }

    #[test]
    fn an_ignored_fall_records_nothing() {
        let mut rec = FallRecorder::new();
        rec.fall_detected(Step::None, 100, None, 4_500);
        assert_eq!(rec.take(Some(FallCancel::NotCancelled)), None);
    }

    #[test]
    fn an_ignored_fall_does_not_overwrite_the_running_one() {
        let mut rec = FallRecorder::new();
        rec.fall_detected(Step::CountdownStarted, 100, None, 4_500);
        rec.fall_detected(Step::None, 200, None, 9_999);
        let ready = rec.take(Some(FallCancel::NotCancelled)).unwrap();
        assert_eq!(ready.event_s, 100);
        assert_eq!(ready.packet.value_a, 4_500);
    }

    #[test]
    fn steps_without_an_open_record_do_nothing() {
        let mut rec = FallRecorder::new();
        rec.step(finished(Some(here())));
        assert_eq!(rec.take(Some(FallCancel::NotCancelled)), None);
    }

    // ----- With the real Incident: every step goes to the recorder, take after every call -----

    use crate::alarm::DEFAULT_COUNTDOWN_MS;
    use crate::incident::{DEFAULT_CALL_CAP_MS, Incident, Phase};
    use crate::modem::{Command, Event, FinalResult, SequenceConfig};

    const CAP_MS: u32 = 5_000;

    struct Rig {
        inc: Incident,
        rec: FallRecorder,
        ready: Option<FallReady>,
    }

    impl Rig {
        fn new(call_cap_ms: u32) -> Self {
            let cfg = SequenceConfig {
                followup_max_polls: 1,
                ..SequenceConfig::default()
            };
            Self {
                inc: Incident::new(DEFAULT_COUNTDOWN_MS, cfg, call_cap_ms),
                rec: FallRecorder::new(),
                ready: None,
            }
        }

        /// Feed a step to the recorder and try to take the record, as the firmware would.
        fn after(&mut self, step: Step) -> Step {
            self.rec.step(step);
            if let Some(r) = self.rec.take(self.inc.fall_cancel()) {
                assert!(self.ready.is_none(), "record given twice");
                self.ready = Some(r);
            }
            step
        }

        fn fall(&mut self, uptime_s: u32) {
            let step = self.inc.fall_detected(false);
            self.rec.fall_detected(step, uptime_s, None, 4_500);
            self.after(step);
        }

        /// Answer the modem until the sequence finishes; the GNSS query finds `fix`.
        fn run_modem(&mut self, mut step: Step, fix: Option<Position>) {
            for _ in 0..30 {
                step = match step {
                    Step::Modem(Action::Finished(_)) => return,
                    Step::Modem(Action::Send { cmd, .. }) => match cmd {
                        Command::SmsBegin => {
                            let s = self.inc.modem_event(Event::Prompt);
                            self.after(s)
                        }
                        Command::GnssQuery => {
                            let s = self.inc.modem_event(Event::GnssInfo(fix));
                            self.after(s);
                            let s = self.inc.modem_event(Event::Final(FinalResult::Ok));
                            self.after(s)
                        }
                        _ => {
                            let s = self.inc.modem_event(Event::Final(FinalResult::Ok));
                            self.after(s)
                        }
                    },
                    Step::Modem(Action::Wait { .. }) => {
                        let s = self.inc.modem_event(Event::DelayElapsed);
                        self.after(s)
                    }
                    other => panic!("unexpected {other:?}"),
                };
            }
            panic!("sequence did not finish");
        }

        fn expire_countdown(&mut self, fix: Option<Position>) {
            let s = self.inc.tick(DEFAULT_COUNTDOWN_MS);
            let s = self.after(s);
            self.run_modem(s, fix);
        }
    }

    #[test]
    fn rig_call_cap_closes_with_the_position() {
        let mut rig = Rig::new(CAP_MS);
        rig.fall(100);
        rig.expire_countdown(Some(here()));
        assert_eq!(rig.inc.phase(), Phase::CallOpen);
        assert_eq!(
            rig.ready, None,
            "the button still works while the call is open"
        );
        let s = rig.inc.tick(CAP_MS);
        rig.after(s);
        assert_eq!(rig.inc.phase(), Phase::Over);
        let ready = rig.ready.expect("record after the call cap");
        assert_eq!(ready.event_s, 100);
        assert_eq!(ready.packet.value_a, 4_500);
        assert_eq!(ready.packet.value_b, FallCancel::NotCancelled as u16);
        assert_eq!(ready.packet.lat_e7, here().lat_e7);
    }

    #[test]
    fn rig_call_end_closes_without_a_fix() {
        let mut rig = Rig::new(DEFAULT_CALL_CAP_MS);
        rig.fall(100);
        rig.expire_countdown(None);
        let s = rig.inc.call_ended();
        rig.after(s);
        assert_eq!(rig.inc.phase(), Phase::Over);
        let ready = rig.ready.expect("record after the call end");
        assert!(!ready.packet.has_position());
    }

    #[test]
    fn rig_button_after_the_alarm_keeps_the_position() {
        let mut rig = Rig::new(DEFAULT_CALL_CAP_MS);
        rig.fall(100);
        rig.expire_countdown(Some(here()));
        // "I'm OK" while the call is open: hang up, all-clear SMS, a second Finished
        let s = rig.inc.button();
        let s = rig.after(s);
        rig.run_modem(s, None);
        assert_eq!(rig.inc.phase(), Phase::Over);
        let ready = rig.ready.expect("record after the all-clear");
        assert_eq!(ready.packet.value_b, FallCancel::AfterAlarm as u16);
        assert_eq!(ready.packet.lat_e7, here().lat_e7);
    }

    #[test]
    fn rig_cancel_in_time() {
        let mut rig = Rig::new(DEFAULT_CALL_CAP_MS);
        rig.fall(100);
        let s = rig.inc.button();
        rig.after(s);
        let ready = rig.ready.expect("record after the cancel");
        assert_eq!(ready.packet.value_b, FallCancel::InTime as u16);
    }

    #[test]
    fn a_new_fall_replaces_a_record_nobody_took() {
        // Firmware bug (take not called), but the new record must not mix in the old one.
        let mut rec = FallRecorder::new();
        rec.fall_detected(Step::CountdownStarted, 100, None, 1_000);
        rec.step(finished(Some(here())));
        rec.fall_detected(Step::CountdownStarted, 500, None, 2_000);
        rec.step(Step::CancelledInTime);
        let ready = rec.take(Some(FallCancel::InTime)).unwrap();
        assert_eq!(ready.event_s, 500);
        assert_eq!(ready.packet.value_a, 2_000);
        assert!(!ready.packet.has_position());
    }

    #[test]
    fn a_new_fall_does_not_inherit_the_old_position() {
        let mut rec = FallRecorder::new();
        rec.fall_detected(Step::CountdownStarted, 100, None, 0);
        rec.step(finished(Some(here())));
        rec.take(Some(FallCancel::NotCancelled)).unwrap();
        rec.fall_detected(Step::CountdownStarted, 500, None, 0);
        rec.step(Step::CancelledInTime);
        let ready = rec.take(Some(FallCancel::InTime)).unwrap();
        assert_eq!(ready.event_s, 500);
        assert!(!ready.packet.has_position());
    }
}
