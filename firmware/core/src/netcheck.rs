// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-20); the team must review it.
//! Network registration check (decision 44): once the modem answers, ask `AT+CREG?` and then
//! `AT+CEREG?`, at once and every [`CHECK_EVERY_MS`] after. The result is logged and goes into
//! the STATUS flags ([`crate::status::FLAG_NO_NETWORK`]), so the team sees on the phone that an
//! SMS would probably not leave. It only reports: the emergency sequence sends the SMS even when
//! registration looks bad (manual 6.2.2, 4.2.1, 5.2.2).
//!
//! The check shares the UART with the emergency sequence, so a round starts only while no
//! incident is active. A round that is under way when a fall starts may finish its open query
//! (at most [`ANSWER_WAIT_MS`]) but sends nothing new; the 30 s countdown is longer than one
//! wait, so the line is free before the sequence takes it.

use crate::modem::{RegStatus, parse_cereg, parse_creg};

/// Pause between two checks.
pub const CHECK_EVERY_MS: u64 = 60_000;
/// Wait for the final `OK`/`ERROR`. The manual gives at most 9 s for both commands
/// (4.2.1, 5.2.2); one more second of margin.
pub const ANSWER_WAIT_MS: u64 = 10_000;

/// Quiet time after an incident before the next round: the `OK` to `gnss_off`
/// (`AT+CGNSSPWR=0`, up to 9 s) must not be taken for an answer.
pub const AFTER_INCIDENT_MS: u64 = 10_000;
/// After the modem comes up it is usually still searching: during this time "not registered"
/// is reported as [`Network::Unknown`], so the log and the app do not raise a false alarm.
pub const STARTUP_GRACE_MS: u64 = 120_000;

/// What the last finished check said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// No finished check since the modem came up (or neither query got an answer).
    Unknown,
    /// `+CREG` or `+CEREG` reports a registration (home, roaming or SMS only).
    Registered,
    /// Both answered, neither reports a registration (searching, denied, emergency only...),
    /// and the modem has been up for at least [`STARTUP_GRACE_MS`].
    NotRegistered,
}

/// Query the firmware must send: `modem::cs_registration` or `modem::eps_registration`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query {
    Creg,
    Cereg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Nothing under way; the next round starts at `next_ms`.
    Idle,
    /// `query` must be sent on the next tick.
    Due(Query),
    /// `query` was sent at the given time; waiting for `OK`/`ERROR`.
    Waiting(Query, u64),
}

/// Registration check, driven by [`Self::tick`] and fed with modem lines by [`Self::line`].
#[derive(Debug, Clone, Copy)]
pub struct NetCheck {
    step: Step,
    next_ms: u64,
    creg: Option<RegStatus>,
    cereg: Option<RegStatus>,
    network: Network,
    /// When the modem became ready (first tick with `ready`).
    ready_since: Option<u64>,
}

impl Default for NetCheck {
    fn default() -> Self {
        Self::new()
    }
}

impl NetCheck {
    pub const fn new() -> Self {
        Self {
            step: Step::Idle,
            next_ms: 0,
            creg: None,
            cereg: None,
            network: Network::Unknown,
            ready_since: None,
        }
    }

    pub const fn network(&self) -> Network {
        self.network
    }

    /// Call each loop pass. `ready`: the modem answered after power-up (`SupplyState::Ready`).
    /// `idle`: no incident is active. Returns the query to send now, if any.
    pub fn tick(&mut self, now_ms: u64, ready: bool, idle: bool) -> Option<Query> {
        if !ready {
            // Off, booting or silent: forget everything, check at once once it is back.
            *self = Self::new();
            return None;
        }
        if let Step::Waiting(q, since) = self.step
            && now_ms.saturating_sub(since) >= ANSWER_WAIT_MS
        {
            self.finished(q, now_ms);
        }
        self.ready_since.get_or_insert(now_ms);
        if !idle {
            // After the incident, leave the line alone for a while (see AFTER_INCIDENT_MS).
            self.next_ms = self.next_ms.max(now_ms.saturating_add(AFTER_INCIDENT_MS));
        }
        match self.step {
            Step::Idle if idle && now_ms >= self.next_ms => self.send(Query::Creg, now_ms),
            Step::Due(q) if idle => self.send(q, now_ms),
            // A fall started between two queries: drop the rest of the round.
            Step::Due(_) => {
                self.round_over(now_ms);
                None
            }
            _ => None,
        }
    }

