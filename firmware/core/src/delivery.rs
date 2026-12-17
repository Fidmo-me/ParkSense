// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-17); the team must review and understand it before use.
//! Delivery of journal events to the app over BLE (decisions 33, 34, 36).
//!
//! The belt sends one journal record at a time as a BLE indication. The phone's Bluetooth stack
//! confirms it, and only then the record is marked sent in the journal (decision 36). The app
//! writes nothing to the belt.
//!
//! Rules:
//! - an event with a time goes at once; an event without one waits in [`TimeWait`] for the time
//!   (decision 34) and leaves with a backfilled time or, after the deadline, as "time unknown";
//! - the oldest unsent record goes first, but a record that is still waiting is skipped, so a
//!   later event can arrive in the app before an earlier one;
//! - one indication in flight; no confirmation, a failed one, a link drop or
//!   [`CONFIRM_TIMEOUT_S`] without an answer sends the same record again;
//! - unsent records from an earlier power-on go at once as "time unknown": their uptime belongs
//!   to another power-on and cannot be backfilled.
//!
//! Flash errors are returned to the caller, nothing is lost:
//! - a failed `mark_sent` leaves the record unsent, so it goes out again. The app gets the same
//!   bytes twice and drops the second copy (decision 14). If the write keeps failing, the same
//!   record is offered again and again: the firmware should slow down after an error;
//! - a failed `set_time` keeps the time in RAM and retries it on the next `poll`; until it is
//!   stored, `poll` keeps returning the error and sends nothing, so the event never leaves
//!   without the time it already has.
//!
//! New records must be written through [`Delivery::record`]: a direct `FlashLog::append` is not
//! seen by the "nothing to send" shortcut and could wait until the next change.

use crate::flashlog::{Error, Flash, FlashLog};
use crate::proto::{PACKET_LEN, Packet};
use crate::timewait::TimeWait;

/// Smallest ATT MTU that fits one packet in one indication: 3 bytes of ATT header + packet.
/// The default MTU of 23 leaves only 20 bytes. The phone asks for the MTU; the belt only sets
/// the largest one it accepts [from memory of the BLE Core spec, NOT VERIFIED]. Below this MTU
/// nothing is sent and events stay in the journal: the two-notification fallback of decision 2
/// is not written yet.
pub const MIN_MTU: u16 = 3 + PACKET_LEN as u16;

/// Send again after this many seconds without a confirmation (the ATT transaction timeout).
pub const CONFIRM_TIMEOUT_S: u32 = 30;

/// A packet to send as one indication.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outgoing {
    pub seq: u32,
    pub bytes: [u8; PACKET_LEN],
}

/// Delivery state for one power-on. `N` is the number of events that can wait for the time.
pub struct Delivery<const N: usize> {
    wait: TimeWait<N>,
    boot: u16,
    link_ready: bool,
    /// The record sent and not confirmed yet, with the uptime when it was sent.
    in_flight: Option<(u32, u32)>,
    /// A backfilled time whose write to flash failed: `(seq, unix_s)`, retried on `poll`.
    unwritten_time: Option<(u32, u32)>,
    /// The last scan found nothing to send and no record changed since: skip the next scan.
    /// Only `record` and released waits change what a scan can find. Always `false` while
    /// something is in flight, because only an empty scan sets it.
    idle: bool,
}

impl<const N: usize> Delivery<N> {
    /// `boot` is [`FlashLog::next_boot`] read once at power-on; `wait_s` is how long an event
    /// waits for the time (see [`crate::timewait::DEFAULT_WAIT_S`]).
    pub const fn new(boot: u16, wait_s: u32) -> Self {
        Self {
            wait: TimeWait::new(wait_s),
            boot,
            link_ready: false,
            in_flight: None,
            unwritten_time: None,
            idle: false,
        }
    }

    /// Store a new event in the journal and return its sequence number.
    ///
    /// `ready_s` is when the wait for the time starts (end of the alarm or of the FoG episode,
    /// decision 34). An event without a time that finds the wait queue full is not held back:
    /// it goes as "time unknown".
    pub fn record<F: Flash>(
        &mut self,
        log: &mut FlashLog<F>,
        event_s: u32,
        ready_s: u32,
        packet: Packet,
    ) -> Result<u32, Error<F::Error>> {
        let seq = log.append(self.boot, event_s, packet)?;
        if !packet.has_time() {
            // Err means the queue is full: the record simply is not waiting.
            let _ = self.wait.push(seq, event_s, ready_s);
        }
        self.idle = false;
        Ok(seq)
    }

