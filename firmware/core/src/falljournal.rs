// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review and understand it before use.
//! Fall incident to journal: the glue the firmware loop calls (decisions 33, 34, 41).
//!
//! Not detection (rule A3.3): it takes what [`crate::incident::Incident`] returned and stores the
//! fall record through [`Delivery`]:
//! - on [`Step::CountdownStarted`] the draft goes to the journal at once, held back;
//! - when the incident is closed the final record is stored and the draft is buried.
//!
//! A flash error never drops the final record: it stays here and every later call to
//! [`FallJournal::step`] or [`FallJournal::flush`] tries again. Only one final record waits: if
//! the flash still fails when the next incident closes, the older outcome is lost; its draft, if
//! it was stored, is released and goes out as "outcome unknown". Only a fall whose draft and
//! final record both failed is lost completely.

use crate::delivery::Delivery;
use crate::fallrecord::{FallReady, FallRecorder};
use crate::flashlog::{Error, Flash, FlashLog};
use crate::incident::Step;
use crate::proto::FallCancel;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pending {
    ready: FallReady,
    ready_s: u32,
    draft: Option<u32>,
}

/// Fall records from incident steps to the journal. One per belt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FallJournal {
    recorder: FallRecorder,
    /// Seq of the draft of the open incident, if storing it worked.
    draft: Option<u32>,
    /// A final record not stored yet.
    pending: Option<Pending>,
}

impl FallJournal {
    /// Nothing recorded.
    pub const fn new() -> Self {
        Self {
            recorder: FallRecorder::new(),
            draft: None,
            pending: None,
        }
    }

    /// Call with the result of `Incident::fall_detected`. `uptime_s` and `clock` (Unix seconds,
    /// if known) are read at detection; `duration_ms` comes from the detector (decision 40).
    ///
    /// On `Err` the draft is not stored; the final record is still stored when the incident
    /// closes, so only a reset during this alarm would lose the fall.
    pub fn fall_detected<F: Flash, const N: usize>(
        &mut self,
        log: &mut FlashLog<F>,
        delivery: &mut Delivery<N>,
        step: Step,
        uptime_s: u32,
        clock: Option<u32>,
        duration_ms: u32,
    ) -> Result<(), Error<F::Error>> {
        let Some(draft) = self
            .recorder
            .fall_detected(step, uptime_s, clock, duration_ms)
        else {
            return Ok(());
        };
        self.draft = Some(delivery.record_draft(log, draft.event_s, draft.packet)?);
        Ok(())
    }

    /// Call after every other call into the incident (`tick`, `button`, `modem_event`,
    /// `call_ended`) with the step it returned, `Incident::fall_cancel()` and the uptime now.
    /// `tick` matters even when it returns [`Step::None`]: the call cap closes the incident so.
    ///
    /// On `Err` the final record waits here; the next call retries it.
    pub fn step<F: Flash, const N: usize>(
        &mut self,
        log: &mut FlashLog<F>,
        delivery: &mut Delivery<N>,
        step: Step,
        cancel: Option<FallCancel>,
        now_s: u32,
    ) -> Result<(), Error<F::Error>> {
        self.note(delivery, step, cancel, now_s);
        self.flush(log, delivery)
    }

    /// [`FallJournal::step`] without touching the flash, for a caller that spaces out retries
    /// after an error: call it after every incident call and [`FallJournal::flush`] when due.
    pub fn note<const N: usize>(
        &mut self,
        delivery: &mut Delivery<N>,
        step: Step,
        cancel: Option<FallCancel>,
        now_s: u32,
    ) {
        self.recorder.step(step);
        if let Some(ready) = self.recorder.take(cancel) {
            let new = Pending {
                ready,
                ready_s: now_s,
                draft: self.draft.take(),
            };
            if let Some(Pending {
                draft: Some(old), ..
            }) = self.pending.replace(new)
            {
                // That final record is lost: let its draft tell the app about the fall.
                delivery.release_draft(old);
            }
        }
    }

    /// Retry a final record that the flash refused. [`FallJournal::step`] already does this.
    pub fn flush<F: Flash, const N: usize>(
        &mut self,
        log: &mut FlashLog<F>,
        delivery: &mut Delivery<N>,
    ) -> Result<(), Error<F::Error>> {
        if let Some(p) = self.pending {
            delivery.finish_draft(log, p.draft, p.ready.event_s, p.ready_s, p.ready.packet)?;
            self.pending = None;
        }
        Ok(())
    }

    /// A final record waits for the flash.
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alarm::DEFAULT_COUNTDOWN_MS;
    use crate::delivery::Outgoing;
    use crate::incident::{DEFAULT_CALL_CAP_MS, Incident};
    use crate::modem::SequenceConfig;
    use crate::proto::{Packet, PacketType};
    use crate::testflash::{PowerCut, RamFlash};
    use crate::timewait::DEFAULT_WAIT_S;
    use std::vec::Vec;

    const UNIX: u32 = 1_781_000_000;

    struct Belt {
        log: FlashLog<RamFlash>,
        d: Delivery<4>,
        fj: FallJournal,
        inc: Incident,
    }

    fn belt() -> Belt {
        let log = FlashLog::open(RamFlash::new(6)).unwrap();
        let mut d = Delivery::new(log.next_boot(), DEFAULT_WAIT_S);
        d.set_link(true, 247);
        Belt {
            log,
            d,
            fj: FallJournal::new(),
            inc: Incident::new(
                DEFAULT_COUNTDOWN_MS,
                SequenceConfig::default(),
                DEFAULT_CALL_CAP_MS,
            ),
        }
    }