    /// Feed every modem line that does not belong to the emergency sequence.
    pub fn line(&mut self, line: &[u8], now_ms: u64) {
        let Step::Waiting(q, _) = self.step else {
            return;
        };
        let line = line.trim_ascii();
        match q {
            Query::Creg => {
                if let Some(s) = parse_creg(line) {
                    self.creg = Some(s);
                }
            }
            Query::Cereg => {
                if let Some(s) = parse_cereg(line) {
                    self.cereg = Some(s);
                }
            }
        }
        if line == b"OK" || line == b"ERROR" || line.starts_with(b"+CME ERROR") {
            self.finished(q, now_ms);
        }
    }

    fn send(&mut self, q: Query, now_ms: u64) -> Option<Query> {
        if q == Query::Creg {
            self.creg = None;
            self.cereg = None;
        }
        self.step = Step::Waiting(q, now_ms);
        Some(q)
    }

    /// `q` got its final result or timed out.
    fn finished(&mut self, q: Query, now_ms: u64) {
        match q {
            Query::Creg => self.step = Step::Due(Query::Cereg),
            Query::Cereg => {
                let settled = self
                    .ready_since
                    .is_some_and(|t| now_ms.saturating_sub(t) >= STARTUP_GRACE_MS);
                self.network = match verdict(self.creg, self.cereg) {
                    Network::NotRegistered if !settled => Network::Unknown,
                    v => v,
                };
                self.round_over(now_ms);
            }
        }
    }

    fn round_over(&mut self, now_ms: u64) {
        self.step = Step::Idle;
        self.next_ms = now_ms.saturating_add(CHECK_EVERY_MS);
    }
}

fn registered(s: RegStatus) -> bool {
    matches!(
        s,
        RegStatus::Home | RegStatus::Roaming | RegStatus::SmsOnlyHome | RegStatus::SmsOnlyRoaming
    )
}