    /// Report the link state: the app subscribed to indications and the negotiated ATT MTU.
    /// Losing the link drops the indication in flight; the record goes again later.
    pub fn set_link(&mut self, subscribed: bool, mtu: u16) {
        let ready = subscribed && mtu >= MIN_MTU;
        if !ready {
            self.in_flight = None;
        }
        self.link_ready = ready;
    }

    /// Store times that arrived, then return the next packet to indicate, if any.
    ///
    /// Read `now_s` (uptime) and `unix_now` at the same moment, see [`TimeWait::pop_ready`].
    pub fn poll<F: Flash>(
        &mut self,
        log: &mut FlashLog<F>,
        now_s: u32,
        unix_now: Option<u32>,
    ) -> Result<Option<Outgoing>, Error<F::Error>> {
        if let Some((seq, unix_s)) = self.unwritten_time {
            store_time(log, seq, unix_s)?;
            self.unwritten_time = None;
            self.idle = false;
        }
        while let Some(released) = self.wait.pop_ready(now_s, unix_now) {
            self.idle = false;
            if let Some(unix_s) = released.unix_s
                && let Err(e) = store_time(log, released.seq, unix_s)
            {
                // The record left the wait queue: keep the time here, or it would go unknown.
                self.unwritten_time = Some((released.seq, unix_s));
                return Err(e);
            }
        }

        if let Some((_, since_s)) = self.in_flight
            && now_s.saturating_sub(since_s) >= CONFIRM_TIMEOUT_S
        {
            self.in_flight = None;
        }

        if !self.link_ready || self.in_flight.is_some() || self.idle {
            return Ok(None);
        }

        let mut cursor = log.oldest();
        while let Some(record) = log.next(&mut cursor)? {
            if record.sent || self.wait.contains(record.seq) {
                continue;
            }
            self.in_flight = Some((record.seq, now_s));
            return Ok(Some(Outgoing {
                seq: record.seq,
                bytes: record.packet_to_send().encode(),
            }));
        }
        self.idle = true;
        Ok(None)
    }

