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
//! - below ATT MTU [`MIN_MTU`] a record goes as two fragments (decision 2, [`crate::proto::split`]),
//!   each its own indication; the record is marked sent only after both are confirmed, and any
//!   failure, timeout or link change restarts it from the first fragment;
//! - unsent records from an earlier power-on go at once as "time unknown": their uptime belongs
//!   to another power-on and cannot be backfilled;
//! - a STATUS packet ([`Delivery::queue_status`], decision 43) is not a journal record: it goes
//!   before the next record, follows the same one-in-flight and fragment rules, and is dropped
//!   on a link loss. It still needs a working journal: `poll` returns a flash error before it
//!   gets to the STATUS.
//!
//! Flash errors are returned to the caller, nothing is lost:
//! - a failed `mark_sent` leaves the record unsent, so it goes out again. The app gets the same
//!   bytes twice and drops the second copy (decision 14). If the write keeps failing, the same
//!   record is offered again and again: the firmware should slow down after an error;
//! - a failed `set_time` keeps the time in RAM and retries it on the next `poll`; until it is
//!   stored, `poll` keeps returning the error and sends nothing, so the event never leaves
//!   without the time it already has.
//!
//! Drafts (decision 41): an event that is still running (a fall during its alarm) is stored at
//! once with [`Delivery::record_draft`] and held back. [`Delivery::finish_draft`] stores the final
//! record and then marks the draft sent, so it never goes out. If the belt restarts before that,
//! the new power-on does not know the draft and sends it like any unsent record: the app learns
//! that the event happened, with whatever the draft says ("outcome unknown" for a fall). The order
//! "final first, then mark the draft" means a reset between the two gives the app both records,
//! never none.
//!
//! New records must be written through [`Delivery::record`] or the draft calls: a direct `FlashLog::append` is not
//! seen by the "nothing to send" shortcut and could wait until the next change.

use crate::flashlog::{Error, Flash, FlashLog};
use crate::proto::{FIRST_FRAGMENT_LEN, PACKET_LEN, Packet, split};
use crate::timewait::TimeWait;

/// Smallest ATT MTU that fits one packet in one indication: 3 bytes of ATT header + packet.
/// The phone asks for the MTU; the belt only sets the largest one it accepts [from memory of the
/// BLE Core spec, NOT VERIFIED]. Between [`MIN_ATT_MTU`] and this, packets go as two fragments.
pub const MIN_MTU: u16 = 3 + PACKET_LEN as u16;

/// The smallest ATT MTU there is (the default). It carries 20 bytes, one first fragment.
pub const MIN_ATT_MTU: u16 = 3 + FIRST_FRAGMENT_LEN as u16;

/// Send again after this many seconds without a confirmation (the ATT transaction timeout).
pub const CONFIRM_TIMEOUT_S: u32 = 30;

/// Which bytes of the record an indication carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The whole 22-byte packet.
    Whole,
    /// First fragment, 20 bytes.
    First,
    /// Second fragment, 4 bytes.
    Second,
}

/// One indication to send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outgoing {
    /// Journal sequence number; 0 for a STATUS packet (`status`).
    pub seq: u32,
    pub part: Part,
    /// A STATUS packet queued with [`Delivery::queue_status`], not a journal record.
    pub status: bool,
    buf: [u8; PACKET_LEN],
    len: usize,
}

impl Outgoing {
    fn new(seq: u32, part: Part, bytes: &[u8]) -> Self {
        let mut buf = [0u8; PACKET_LEN];
        buf[..bytes.len()].copy_from_slice(bytes);
        Self {
            seq,
            part,
            status: false,
            buf,
            len: bytes.len(),
        }
    }

    /// The bytes of the indication.
    pub fn bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    Down,
    Fragments,
    Whole,
}

#[derive(Debug, Clone, Copy)]
struct InFlight {
    seq: u32,
    part: Part,
    status: bool,
    since_s: u32,
}

