// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-17); the team must review and understand it before use.
//! Time wait for events recorded before the belt knew the time (decisions 30 and 34).
//!
//! An event without a real time is held here for at most [`DEFAULT_WAIT_S`]. If the belt
//! learns the time meanwhile, the event time is counted back from it ("backfill"):
//! `unix_now - (uptime_now - uptime_event)`. If not, the event leaves with its uptime, which
//! readers show as "time unknown" ([`Packet::has_time`]).
//!
//! The wait counts from the moment the record is complete: for a fall from the end of the
//! alarm, for freezing from the end of the episode (decision 34). The caller passes that moment
//! as `ready_s`.
//!
//! Each event leaves this queue exactly once, with its final timestamp. That is how decision 34
//! keeps one event from becoming two packets: nothing here sends a corrected copy later.
//! SMS and calls never pass through here, they do not wait.
//!
//! Like the other core modules it has no clock and no I/O: the caller passes the uptime and,
//! if known, the unix time. Persisting the queue in flash (decision 33) is the firmware's job;
//! after a reboot the uptime restarts, so restored events cannot be backfilled and should be
//! released as "time unknown".

use crate::modem::MIN_PLAUSIBLE_UNIX_S;
use crate::proto::Packet;

/// Longest wait for the time, in seconds (decision 34: 10 minutes).
pub const DEFAULT_WAIT_S: u32 = 10 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    packet: Packet,
    /// Seconds from power-on to the event.
    event_s: u32,
    /// Uptime after which the event leaves even without a time.
    deadline_s: u32,
}

/// Fixed-size queue of events waiting for the time. `N` is the number of slots.
#[derive(Debug, Clone)]
pub struct TimeWait<const N: usize> {
    slots: [Option<Entry>; N],
    wait_s: u32,
}

impl<const N: usize> TimeWait<N> {
    pub const fn new(wait_s: u32) -> Self {
        Self {
            slots: [None; N],
            wait_s,
        }
    }

    /// Number of events waiting.
    pub fn len(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Add an event. `event_s`: uptime of the event; `ready_s`: uptime when its record was
    /// complete (end of the alarm or of the freezing episode). `ready_s` is not before `event_s`, and for
    /// a packet without time `event_s` is the uptime in its `timestamp_s`.
    ///
    /// A packet that already has a real time does not wait: it is handed back as `Err`, and so
    /// is any packet when every slot is taken. The caller sends an `Err` packet as it is, so a
    /// full queue never loses an event.
    pub fn push(&mut self, packet: Packet, event_s: u32, ready_s: u32) -> Result<(), Packet> {
        if packet.has_time() {
            return Err(packet);
        }
        let Some(slot) = self.slots.iter_mut().find(|s| s.is_none()) else {
            return Err(packet);
        };
        *slot = Some(Entry {
            packet,
            event_s,
            deadline_s: ready_s.saturating_add(self.wait_s),
        });
        Ok(())
    }

    /// Take the next event that may leave now, oldest first. `now_s`: uptime now; `unix_now`:
    /// unix time now, if the belt has one.
    ///
    /// With a plausible `unix_now` every waiting event is backfilled and leaves. Without it
    /// only events past their deadline leave, with the uptime as timestamp.
    ///
    /// Call it in a loop until it returns `None`: one call releases one event. Read `now_s` and
    /// `unix_now` at the same moment; a cached unix time with a fresh uptime shifts every
    /// backfilled time back by the cache age. `event_s` after `now_s` (a caller bug) gives
    /// `unix_now` itself rather than a time in the future.
    pub fn pop_ready(&mut self, now_s: u32, unix_now: Option<u32>) -> Option<Packet> {
        let unix_now = unix_now.filter(|&t| t >= MIN_PLAUSIBLE_UNIX_S);
        let i = self.oldest(|e| unix_now.is_some() || now_s >= e.deadline_s)?;
        let mut entry = self.slots[i].take()?;
        if let Some(unix) = unix_now {
            let back = unix.saturating_sub(now_s.saturating_sub(entry.event_s));
            if back >= MIN_PLAUSIBLE_UNIX_S {
                entry.packet.timestamp_s = back;
            }
        }
        Some(entry.packet)
    }

    /// Take every waiting event as "time unknown", oldest first, for example before power-off.
    pub fn pop_any(&mut self) -> Option<Packet> {
        let i = self.oldest(|_| true)?;
        self.slots[i].take().map(|e| e.packet)
    }

    /// Index of the oldest waiting event that passes `may_leave`.
    fn oldest(&self, may_leave: impl Fn(&Entry) -> bool) -> Option<usize> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().filter(|e| may_leave(e)).map(|e| (i, e.event_s)))
            .min_by_key(|&(_, event_s)| event_s)
            .map(|(i, _)| i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{COORD_UNKNOWN, PacketType, event_timestamp};

    const UNIX: u32 = 1_781_000_000; // mid-2026, plausible

    fn fall(event_s: u32) -> Packet {
        Packet {
            ptype: PacketType::FallEvent,
            timestamp_s: event_timestamp(None, event_s),
            value_a: 0,
            lat_e7: COORD_UNKNOWN,
            lon_e7: COORD_UNKNOWN,
            value_b: 0,
        }
    }

    #[test]
    fn packet_with_time_does_not_wait() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        let p = Packet {
            timestamp_s: UNIX,
            ..fall(5)
        };
        assert_eq!(q.push(p, 5, 40), Err(p));
        assert!(q.is_empty());
    }