    /// Report the result of the indication for record `seq`: `ok` when the phone confirmed it.
    /// An answer for another record, or with nothing in flight (for example a late answer after
    /// a link drop), does nothing.
    pub fn confirmed<F: Flash>(
        &mut self,
        log: &mut FlashLog<F>,
        seq: u32,
        ok: bool,
    ) -> Result<(), Error<F::Error>> {
        if !matches!(self.in_flight, Some((s, _)) if s == seq) {
            return Ok(());
        }
        self.in_flight = None;
        if ok {
            match log.mark_sent(seq) {
                // Already marked, or erased by the ring meanwhile: nothing left to do.
                Ok(()) | Err(Error::AlreadySet | Error::NotFound) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

/// Write a backfilled time into the journal.
fn store_time<F: Flash>(
    log: &mut FlashLog<F>,
    seq: u32,
    unix_s: u32,
) -> Result<(), Error<F::Error>> {
    match log.set_time(seq, unix_s) {
        // Erased by the ring, time already written, or already sent: nothing to do.
        Ok(()) | Err(Error::NotFound | Error::AlreadySet | Error::AlreadySent) => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{COORD_UNKNOWN, PacketType};
    use crate::testflash::RamFlash;
    use crate::timewait::DEFAULT_WAIT_S;

    const UNIX: u32 = 1_781_000_000; // mid-2026, plausible
    const W: u32 = DEFAULT_WAIT_S;

    /// A fall at uptime `event_s`; `time` is its real unix time if the belt knew it.
    fn fall(event_s: u32, time: Option<u32>) -> Packet {
        Packet {
            ptype: PacketType::FallEvent,
            timestamp_s: time.unwrap_or(event_s),
            value_a: event_s,
            lat_e7: COORD_UNKNOWN,
            lon_e7: COORD_UNKNOWN,
            value_b: 0,
        }
    }

    fn setup() -> (FlashLog<RamFlash>, Delivery<4>) {
        let log = FlashLog::open(RamFlash::new(4)).unwrap();
        let d = Delivery::new(log.next_boot(), W);
        (log, d)
    }

    fn sent(out: Option<Outgoing>) -> Packet {
        Packet::decode(&out.expect("nothing sent").bytes).unwrap()
    }

    #[test]
    fn nothing_goes_out_without_a_subscribed_link() {
        let (mut log, mut d) = setup();
        d.record(&mut log, 5, 5, fall(5, Some(UNIX))).unwrap();
        assert_eq!(d.poll(&mut log, 6, None).unwrap(), None);
        d.set_link(false, 100);
        assert_eq!(d.poll(&mut log, 7, None).unwrap(), None);
        d.set_link(true, 100);
        assert_eq!(
            sent(d.poll(&mut log, 8, None).unwrap()),
            fall(5, Some(UNIX))
        );
    }

    #[test]
    fn default_mtu_is_too_small_for_a_packet() {
        let (mut log, mut d) = setup();
        d.record(&mut log, 5, 5, fall(5, Some(UNIX))).unwrap();
        d.set_link(true, 23);
        assert_eq!(d.poll(&mut log, 6, None).unwrap(), None);
        d.set_link(true, MIN_MTU - 1);
        assert_eq!(d.poll(&mut log, 7, None).unwrap(), None);
        d.set_link(true, MIN_MTU);
        assert!(d.poll(&mut log, 8, None).unwrap().is_some());
    }

    #[test]
    fn event_without_time_waits_then_goes_as_unknown() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        d.record(&mut log, 100, 140, fall(100, None)).unwrap();
        assert_eq!(d.poll(&mut log, 140 + W - 1, None).unwrap(), None);
        let p = sent(d.poll(&mut log, 140 + W, None).unwrap());
        assert_eq!(p, fall(100, None));
        assert!(!p.has_time());
    }

    #[test]
    fn time_arriving_is_backfilled_into_the_journal_and_the_packet() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let seq = d.record(&mut log, 100, 140, fall(100, None)).unwrap();
        let p = sent(d.poll(&mut log, 300, Some(UNIX)).unwrap());
        assert_eq!(p.timestamp_s, UNIX - 200);
        assert_eq!(log.find(seq).unwrap().unix_s, Some(UNIX - 200));
    }

    #[test]
    fn one_indication_in_flight_and_confirm_marks_sent() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        let b = d.record(&mut log, 2, 2, fall(2, Some(UNIX + 1))).unwrap();
        assert_eq!(d.poll(&mut log, 3, None).unwrap().unwrap().seq, a);
        // Not confirmed yet: nothing else goes out.
        assert_eq!(d.poll(&mut log, 4, None).unwrap(), None);
        d.confirmed(&mut log, a, true).unwrap();
        assert!(log.find(a).unwrap().sent);
        assert!(!log.find(b).unwrap().sent);
        assert_eq!(d.poll(&mut log, 5, None).unwrap().unwrap().seq, b);
        d.confirmed(&mut log, b, true).unwrap();
        assert_eq!(d.poll(&mut log, 6, None).unwrap(), None);
    }

    #[test]
    fn failed_confirmation_sends_again() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        assert_eq!(d.poll(&mut log, 2, None).unwrap().unwrap().seq, a);
        d.confirmed(&mut log, a, false).unwrap();
        assert!(!log.find(a).unwrap().sent);
        assert_eq!(d.poll(&mut log, 3, None).unwrap().unwrap().seq, a);
    }

    #[test]
    fn link_lost_in_flight_sends_again_after_reconnect() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        assert!(d.poll(&mut log, 2, None).unwrap().is_some());
        d.set_link(false, 0);
        // A late confirmation after the link is gone must not mark anything.
        d.confirmed(&mut log, a, true).unwrap();
        assert!(!log.find(a).unwrap().sent);
        d.set_link(true, 100);
        assert_eq!(d.poll(&mut log, 3, None).unwrap().unwrap().seq, a);
    }