/// Delivery state for one power-on. `N` is the number of events that can wait for the time.
pub struct Delivery<const N: usize> {
    wait: TimeWait<N>,
    boot: u16,
    link: Link,
    /// The indication sent and not confirmed yet.
    in_flight: Option<InFlight>,
    /// The first fragment of this record was confirmed; the second goes next.
    second_due: Option<u32>,
    /// A backfilled time whose write to flash failed: `(seq, unix_s)`, retried on `poll`.
    unwritten_time: Option<(u32, u32)>,
    /// The draft of the running event: held back, not sent.
    draft: Option<u32>,
    /// A draft whose final record is stored but whose sent mark failed. `poll` retries the mark
    /// first and sends nothing until it succeeds, so the draft stays held back.
    dead_draft: Option<u32>,
    /// The last scan found nothing to send and no record changed since: skip the next scan.
    /// Only `record` and released waits change what a scan can find. Never `true` while a
    /// record is in flight, because only an empty scan sets it (a STATUS may be in flight).
    idle: bool,
    /// STATUS packet waiting to go (only the latest is kept, it never touches the journal).
    status: Option<Packet>,
    /// The first fragment of `status` was confirmed; its second fragment goes next.
    status_second: bool,
    /// STATUS queued while `status` was in flight: replaces it once that one is answered.
    status_next: Option<Packet>,
}

impl<const N: usize> Delivery<N> {
    /// `boot` is [`FlashLog::next_boot`] read once at power-on; `wait_s` is how long an event
    /// waits for the time (see [`crate::timewait::DEFAULT_WAIT_S`]).
    pub const fn new(boot: u16, wait_s: u32) -> Self {
        Self {
            wait: TimeWait::new(wait_s),
            boot,
            link: Link::Down,
            in_flight: None,
            second_due: None,
            unwritten_time: None,
            draft: None,
            dead_draft: None,
            idle: false,
            status: None,
            status_second: false,
            status_next: None,
        }
    }