    #[test]
    fn waits_until_deadline_without_time() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(fall(100), 100, 140).unwrap();
        // The wait counts from ready_s (end of the alarm), not from the event.
        assert_eq!(q.pop_ready(140 + DEFAULT_WAIT_S - 1, None), None);
        let p = q.pop_ready(140 + DEFAULT_WAIT_S, None).unwrap();
        assert_eq!(p.timestamp_s, 100);
        assert!(!p.has_time());
        assert!(q.is_empty());
    }

    #[test]
    fn backfills_when_time_arrives() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(fall(100), 100, 140).unwrap();
        let p = q.pop_ready(300, Some(UNIX)).unwrap();
        assert_eq!(p.timestamp_s, UNIX - 200);
        assert!(p.has_time());
        // The rest of the packet is untouched.
        assert_eq!(
            Packet {
                timestamp_s: 100,
                ..p
            },
            fall(100)
        );
    }

    #[test]
    fn backfill_also_after_deadline_if_not_yet_taken() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(fall(0), 0, 0).unwrap();
        let p = q.pop_ready(DEFAULT_WAIT_S + 10, Some(UNIX)).unwrap();
        assert_eq!(p.timestamp_s, UNIX - DEFAULT_WAIT_S - 10);
    }

    #[test]
    fn leaves_once() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(fall(10), 10, 10).unwrap();
        assert!(q.pop_ready(10 + DEFAULT_WAIT_S, None).is_some());
        // The time arrives later: no second, corrected copy (decision 34).
        assert_eq!(q.pop_ready(10 + DEFAULT_WAIT_S + 1, Some(UNIX)), None);
    }

    #[test]
    fn implausible_clock_is_ignored() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(fall(10), 10, 10).unwrap();
        assert_eq!(q.pop_ready(20, Some(MIN_PLAUSIBLE_UNIX_S - 1)), None);
        assert_eq!(q.pop_ready(20, Some(0)), None);
        assert_eq!(q.len(), 1);
    }

    #[test]
    fn backfill_before_plausible_range_stays_unknown() {
        // Clock just became plausible, but the event is older than that by the arithmetic:
        // the backfilled time would be before 2026-01-01, so keep "unknown".
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(fall(10), 10, 10).unwrap();
        let p = q.pop_ready(110, Some(MIN_PLAUSIBLE_UNIX_S + 50)).unwrap();
        assert_eq!(p.timestamp_s, 10);
        assert!(!p.has_time());
    }

    #[test]
    fn event_after_now_does_not_underflow() {
        // A caller bug (event uptime ahead of now) must not panic or wrap.
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(fall(500), 500, 500).unwrap();
        let p = q.pop_ready(400, Some(UNIX)).unwrap();
        assert_eq!(p.timestamp_s, UNIX);
    }

    #[test]
    fn deadline_near_u32_max_does_not_overflow() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(fall(10), 10, u32::MAX - 5).unwrap();
        assert_eq!(q.pop_ready(u32::MAX - 1, None), None);
        assert!(q.pop_ready(u32::MAX, None).is_some());
    }

    #[test]
    fn full_queue_hands_packet_back() {
        let mut q = TimeWait::<2>::new(DEFAULT_WAIT_S);
        q.push(fall(1), 1, 1).unwrap();
        q.push(fall(2), 2, 2).unwrap();
        assert_eq!(q.push(fall(3), 3, 3), Err(fall(3)));
        assert_eq!(q.len(), 2);
    }

    #[test]
    fn oldest_leaves_first() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(fall(30), 30, 30).unwrap();
        q.push(fall(10), 10, 10).unwrap();
        q.push(fall(20), 20, 20).unwrap();
        let order: [u32; 3] =
            core::array::from_fn(|_| q.pop_ready(100, Some(UNIX)).unwrap().timestamp_s);
        assert_eq!(order, [UNIX - 90, UNIX - 80, UNIX - 70]);
        assert!(q.is_empty());
    }

    #[test]
    fn only_expired_leave_without_time() {
        let mut q = TimeWait::<4>::new(60);
        q.push(fall(0), 0, 0).unwrap();
        q.push(fall(50), 50, 50).unwrap();
        assert_eq!(q.pop_ready(60, None).unwrap().timestamp_s, 0);
        assert_eq!(q.pop_ready(60, None), None);
        assert_eq!(q.len(), 1);
    }

    #[test]
    fn slot_is_reused_after_pop() {
        let mut q = TimeWait::<1>::new(DEFAULT_WAIT_S);
        q.push(fall(1), 1, 1).unwrap();
        assert!(q.pop_ready(2, Some(UNIX)).is_some());
        q.push(fall(3), 3, 3).unwrap();
        assert_eq!(q.len(), 1);
    }

    #[test]
    fn pop_any_drains_as_unknown() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(fall(20), 20, 20).unwrap();
        q.push(fall(10), 10, 10).unwrap();
        assert_eq!(q.pop_any().unwrap().timestamp_s, 10);
        assert_eq!(q.pop_any().unwrap().timestamp_s, 20);
        assert_eq!(q.pop_any(), None);
    }
}
