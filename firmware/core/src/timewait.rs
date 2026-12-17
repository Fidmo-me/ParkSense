// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-17); the team must review and understand it before use.
//! Time wait for events recorded before the belt knew the time (decisions 30 and 34).
//!
//! An event without a real time is held here, by its journal sequence number, for at most
//! [`DEFAULT_WAIT_S`]. If the belt learns the time meanwhile, the event time is counted back
//! from it ("backfill"): `unix_now - (uptime_now - uptime_event)`. If not, the event is
//! released without a time and readers show "time unknown" ([`crate::proto::Packet::has_time`]).
//!
//! The wait counts from the moment the record is complete: for a fall from the end of the
//! alarm, for freezing from the end of the episode (decision 34). The caller passes that moment
//! as `ready_s`.
//!
//! Each event is released exactly once. That is how decision 34 keeps one event from becoming
//! two packets: nothing here produces a corrected time later. SMS and calls never pass through
//! here, they do not wait.
//!
//! Like the other core modules it has no clock and no I/O: the caller passes the uptime and,
//! if known, the unix time. The queue lives in RAM only: after a reboot the uptime restarts,
//! so an event from an earlier power-on cannot be backfilled and is sent as "time unknown"
//! (see `crate::delivery`).

use crate::modem::MIN_PLAUSIBLE_UNIX_S;

/// Longest wait for the time, in seconds (decision 34: 10 minutes).
pub const DEFAULT_WAIT_S: u32 = 10 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    seq: u32,
    /// Seconds from power-on to the event.
    event_s: u32,
    /// Uptime after which the event is released even without a time.
    deadline_s: u32,
}