    /// Queue a STATUS packet (battery and flags) to indicate without storing it in the journal
    /// (decision 43): it goes before the next journal record and replaces a STATUS that has not
    /// gone yet. A lost link drops it, a newer reading is queued on the next connection.
    pub fn queue_status(&mut self, packet: Packet) {
        if matches!(self.in_flight, Some(f) if f.status) {
            // Swapping it now would mix the answer to the old one with the new packet.
            self.status_next = Some(packet);
        } else {
            self.status = Some(packet);
            self.status_second = false;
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

    /// Store the draft of an event that is still running and hold it back (decision 41). A
    /// second draft releases the first one, which then goes out like any record: nothing is
    /// dropped. The draft does not wait for the time.
    pub fn record_draft<F: Flash>(
        &mut self,
        log: &mut FlashLog<F>,
        event_s: u32,
        packet: Packet,
    ) -> Result<u32, Error<F::Error>> {
        let seq = log.append(self.boot, event_s, packet)?;
        self.draft = Some(seq);
        self.idle = false;
        Ok(seq)
    }

    /// The running event is over: store its final record like [`Delivery::record`], then mark
    /// its draft sent so it never goes out. `draft` is the seq that `record_draft` returned for
    /// this event (`None` if storing the draft failed), so a retry never touches a newer draft.
    /// On `Err` nothing was stored and the draft is still held: call again with the same
    /// arguments. A failed sent mark is not an error here: the draft stays held and `poll`
    /// retries the mark. Only one failed mark is kept: if an older one still fails when a new
    /// one replaces it, that older draft goes out too (two entries in the app, nothing lost).
    pub fn finish_draft<F: Flash>(
        &mut self,
        log: &mut FlashLog<F>,
        draft: Option<u32>,
        event_s: u32,
        ready_s: u32,
        packet: Packet,
    ) -> Result<u32, Error<F::Error>> {
        let seq = self.record(log, event_s, ready_s, packet)?;
        if let Some(draft) = draft {
            if self.draft == Some(draft) {
                self.draft = None;
            }
            // One more try for an older failed mark before it is replaced.
            let _ = self.bury_draft(log);
            self.dead_draft = Some(draft);
            // A failure is retried on `poll`; the final record is stored either way.
            let _ = self.bury_draft(log);
        }
        Ok(seq)
    }

    /// Stop holding back draft `seq`: its final record will never be stored, so the draft goes
    /// out like any record ("outcome unknown"). Does nothing if another draft is held.
    pub fn release_draft(&mut self, seq: u32) {
        if self.draft == Some(seq) {
            self.draft = None;
            self.idle = false;
        }
    }

    /// Report the link state: the app subscribed to indications and the negotiated ATT MTU.
    /// Any change restarts the record being sent. A lost link drops the indication in flight;
    /// a new MTU on the same link keeps waiting for its answer, because the stack allows only one
    /// unconfirmed indication at a time.
    pub fn set_link(&mut self, subscribed: bool, mtu: u16) {
        let link = match (subscribed, mtu) {
            (false, _) => Link::Down,
            (true, m) if m >= MIN_MTU => Link::Whole,
            (true, m) if m >= MIN_ATT_MTU => Link::Fragments,
            (true, _) => Link::Down,
        };
        if link != self.link {
            self.second_due = None;
            self.status_second = false;
            if link == Link::Down {
                self.in_flight = None;
                self.status = None;
                self.status_next = None;
            }
        }
        self.link = link;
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
        self.bury_draft(log)?;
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

        if let Some(sent) = self.in_flight
            && now_s.saturating_sub(sent.since_s) >= CONFIRM_TIMEOUT_S
        {
            self.in_flight = None;
        }

        if self.link == Link::Down || self.in_flight.is_some() {
            return Ok(None);
        }
        if let Some(seq) = self.second_due.take() {
            match log.find(seq) {
                Ok(record) => {
                    let (_, second) = split(&record.packet_to_send().encode());
                    return Ok(Some(self.send(seq, Part::Second, &second, now_s)));
                }
                // Erased by the ring after the first fragment: the next record starts with its
                // own first fragment, which replaces the half packet in the app.
                Err(Error::NotFound) => {}
                // A read error restarts the record from the first fragment, like a lost one.
                Err(e) => return Err(e),
            }
        }
        if let Some(packet) = self.status {
            let bytes = packet.encode();
            let (first, second) = split(&bytes);
            let out = if self.status_second {
                self.status_second = false;
                Outgoing::new(0, Part::Second, &second)
            } else if self.link == Link::Whole {
                Outgoing::new(0, Part::Whole, &bytes)
            } else {
                Outgoing::new(0, Part::First, &first)
            };
            let out = Outgoing {
                status: true,
                ..out
            };
            self.in_flight = Some(InFlight {
                seq: 0,
                part: out.part,
                status: true,
                since_s: now_s,
            });
            return Ok(Some(out));
        }
        if self.idle {
            return Ok(None);
        }

        let mut cursor = log.oldest();
        while let Some(record) = log.next(&mut cursor)? {
            if record.sent
                || self.wait.contains(record.seq)
                // A pending `dead_draft` never gets here: `bury_draft` failed above.
                || self.draft == Some(record.seq)
            {
                continue;
            }
            let packet = record.packet_to_send().encode();
            return Ok(Some(if self.link == Link::Whole {
                self.send(record.seq, Part::Whole, &packet, now_s)
            } else {
                let (first, _) = split(&packet);
                self.send(record.seq, Part::First, &first, now_s)
            }));
        }
        self.idle = true;
        Ok(None)
    }

    /// Report the result of indication `sent`: `ok` when the phone confirmed it. An answer for
    /// another record or fragment, or with nothing in flight (for example a late answer after a
    /// link drop), does nothing. A failed fragment restarts the record from the first one.
    pub fn confirmed<F: Flash>(
        &mut self,
        log: &mut FlashLog<F>,
        sent: &Outgoing,
        ok: bool,
    ) -> Result<(), Error<F::Error>> {
        if !matches!(self.in_flight,
            Some(f) if f.seq == sent.seq && f.part == sent.part && f.status == sent.status)
        {
            return Ok(());
        }
        self.in_flight = None;
        if sent.status {
            if let Some(next) = self.status_next.take() {
                // A newer STATUS came meanwhile: it starts over, whatever the answer was.
                self.status = Some(next);
                self.status_second = false;
            } else if ok && sent.part == Part::First && self.link == Link::Fragments {
                self.status_second = true;
            } else if ok && sent.part != Part::First {
                self.status = None;
            }
            // A refused STATUS or fragment stays queued and restarts from the first fragment.
            return Ok(());
        }
        // After an MTU change the record goes again whole, not as a second fragment.
        if ok && sent.part == Part::First && self.link == Link::Fragments {
            self.second_due = Some(sent.seq);
        } else if ok && sent.part != Part::First {
            match log.mark_sent(sent.seq) {
                // Already marked, or erased by the ring meanwhile: nothing left to do.
                Ok(()) | Err(Error::AlreadySet | Error::NotFound) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

impl<const N: usize> Delivery<N> {
    /// Mark the finished draft sent, if one is pending.
    fn bury_draft<F: Flash>(&mut self, log: &mut FlashLog<F>) -> Result<(), Error<F::Error>> {
        if let Some(seq) = self.dead_draft {
            match log.mark_sent(seq) {
                Ok(()) | Err(Error::AlreadySet | Error::NotFound) => self.dead_draft = None,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn send(&mut self, seq: u32, part: Part, bytes: &[u8], now_s: u32) -> Outgoing {
        self.in_flight = Some(InFlight {
            seq,
            part,
            status: false,
            since_s: now_s,
        });
        Outgoing::new(seq, part, bytes)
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
        let out = out.expect("nothing sent");
        assert_eq!(out.part, Part::Whole);
        Packet::decode(out.bytes()).unwrap()
    }

    /// What the firmware hands back to `confirmed`: only `seq` and `part` are compared.
    fn whole(seq: u32) -> Outgoing {
        Outgoing::new(seq, Part::Whole, &[])
    }

    fn part(seq: u32, part: Part) -> Outgoing {
        Outgoing::new(seq, part, &[])
    }

    // ----- STATUS (decision 43) -----

    fn status(battery_mv: u32) -> Packet {
        Packet {
            ptype: PacketType::Status,
            timestamp_s: 100,
            value_a: battery_mv,
            lat_e7: COORD_UNKNOWN,
            lon_e7: COORD_UNKNOWN,
            value_b: 0,
        }
    }

    #[test]
    fn status_goes_before_records_and_stays_out_of_the_journal() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        d.queue_status(status(3900));
        let out = d.poll(&mut log, 2, None).unwrap().unwrap();
        assert!(out.status);
        assert_eq!(sent(Some(out)), status(3900));
        assert_eq!(
            d.poll(&mut log, 2, None).unwrap(),
            None,
            "one indication at a time"
        );
        d.confirmed(&mut log, &out, true).unwrap();
        let out = d.poll(&mut log, 3, None).unwrap().unwrap();
        assert!(!out.status);
        assert_eq!(out.seq, a);
        let mut cursor = log.oldest();
        let mut records = 0;
        while log.next(&mut cursor).unwrap().is_some() {
            records += 1;
        }
        assert_eq!(records, 1, "STATUS was written to the journal");
    }

    #[test]
    fn a_confirmed_status_is_not_sent_again() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        d.queue_status(status(3900));
        let out = d.poll(&mut log, 1, None).unwrap().unwrap();
        d.confirmed(&mut log, &out, true).unwrap();
        assert_eq!(d.poll(&mut log, 2, None).unwrap(), None);
    }

    #[test]
    fn a_refused_or_timed_out_status_is_sent_again() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        d.queue_status(status(3900));
        let out = d.poll(&mut log, 1, None).unwrap().unwrap();
        d.confirmed(&mut log, &out, false).unwrap();
        let out = d.poll(&mut log, 2, None).unwrap().unwrap();
        assert!(out.status);
        assert_eq!(
            d.poll(&mut log, 2 + CONFIRM_TIMEOUT_S - 1, None).unwrap(),
            None
        );
        let again = d
            .poll(&mut log, 2 + CONFIRM_TIMEOUT_S, None)
            .unwrap()
            .unwrap();
        assert!(again.status);
    }

    #[test]
    fn a_newer_status_replaces_a_queued_one() {
        let (mut log, mut d) = setup();
        d.queue_status(status(3900));
        d.queue_status(status(3800));
        d.set_link(true, 100);
        let out = d.poll(&mut log, 1, None).unwrap();
        assert_eq!(sent(out), status(3800));
    }

    #[test]
    fn a_status_queued_in_flight_waits_for_the_answer() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        d.queue_status(status(3900));
        let out = d.poll(&mut log, 1, None).unwrap().unwrap();
        d.queue_status(status(3800));
        d.confirmed(&mut log, &out, true).unwrap();
        assert_eq!(sent(d.poll(&mut log, 2, None).unwrap()), status(3800));
    }

    #[test]
    fn a_status_queued_between_fragments_starts_from_the_first() {
        let (mut log, mut d) = setup();
        d.set_link(true, MIN_ATT_MTU);
        d.queue_status(status(3900));
        let first = d.poll(&mut log, 1, None).unwrap().unwrap();
        d.queue_status(status(3800));
        d.confirmed(&mut log, &first, true).unwrap();
        let out = d.poll(&mut log, 2, None).unwrap().unwrap();
        assert_eq!(out.part, Part::First);
        assert_eq!(out.bytes(), &split(&status(3800).encode()).0[..]);
    }

    #[test]
    fn a_lost_link_drops_the_status() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        d.queue_status(status(3900));
        d.set_link(false, 0);
        d.set_link(true, 100);
        assert_eq!(d.poll(&mut log, 1, None).unwrap(), None);
    }

    #[test]
    fn status_goes_in_two_fragments_on_a_small_mtu() {
        let (mut log, mut d) = setup();
        d.set_link(true, MIN_ATT_MTU);
        d.queue_status(status(3900));
        let (want_first, want_second) = split(&status(3900).encode());
        let first = d.poll(&mut log, 1, None).unwrap().unwrap();
        assert_eq!((first.part, first.status), (Part::First, true));
        assert_eq!(first.bytes(), &want_first[..]);
        d.confirmed(&mut log, &first, true).unwrap();
        let second = d.poll(&mut log, 2, None).unwrap().unwrap();
        assert_eq!((second.part, second.status), (Part::Second, true));
        assert_eq!(second.bytes(), &want_second[..]);
        d.confirmed(&mut log, &second, true).unwrap();
        assert_eq!(d.poll(&mut log, 3, None).unwrap(), None);
    }

    #[test]
    fn a_record_answer_does_not_confirm_the_status() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        d.queue_status(status(3900));
        let out = d.poll(&mut log, 1, None).unwrap().unwrap();
        d.confirmed(&mut log, &whole(0), true).unwrap();
        assert_eq!(
            d.poll(&mut log, 2, None).unwrap(),
            None,
            "still waiting for STATUS"
        );
        d.confirmed(&mut log, &out, true).unwrap();
        assert_eq!(d.poll(&mut log, 3, None).unwrap(), None);
    }

    // ----- Drafts (decision 41) -----

    #[test]
    fn a_draft_is_held_back_but_other_events_go() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        d.record_draft(&mut log, 1, fall(1, Some(UNIX))).unwrap();
        assert_eq!(d.poll(&mut log, 2, None).unwrap(), None);
        let b = d.record(&mut log, 3, 3, fall(3, Some(UNIX + 2))).unwrap();
        let out = d.poll(&mut log, 4, None).unwrap().unwrap();
        assert_eq!(out.seq, b);
        d.confirmed(&mut log, &out, true).unwrap();
        assert_eq!(d.poll(&mut log, 5, None).unwrap(), None);
    }

    #[test]
    fn a_released_draft_goes_out_even_when_delivery_was_idle() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record_draft(&mut log, 1, fall(1, Some(UNIX))).unwrap();
        assert_eq!(d.poll(&mut log, 2, None).unwrap(), None); // now idle
        d.release_draft(a);
        let out = d.poll(&mut log, 3, None).unwrap().unwrap();
        assert_eq!(out.seq, a);
    }

    #[test]
    fn releasing_an_older_draft_keeps_the_newer_one_held() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record_draft(&mut log, 1, fall(1, Some(UNIX))).unwrap();
        let b = d
            .record_draft(&mut log, 5, fall(5, Some(UNIX + 4)))
            .unwrap();
        let out = d.poll(&mut log, 6, None).unwrap().unwrap();
        assert_eq!(out.seq, a, "the newer draft released the older one");
        d.confirmed(&mut log, &out, true).unwrap();
        d.release_draft(a);
        assert_eq!(
            d.poll(&mut log, 7, None).unwrap(),
            None,
            "draft {b} must stay held"
        );
    }