    impl Belt {
        fn fall(&mut self, uptime_s: u32, duration_ms: u32) -> Result<(), Error<PowerCut>> {
            let step = self.inc.fall_detected(false);
            self.fj.fall_detected(
                &mut self.log,
                &mut self.d,
                step,
                uptime_s,
                Some(UNIX + uptime_s),
                duration_ms,
            )
        }

        fn button(&mut self, now_s: u32) -> Result<(), Error<PowerCut>> {
            let step = self.inc.button();
            let cancel = self.inc.fall_cancel();
            self.fj
                .step(&mut self.log, &mut self.d, step, cancel, now_s)
        }

        /// Everything the app would get now, each confirmed.
        fn drain(&mut self, now_s: u32) -> Vec<Packet> {
            let mut got = Vec::new();
            while let Some(out) = self
                .d
                .poll(&mut self.log, now_s, Some(UNIX + now_s))
                .unwrap()
            {
                got.push(decode(&out));
                self.d.confirmed(&mut self.log, &out, true).unwrap();
            }
            got
        }

        fn fail_writes(&mut self, fail: bool) {
            self.log.flash_mut().budget = if fail { Some(0) } else { None };
        }
    }

    fn decode(out: &Outgoing) -> Packet {
        Packet::decode(out.bytes()).unwrap()
    }

    #[test]
    fn the_draft_is_held_and_only_the_final_record_goes_out() {
        let mut b = belt();
        b.fall(100, 4_500).unwrap();
        assert!(b.drain(101).is_empty(), "the draft must not go out");
        b.button(105).unwrap();
        let got = b.drain(106);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].ptype, PacketType::FallEvent);
        assert_eq!(got[0].value_b, FallCancel::InTime as u16);
        assert_eq!(got[0].value_a, 4_500);
        assert_eq!(got[0].timestamp_s, UNIX + 100);
        assert!(b.drain(107).is_empty());
    }

    #[test]
    fn a_restart_during_the_alarm_sends_the_draft() {
        let mut b = belt();
        b.fall(100, 4_500).unwrap();
        // Reboot: RAM is gone, the journal stays.
        let mut log = FlashLog::open(b.log.into_inner()).unwrap();
        let mut d = Delivery::<4>::new(log.next_boot(), DEFAULT_WAIT_S);
        d.set_link(true, 247);
        let out = d.poll(&mut log, 5, Some(UNIX + 200)).unwrap().unwrap();
        assert_eq!(decode(&out).value_b, FallCancel::Unknown as u16);
    }

    #[test]
    fn a_fall_the_incident_ignores_records_nothing() {
        let mut b = belt();
        b.fall(100, 1).unwrap();
        let before = b.log.next_seq();
        b.fall(110, 2).unwrap(); // the incident runs: ignored
        assert_eq!(b.log.next_seq(), before);
    }

    #[test]
    fn a_lost_draft_does_not_lose_the_final_record() {
        let mut b = belt();
        b.fail_writes(true);
        assert!(b.fall(100, 4_500).is_err());
        b.fail_writes(false);
        b.button(105).unwrap();
        let got = b.drain(106);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].value_b, FallCancel::InTime as u16);
    }

    #[test]
    fn a_refused_final_record_waits_and_is_stored_later() {
        let mut b = belt();
        b.fall(100, 4_500).unwrap();
        b.fail_writes(true);
        assert!(b.button(105).is_err());
        assert!(b.fj.pending());
        b.fail_writes(false);
        assert!(b.drain(106).is_empty(), "the draft stays held meanwhile");
        b.fj.flush(&mut b.log, &mut b.d).unwrap();
        assert!(!b.fj.pending());
        let got = b.drain(107);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].value_b, FallCancel::InTime as u16);
    }

    #[test]
    fn a_retried_final_record_buries_its_own_draft_after_a_newer_fall() {
        let mut b = belt();
        b.fall(100, 1).unwrap();
        b.fail_writes(true);
        assert!(b.button(105).is_err());
        b.fail_writes(false);
        // A new fall before the retry: its draft must stay held.
        b.fall(200, 2).unwrap();
        b.fj.flush(&mut b.log, &mut b.d).unwrap();
        let got = b.drain(201);
        assert_eq!(got.len(), 1, "only the first fall's final record: {got:?}");
        assert_eq!(got[0].value_a, 1);
        assert_eq!(got[0].value_b, FallCancel::InTime as u16);
        b.button(205).unwrap();
        let got = b.drain(206);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].value_a, 2);
    }

    #[test]
    fn a_lost_final_record_releases_its_held_draft() {
        let mut b = belt();
        b.fall(100, 1).unwrap(); // draft stored and held
        b.fail_writes(true);
        assert!(b.button(105).is_err()); // final waits
        assert!(b.fall(200, 2).is_err()); // second draft lost
        assert!(b.button(205).is_err()); // second final replaces the first
        b.fail_writes(false);
        b.fj.flush(&mut b.log, &mut b.d).unwrap();
        let got = b.drain(206);
        assert_eq!(got.len(), 2, "first fall as unknown, second final: {got:?}");
        let first = got.iter().find(|p| p.value_a == 1).unwrap();
        assert_eq!(first.value_b, FallCancel::Unknown as u16);
        let second = got.iter().find(|p| p.value_a == 2).unwrap();
        assert_eq!(second.value_b, FallCancel::InTime as u16);
    }

    #[test]
    fn steps_without_a_closed_incident_store_nothing() {
        let mut b = belt();
        let before = b.log.next_seq();
        b.fj.step(&mut b.log, &mut b.d, Step::None, None, 5)
            .unwrap();
        assert_eq!(b.log.next_seq(), before);
        assert!(!b.fj.pending());
    }
}