fn verdict(creg: Option<RegStatus>, cereg: Option<RegStatus>) -> Network {
    match (creg, cereg) {
        (a, b) if a.is_some_and(registered) || b.is_some_and(registered) => Network::Registered,
        // Both answered and neither is registered.
        (Some(_), Some(_)) => Network::NotRegistered,
        // One query got no answer: the other side may well be registered.
        _ => Network::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One full round at `t`: both queries answered with the given lines.
    fn round(n: &mut NetCheck, t: u64, creg: &[u8], cereg: &[u8]) {
        assert_eq!(n.tick(t, true, true), Some(Query::Creg));
        n.line(creg, t + 10);
        n.line(b"OK", t + 20);
        assert_eq!(n.tick(t + 30, true, true), Some(Query::Cereg));
        n.line(cereg, t + 40);
        n.line(b"OK", t + 50);
    }

    #[test]
    fn checks_at_once_when_ready_then_every_minute() {
        let mut n = NetCheck::new();
        assert_eq!(n.tick(0, false, true), None);
        round(&mut n, 100, b"+CREG: 0,1", b"+CEREG: 0,1");
        assert_eq!(n.network(), Network::Registered);
        assert_eq!(n.tick(100 + CHECK_EVERY_MS, true, true), None);
        assert_eq!(n.tick(150 + CHECK_EVERY_MS, true, true), Some(Query::Creg));
    }

    #[test]
    fn verdicts() {
        let cases: [(&[u8], &[u8], Network); 8] = [
            (b"+CREG: 0,1", b"+CEREG: 0,2", Network::Registered),
            (b"+CREG: 0,2", b"+CEREG: 0,5", Network::Registered),
            (b"+CREG: 0,6", b"+CEREG: 0,0", Network::Registered),
            (b"+CREG: 0,2", b"+CEREG: 0,3", Network::NotRegistered),
            (b"+CREG: 0,11", b"+CEREG: 0,0", Network::NotRegistered),
            (b"+CREG: 0,2", b"ERROR", Network::Unknown),
            (b"ERROR", b"+CEREG: 0,1", Network::Registered),
            (b"ERROR", b"ERROR", Network::Unknown),
        ];
        for (creg, cereg, want) in cases {
            let mut n = NetCheck::new();
            let t = STARTUP_GRACE_MS;
            assert_eq!(n.tick(0, true, false), None);
            assert_eq!(n.tick(t, true, true), Some(Query::Creg));
            n.line(creg, t + 1);
            n.line(b"OK", t + 2);
            assert_eq!(n.tick(t + 3, true, true), Some(Query::Cereg));
            n.line(cereg, t + 4);
            n.line(b"OK", t + 5);
            assert_eq!(n.network(), want, "{creg:?} {cereg:?}");
        }
    }

    #[test]
    fn a_silent_query_times_out_and_the_round_goes_on() {
        let mut n = NetCheck::new();
        assert_eq!(n.tick(0, true, true), Some(Query::Creg));
        assert_eq!(n.tick(ANSWER_WAIT_MS - 1, true, true), None);
        assert_eq!(n.tick(ANSWER_WAIT_MS, true, true), Some(Query::Cereg));
        n.line(b"+CEREG: 0,1", ANSWER_WAIT_MS + 1);
        n.line(b"OK", ANSWER_WAIT_MS + 2);
        assert_eq!(n.network(), Network::Registered);
    }

    #[test]
    fn searching_right_after_power_up_is_not_an_alarm() {
        let mut n = NetCheck::new();
        round(&mut n, 0, b"+CREG: 0,2", b"+CEREG: 0,2");
        assert_eq!(n.network(), Network::Unknown);
        round(&mut n, STARTUP_GRACE_MS, b"+CREG: 0,2", b"+CEREG: 0,2");
        assert_eq!(n.network(), Network::NotRegistered);
    }

    #[test]
    fn a_fall_stops_new_queries_but_lets_the_open_one_finish() {
        let mut n = NetCheck::new();
        // No round starts during an incident.
        assert_eq!(n.tick(0, true, false), None);
        let mut n = NetCheck::new();
        // A round under way when the fall starts: CREG answers, CEREG is never sent.
        assert_eq!(n.tick(10, true, true), Some(Query::Creg));
        n.line(b"+CREG: 0,1", 20);
        n.line(b"OK", 30);
        assert_eq!(n.tick(40, true, false), None);
        assert_eq!(n.tick(50, true, false), None);
        assert_eq!(n.network(), Network::Unknown);
        // After the incident the next round waits for the period.
        assert_eq!(n.tick(41 + CHECK_EVERY_MS, true, true), Some(Query::Creg));
    }

    #[test]
    fn a_round_waits_a_moment_after_an_incident() {
        let mut n = NetCheck::new();
        assert_eq!(n.tick(0, true, false), None);
        assert_eq!(n.tick(1_000, true, false), None);
        assert_eq!(n.tick(1_001, true, true), None);
        assert_eq!(n.tick(1_000 + AFTER_INCIDENT_MS - 1, true, true), None);
        assert_eq!(
            n.tick(1_000 + AFTER_INCIDENT_MS, true, true),
            Some(Query::Creg)
        );
    }

    #[test]
    fn the_modem_going_away_resets_the_result() {
        let mut n = NetCheck::new();
        round(&mut n, 0, b"+CREG: 0,1", b"+CEREG: 0,1");
        assert_eq!(n.network(), Network::Registered);
        assert_eq!(n.tick(100, false, true), None);
        assert_eq!(n.network(), Network::Unknown);
        assert_eq!(n.tick(200, true, true), Some(Query::Creg));
    }

    #[test]
    fn lines_without_an_open_query_and_foreign_answers_are_ignored() {
        let mut n = NetCheck::new();
        n.line(b"OK", 0);
        assert_eq!(n.tick(1, true, true), Some(Query::Creg));
        // A +CEREG line while waiting for +CREG does not count.
        n.line(b"+CEREG: 0,1", 2);
        n.line(b"+CME ERROR: 30", 3);
        assert_eq!(n.tick(4, true, true), Some(Query::Cereg));
        n.line(b"+CREG: 0,1", 5);
        n.line(b"OK", 6);
        assert_eq!(n.network(), Network::Unknown);
    }
}