/// An event leaving the wait: its journal sequence number and the backfilled unix time, or
/// `None` if the time is still unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Released {
    pub seq: u32,
    pub unix_s: Option<u32>,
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

    /// Is the event with journal number `seq` still waiting?
    pub fn contains(&self, seq: u32) -> bool {
        self.slots.iter().flatten().any(|e| e.seq == seq)
    }

    /// Add the event with journal number `seq`. `event_s`: uptime of the event; `ready_s`:
    /// uptime when its record was complete (end of the alarm or of the freezing episode),
    /// not before `event_s`. Push only events without a real time.
    ///
    /// When every slot is taken the `seq` is handed back as `Err`: the event does not wait
    /// and goes out without a time, so a full queue never loses an event.
    pub fn push(&mut self, seq: u32, event_s: u32, ready_s: u32) -> Result<(), u32> {
        let Some(slot) = self.slots.iter_mut().find(|s| s.is_none()) else {
            return Err(seq);
        };
        *slot = Some(Entry {
            seq,
            event_s,
            deadline_s: ready_s.saturating_add(self.wait_s),
        });
        Ok(())
    }

    /// Release the next event that may leave now, oldest first. `now_s`: uptime now;
    /// `unix_now`: unix time now, if the belt has one.
    ///
    /// With a plausible `unix_now` every waiting event is backfilled and released. Without it
    /// only events past their deadline are released, with `unix_s: None`.
    ///
    /// Call it in a loop until it returns `None`: one call releases one event. Read `now_s` and
    /// `unix_now` at the same moment; a cached unix time with a fresh uptime shifts every
    /// backfilled time back by the cache age. `event_s` after `now_s` (a caller bug) gives
    /// `unix_now` itself rather than a time in the future.
    pub fn pop_ready(&mut self, now_s: u32, unix_now: Option<u32>) -> Option<Released> {
        let unix_now = unix_now.filter(|&t| t >= MIN_PLAUSIBLE_UNIX_S);
        let i = self.oldest(|e| unix_now.is_some() || now_s >= e.deadline_s)?;
        let entry = self.slots[i].take()?;
        let unix_s = unix_now
            .map(|unix| unix.saturating_sub(now_s.saturating_sub(entry.event_s)))
            .filter(|&t| t >= MIN_PLAUSIBLE_UNIX_S);
        Some(Released {
            seq: entry.seq,
            unix_s,
        })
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

    const UNIX: u32 = 1_781_000_000; // mid-2026, plausible

    fn rel(seq: u32, unix_s: Option<u32>) -> Option<Released> {
        Some(Released { seq, unix_s })
    }

    #[test]
    fn waits_until_deadline_without_time() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(7, 100, 140).unwrap();
        // The wait counts from ready_s (end of the alarm), not from the event.
        assert_eq!(q.pop_ready(140 + DEFAULT_WAIT_S - 1, None), None);
        assert!(q.contains(7));
        assert_eq!(q.pop_ready(140 + DEFAULT_WAIT_S, None), rel(7, None));
        assert!(q.is_empty());
        assert!(!q.contains(7));
    }

    #[test]
    fn backfills_when_time_arrives() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(7, 100, 140).unwrap();
        assert_eq!(q.pop_ready(300, Some(UNIX)), rel(7, Some(UNIX - 200)));
    }

    #[test]
    fn backfill_also_after_deadline_if_not_yet_taken() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(1, 0, 0).unwrap();
        let t = UNIX - DEFAULT_WAIT_S - 10;
        assert_eq!(
            q.pop_ready(DEFAULT_WAIT_S + 10, Some(UNIX)),
            rel(1, Some(t))
        );
    }

    #[test]
    fn leaves_once() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(1, 10, 10).unwrap();
        assert!(q.pop_ready(10 + DEFAULT_WAIT_S, None).is_some());
        // The time arrives later: no second, corrected release (decision 34).
        assert_eq!(q.pop_ready(10 + DEFAULT_WAIT_S + 1, Some(UNIX)), None);
    }

    #[test]
    fn implausible_clock_is_ignored() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(1, 10, 10).unwrap();
        assert_eq!(q.pop_ready(20, Some(MIN_PLAUSIBLE_UNIX_S - 1)), None);
        assert_eq!(q.pop_ready(20, Some(0)), None);
        assert_eq!(q.len(), 1);
    }

    #[test]
    fn backfill_before_plausible_range_stays_unknown() {
        // Clock just became plausible, but the event is older than that by the arithmetic:
        // the backfilled time would be before 2026-01-01, so keep "unknown".
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(1, 10, 10).unwrap();
        assert_eq!(
            q.pop_ready(110, Some(MIN_PLAUSIBLE_UNIX_S + 50)),
            rel(1, None)
        );
    }

    #[test]
    fn event_after_now_does_not_underflow() {
        // A caller bug (event uptime ahead of now) must not panic or wrap.
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(1, 500, 500).unwrap();
        assert_eq!(q.pop_ready(400, Some(UNIX)), rel(1, Some(UNIX)));
    }

    #[test]
    fn deadline_near_u32_max_does_not_overflow() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(1, 10, u32::MAX - 5).unwrap();
        assert_eq!(q.pop_ready(u32::MAX - 1, None), None);
        assert!(q.pop_ready(u32::MAX, None).is_some());
    }

    #[test]
    fn full_queue_hands_seq_back() {
        let mut q = TimeWait::<2>::new(DEFAULT_WAIT_S);
        q.push(1, 1, 1).unwrap();
        q.push(2, 2, 2).unwrap();
        assert_eq!(q.push(3, 3, 3), Err(3));
        assert_eq!(q.len(), 2);
        assert!(!q.contains(3));
    }

    #[test]
    fn oldest_event_leaves_first() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        q.push(3, 30, 30).unwrap();
        q.push(1, 10, 10).unwrap();
        q.push(2, 20, 20).unwrap();
        let order: [Option<Released>; 3] = core::array::from_fn(|_| q.pop_ready(100, Some(UNIX)));
        assert_eq!(
            order,
            [
                rel(1, Some(UNIX - 90)),
                rel(2, Some(UNIX - 80)),
                rel(3, Some(UNIX - 70))
            ]
        );
        assert!(q.is_empty());
    }

    #[test]
    fn only_expired_leave_without_time() {
        let mut q = TimeWait::<4>::new(60);
        q.push(1, 0, 0).unwrap();
        q.push(2, 50, 50).unwrap();
        assert_eq!(q.pop_ready(60, None), rel(1, None));
        assert_eq!(q.pop_ready(60, None), None);
        assert_eq!(q.len(), 1);
    }

    #[test]
    fn slot_is_reused_after_pop() {
        let mut q = TimeWait::<1>::new(DEFAULT_WAIT_S);
        q.push(1, 1, 1).unwrap();
        assert!(q.pop_ready(2, Some(UNIX)).is_some());
        q.push(2, 3, 3).unwrap();
        assert_eq!(q.len(), 1);
    }

    #[test]
    fn contains_only_waiting() {
        let mut q = TimeWait::<4>::new(DEFAULT_WAIT_S);
        assert!(!q.contains(0));
        q.push(5, 1, 1).unwrap();
        assert!(q.contains(5) && !q.contains(4) && !q.contains(6));
    }
}