    #[test]
    fn finishing_stores_the_final_record_and_never_sends_the_draft() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record_draft(&mut log, 1, fall(1, Some(UNIX))).unwrap();
        let b = d
            .finish_draft(&mut log, Some(a), 1, 40, fall(1, Some(UNIX + 9)))
            .unwrap();
        assert!(log.find(a).unwrap().sent);
        let out = d.poll(&mut log, 41, None).unwrap().unwrap();
        assert_eq!(out.seq, b);
        assert_eq!(
            Packet::decode(out.bytes()).unwrap(),
            fall(1, Some(UNIX + 9))
        );
        d.confirmed(&mut log, &out, true).unwrap();
        assert_eq!(d.poll(&mut log, 42, None).unwrap(), None);
    }

    #[test]
    fn the_final_record_without_a_time_waits_for_it() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record_draft(&mut log, 100, fall(100, None)).unwrap();
        let b = d
            .finish_draft(&mut log, Some(a), 100, 140, fall(100, None))
            .unwrap();
        assert_eq!(d.poll(&mut log, 141, None).unwrap(), None);
        let out = d.poll(&mut log, 300, Some(UNIX)).unwrap().unwrap();
        assert_eq!(out.seq, b);
        assert_eq!(Packet::decode(out.bytes()).unwrap().timestamp_s, UNIX - 200);
    }

    #[test]
    fn a_draft_from_an_earlier_power_on_goes_out() {
        let (mut log, mut d) = setup();
        let a = d.record_draft(&mut log, 7, fall(7, None)).unwrap();
        // reset during the alarm
        let mut log = FlashLog::open(log.into_inner()).unwrap();
        let mut d: Delivery<4> = Delivery::new(log.next_boot(), W);
        d.set_link(true, 100);
        let out = d.poll(&mut log, 1, None).unwrap().unwrap();
        assert_eq!(out.seq, a);
        assert_eq!(Packet::decode(out.bytes()).unwrap(), fall(7, None));
    }

    #[test]
    fn a_failed_final_write_keeps_the_draft_held() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record_draft(&mut log, 1, fall(1, Some(UNIX))).unwrap();
        log.flash_mut().budget = Some(0);
        assert!(
            d.finish_draft(&mut log, Some(a), 1, 40, fall(1, Some(UNIX + 9)))
                .is_err()
        );
        log.flash_mut().budget = None;
        assert!(!log.find(a).unwrap().sent);
        assert_eq!(d.poll(&mut log, 41, None).unwrap(), None);
        let b = d
            .finish_draft(&mut log, Some(a), 1, 42, fall(1, Some(UNIX + 9)))
            .unwrap();
        assert_eq!(d.poll(&mut log, 43, None).unwrap().unwrap().seq, b);
    }

    #[test]
    fn a_failed_draft_mark_is_retried_and_the_draft_stays_held() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record_draft(&mut log, 1, fall(1, Some(UNIX))).unwrap();
        // enough for the final record, not for the mark
        log.flash_mut().budget = Some(crate::journal::RECORD_LEN);
        let b = d
            .finish_draft(&mut log, Some(a), 1, 40, fall(1, Some(UNIX + 9)))
            .unwrap();
        assert!(!log.find(a).unwrap().sent);
        assert!(d.poll(&mut log, 41, None).is_err());
        log.flash_mut().budget = None;
        let out = d.poll(&mut log, 42, None).unwrap().unwrap();
        assert_eq!(out.seq, b);
        assert!(log.find(a).unwrap().sent);
        d.confirmed(&mut log, &out, true).unwrap();
        assert_eq!(d.poll(&mut log, 43, None).unwrap(), None);
    }

    #[test]
    fn a_second_draft_releases_the_first() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record_draft(&mut log, 1, fall(1, Some(UNIX))).unwrap();
        // an empty scan first: the released draft must still be found
        assert_eq!(d.poll(&mut log, 2, None).unwrap(), None);
        d.record_draft(&mut log, 3, fall(3, Some(UNIX + 2)))
            .unwrap();
        assert_eq!(d.poll(&mut log, 4, None).unwrap().unwrap().seq, a);
    }

    #[test]
    fn a_retried_final_record_buries_its_own_draft_not_the_newer_one() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record_draft(&mut log, 1, fall(1, Some(UNIX))).unwrap();
        log.flash_mut().budget = Some(0);
        assert!(
            d.finish_draft(&mut log, Some(a), 1, 40, fall(1, Some(UNIX + 9)))
                .is_err()
        );
        log.flash_mut().budget = None;
        // a new fall starts before the final record of the first one is retried
        let b = d
            .record_draft(&mut log, 50, fall(50, Some(UNIX + 49)))
            .unwrap();
        let fa = d
            .finish_draft(&mut log, Some(a), 1, 51, fall(1, Some(UNIX + 9)))
            .unwrap();
        assert!(log.find(a).unwrap().sent);
        assert!(!log.find(b).unwrap().sent);
        let out = d.poll(&mut log, 52, None).unwrap().unwrap();
        assert_eq!(out.seq, fa);
        d.confirmed(&mut log, &out, true).unwrap();
        // the second fall is still running: its draft stays held
        assert_eq!(d.poll(&mut log, 53, None).unwrap(), None);
    }

    #[test]
    fn finishing_without_a_draft_is_a_plain_record() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let b = d
            .finish_draft(&mut log, None, 1, 1, fall(1, Some(UNIX)))
            .unwrap();
        assert_eq!(d.poll(&mut log, 2, None).unwrap().unwrap().seq, b);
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
    fn mtu_picks_whole_packets_or_fragments() {
        let (mut log, mut d) = setup();
        d.record(&mut log, 5, 5, fall(5, Some(UNIX))).unwrap();
        // Below the ATT minimum: not a usable link.
        d.set_link(true, MIN_ATT_MTU - 1);
        assert_eq!(d.poll(&mut log, 6, None).unwrap(), None);
        for mtu in [MIN_ATT_MTU, MIN_MTU - 1] {
            d.set_link(true, mtu);
            assert_eq!(
                d.poll(&mut log, 7, None).unwrap().unwrap().part,
                Part::First
            );
            d.set_link(false, 0);
        }
        d.set_link(true, MIN_MTU);
        assert_eq!(
            d.poll(&mut log, 8, None).unwrap().unwrap().part,
            Part::Whole
        );
    }

    #[test]
    fn small_mtu_sends_two_fragments_and_marks_sent_after_both() {
        let (mut log, mut d) = setup();
        d.set_link(true, MIN_ATT_MTU);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        let b = d.record(&mut log, 2, 2, fall(2, Some(UNIX + 1))).unwrap();
        let first = d.poll(&mut log, 3, None).unwrap().unwrap();
        assert_eq!((first.seq, first.part), (a, Part::First));
        assert_eq!(d.poll(&mut log, 4, None).unwrap(), None);
        d.confirmed(&mut log, &first, true).unwrap();
        assert!(!log.find(a).unwrap().sent);
        let second = d.poll(&mut log, 5, None).unwrap().unwrap();
        assert_eq!((second.seq, second.part), (a, Part::Second));
        let packet = fall(1, Some(UNIX)).encode();
        let (f0, f1) = crate::proto::split(&packet);
        assert_eq!((first.bytes(), second.bytes()), (&f0[..], &f1[..]));
        d.confirmed(&mut log, &second, true).unwrap();
        assert!(log.find(a).unwrap().sent);
        let next = d.poll(&mut log, 6, None).unwrap().unwrap();
        assert_eq!((next.seq, next.part), (b, Part::First));
    }

    #[test]
    fn a_failed_or_lost_fragment_restarts_from_the_first() {
        let (mut log, mut d) = setup();
        d.set_link(true, MIN_ATT_MTU);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        let first = d.poll(&mut log, 2, None).unwrap().unwrap();
        d.confirmed(&mut log, &first, true).unwrap();
        let second = d.poll(&mut log, 3, None).unwrap().unwrap();
        d.confirmed(&mut log, &second, false).unwrap();
        assert_eq!(
            d.poll(&mut log, 4, None).unwrap().unwrap().part,
            Part::First
        );
        d.confirmed(&mut log, &first, true).unwrap();
        assert_eq!(
            d.poll(&mut log, 5, None).unwrap().unwrap().part,
            Part::Second
        );
        // No answer for the second fragment: after the timeout, again from the first.
        let out = d
            .poll(&mut log, 5 + CONFIRM_TIMEOUT_S, None)
            .unwrap()
            .unwrap();
        assert_eq!((out.seq, out.part), (a, Part::First));
        // A link drop between the fragments also restarts.
        d.confirmed(&mut log, &out, true).unwrap();
        d.set_link(false, 0);
        d.set_link(true, MIN_ATT_MTU);
        assert_eq!(
            d.poll(&mut log, 40, None).unwrap().unwrap().part,
            Part::First
        );
        assert!(!log.find(a).unwrap().sent);
    }

    #[test]
    fn an_answer_for_the_other_fragment_is_ignored() {
        let (mut log, mut d) = setup();
        d.set_link(true, MIN_ATT_MTU);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        let first = d.poll(&mut log, 2, None).unwrap().unwrap();
        d.confirmed(&mut log, &first, true).unwrap();
        assert_eq!(
            d.poll(&mut log, 3, None).unwrap().unwrap().part,
            Part::Second
        );
        // A stale answer for the first fragment must not count for the second.
        d.confirmed(&mut log, &first, true).unwrap();
        d.confirmed(&mut log, &part(a, Part::Whole), true).unwrap();
        assert!(!log.find(a).unwrap().sent);
        d.confirmed(&mut log, &part(a, Part::Second), true).unwrap();
        assert!(log.find(a).unwrap().sent);
    }

    #[test]
    fn mtu_change_between_fragments_restarts_the_record() {
        let (mut log, mut d) = setup();
        d.set_link(true, MIN_ATT_MTU);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        let first = d.poll(&mut log, 2, None).unwrap().unwrap();
        d.confirmed(&mut log, &first, true).unwrap();
        d.set_link(true, 100);
        let out = d.poll(&mut log, 3, None).unwrap().unwrap();
        assert_eq!((out.seq, out.part), (a, Part::Whole));
        // Reporting the same link again changes nothing.
        d.set_link(true, 100);
        d.confirmed(&mut log, &out, true).unwrap();
        assert!(log.find(a).unwrap().sent);
    }

    #[test]
    fn larger_mtu_while_a_fragment_is_in_flight_waits_for_its_answer() {
        // One unconfirmed indication at a time: do not send the whole packet over it.
        let (mut log, mut d) = setup();
        d.set_link(true, MIN_ATT_MTU);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        let first = d.poll(&mut log, 2, None).unwrap().unwrap();
        d.set_link(true, 100);
        assert_eq!(d.poll(&mut log, 3, None).unwrap(), None);
        // Its answer does not lead to a second fragment: the record goes again whole.
        d.confirmed(&mut log, &first, true).unwrap();
        let out = d.poll(&mut log, 4, None).unwrap().unwrap();
        assert_eq!((out.seq, out.part), (a, Part::Whole));
        assert!(!log.find(a).unwrap().sent);
    }

    #[test]
    fn record_erased_by_the_ring_between_fragments_is_skipped() {
        let log = FlashLog::open(RamFlash::new(2)).unwrap();
        let mut d = Delivery::<4>::new(log.next_boot(), W);
        let mut log = log;
        d.set_link(true, MIN_ATT_MTU);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        let first = d.poll(&mut log, 2, None).unwrap().unwrap();
        d.confirmed(&mut log, &first, true).unwrap();
        // Fill the ring until record a is erased.
        let mut last = a;
        while log.find(a).is_ok() {
            last = d.record(&mut log, 3, 3, fall(3, Some(UNIX + 3))).unwrap();
        }
        let out = d.poll(&mut log, 4, None).unwrap().unwrap();
        assert_ne!(out.seq, a);
        assert_eq!(out.part, Part::First);
        assert!(out.seq <= last);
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
        d.confirmed(&mut log, &whole(a), true).unwrap();
        assert!(log.find(a).unwrap().sent);
        assert!(!log.find(b).unwrap().sent);
        assert_eq!(d.poll(&mut log, 5, None).unwrap().unwrap().seq, b);
        d.confirmed(&mut log, &whole(b), true).unwrap();
        assert_eq!(d.poll(&mut log, 6, None).unwrap(), None);
    }

    #[test]
    fn failed_confirmation_sends_again() {
        let (mut log, mut d) = setup();
        d.set_link(true, 100);
        let a = d.record(&mut log, 1, 1, fall(1, Some(UNIX))).unwrap();
        assert_eq!(d.poll(&mut log, 2, None).unwrap().unwrap().seq, a);
        d.confirmed(&mut log, &whole(a), false).unwrap();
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
        d.confirmed(&mut log, &whole(a), true).unwrap();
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
        d.confirmed(&mut log, &whole(a), true).unwrap();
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
            d.confirmed(&mut log, &whole(want), true).unwrap();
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
        d.confirmed(&mut log, &whole(a), true).unwrap();
        // Reboot: b was still waiting for the time; its uptime cannot be backfilled now.
        let mut log = FlashLog::open(log.into_inner()).unwrap();
        let mut d = Delivery::<4>::new(log.next_boot(), W);
        d.set_link(true, 100);
        let out = d.poll(&mut log, 0, Some(UNIX + 500)).unwrap().unwrap();
        assert_eq!(out.seq, b);
        assert_eq!(sent(Some(out)), fall(2, None));
        d.confirmed(&mut log, &whole(b), true).unwrap();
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
        d.confirmed(&mut log, &whole(b), true).unwrap();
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
        d.confirmed(&mut log, &whole(b), false).unwrap();
        d.confirmed(&mut log, &whole(b), true).unwrap();
        assert!(!log.find(b).unwrap().sent);
        // a is still in flight: nothing else goes out.
        assert_eq!(d.poll(&mut log, 4, None).unwrap(), None);
        d.confirmed(&mut log, &whole(a), true).unwrap();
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
        assert!(d.confirmed(&mut log, &whole(a), true).is_err());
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