    #[test]
    fn no_confirmation_for_too_long_sends_again() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        assert!(d.poll(&mut log, 10, None).unwrap().is_some());
        assert_eq!(
            d.poll(&mut log, 10 + CONFIRM_TIMEOUT_S - 1, None).unwrap(),
            None
        );
        assert_eq!(
            d.poll(&mut log, 10 + CONFIRM_TIMEOUT_S, None)
                .unwrap()
                .unwrap()
                .seq,
            a
        );
    }

    #[test]
    fn confirmation_with_nothing_in_flight_is_ignored() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        d.confirmed(&mut log, a, true).unwrap();
        assert!(!log.find(a).unwrap().sent);
    }

    #[test]
    fn oldest_first_and_waiting_events_are_skipped() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let waiting = d.record(&mut log, 1, 1, fall(1, None)).unwrap();
        let b = d.record(&mut log, 2, 2, fall(2, Some(UNIX))).unwrap();
        let c = d.record(&mut log, 3, 3, fall(3, Some(UNIX + 1))).unwrap();
        for want in [b, c] {
            assert_eq!(d.poll(&mut log, 4, None).unwrap().unwrap().seq, want);
            d.confirmed(&mut log, want, true).unwrap();
        }
        assert_eq!(d.poll(&mut log, 5, None).unwrap(), None);
        assert_eq!(d.poll(&mut log, 1 + W, None).unwrap().unwrap().seq, waiting);
    }

    #[test]
    fn events_from_an_earlier_power_on_go_at_once_and_sent_ones_stay_sent() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        let b = d.record(&mut log, 2, 2, fall(2, None)).unwrap();
        assert_eq!(d.poll(&mut log, 3, None).unwrap().unwrap().seq, a);
        d.confirmed(&mut log, a, true).unwrap();
        // Reboot: b was still waiting for the time; its uptime cannot be backfilled now.
        let mut log = FlashLog::open(log.into_inner()).unwrap();
        let mut d = Delivery::<4>::new(log.next_boot(), W);
        d.set_link(true, 100);
        let out = d.poll(&mut log, 0, Some(UNIX + 500)).unwrap().unwrap();
        assert_eq!(out.seq, b);
        assert_eq!(sent(Some(out)), fall(2, None));
        d.confirmed(&mut log, b, true).unwrap();
        assert_eq!(d.poll(&mut log, 1, None).unwrap(), None);
    }

    #[test]
    fn full_time_wait_does_not_hold_the_event() {
        let log = FlashLog::open(RamFlash::new(4)).unwrap();
        let mut d = Delivery::<1>::new(log.next_boot(), W);
        let mut log = log;
        d.set_link(true, 100);
        let a = d.record(&mut log, 1, 1, fall(1, None)).unwrap();
        let b = d.record(&mut log, 2, 2, fall(2, None)).unwrap();
        // a waits for the time, b found no slot and goes out as "time unknown".
        assert_eq!(d.poll(&mut log, 3, None).unwrap().unwrap().seq, b);
        d.confirmed(&mut log, b, true).unwrap();
        assert_eq!(d.poll(&mut log, 4, None).unwrap(), None);
        assert_eq!(d.poll(&mut log, 1 + W, None).unwrap().unwrap().seq, a);
    }

    #[test]
    fn record_uses_this_power_on_number() {
        let (mut log, mut d) = setup();
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        assert_eq!(log.find(a).unwrap().boot, 0);
        let mut log = FlashLog::open(log.into_inner()).unwrap();
        let mut d = Delivery::<4>::new(log.next_boot(), W);
        let b = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        assert_eq!(log.find(b).unwrap().boot, 1);
    }

    #[test]
    fn confirmation_for_another_record_is_ignored() {
        // A late answer from an earlier link must not close the indication in flight now.
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        let b = d.record(&mut log, 2, 2, fall(2, Some(UNIX + 1))).unwrap();
        assert_eq!(d.poll(&mut log, 3, None).unwrap().unwrap().seq, a);
        d.confirmed(&mut log, b, false).unwrap();
        d.confirmed(&mut log, b, true).unwrap();
        assert!(!log.find(b).unwrap().sent);
        // a is still in flight: nothing else goes out.
        assert_eq!(d.poll(&mut log, 4, None).unwrap(), None);
        d.confirmed(&mut log, a, true).unwrap();
        assert!(log.find(a).unwrap().sent);
    }

    #[test]
    fn failed_time_write_keeps_the_time_and_retries() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record(&mut log, 100, 140, fall(100, None)).unwrap();
        log.flash_mut().budget = Some(0);
        assert!(d.poll(&mut log, 300, Some(UNIX)).is_err());
        // Still failing: the event must not leave as "time unknown" meanwhile.
        assert!(d.poll(&mut log, 140 + W + 1, None).is_err());
        log.flash_mut().budget = None;
        let p = sent(d.poll(&mut log, 140 + W + 2, None).unwrap());
        assert_eq!(p.timestamp_s, UNIX - 200);
        assert_eq!(log.find(a).unwrap().unix_s, Some(UNIX - 200));
    }

    #[test]
    fn failed_sent_mark_is_reported_and_the_record_goes_again() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        assert!(d.poll(&mut log, 2, None).unwrap().is_some());
        log.flash_mut().budget = Some(0);
        assert!(d.confirmed(&mut log, a, true).is_err());
        log.flash_mut().budget = None;
        assert!(!log.find(a).unwrap().sent);
        assert_eq!(d.poll(&mut log, 3, None).unwrap().unwrap().seq, a);
    }

    #[test]
    fn new_event_after_an_empty_scan_is_found() {
        // Guards the "nothing to send" shortcut: a later event must still go out.
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        assert_eq!(d.poll(&mut log, 1, None).unwrap(), None);
        let a = d.record(&mut log, 2, 2, fall(2, Some(UNIX))).unwrap();
        assert_eq!(d.poll(&mut log, 3, None).unwrap().unwrap().seq, a);
    }
}
