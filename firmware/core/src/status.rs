// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review it.
//! STATUS packets (battery voltage) for the app, decision 43: one right after the app subscribes,
//! then one every [`STATUS_EVERY_S`] while it stays subscribed. The firmware does not measure
//! during a fall alarm (buzzer, motor and modem pull the battery down) and tries again later. They go through
//! [`crate::delivery::Delivery::queue_status`] and never into the journal, so a belt far from the
//! phone does not pile them up or push falls out of the 16 KB ring.

use crate::modem::MIN_PLAUSIBLE_UNIX_S;
use crate::netcheck::Network;
use crate::proto::{COORD_UNKNOWN, Packet, PacketType};

/// Period of STATUS packets while the app stays subscribed.
pub const STATUS_EVERY_S: u32 = 30 * 60;
/// Next try after a STATUS that could not be measured (failed read, alarm running).
pub const STATUS_RETRY_S: u32 = 60;

/// Decides when a STATUS is due.
#[derive(Debug, Clone, Copy, Default)]
pub struct StatusTimer {
    /// Uptime when the next STATUS is due; `None` while the app is not subscribed.
    next_s: Option<u32>,
}

impl StatusTimer {
    pub const fn new() -> Self {
        Self { next_s: None }
    }

    /// Call each loop pass with the subscription state and the uptime. `true` while a STATUS is
    /// due: at once on a new subscription, then [`STATUS_EVERY_S`] after each [`Self::done`].
    /// Stays `true` until [`Self::done`] or [`Self::retry`] is called.
    pub fn due(&mut self, subscribed: bool, now_s: u32) -> bool {
        if !subscribed {
            self.next_s = None;
            return false;
        }
        now_s >= *self.next_s.get_or_insert(now_s)
    }

    /// A STATUS was queued at `now_s`.
    pub fn done(&mut self, now_s: u32) {
        self.next_s = Some(now_s.saturating_add(STATUS_EVERY_S));
    }

    /// Something worth showing changed (network flags): make a STATUS due now, if subscribed.
    pub fn soon(&mut self, now_s: u32) {
        if let Some(next) = self.next_s.as_mut() {
            *next = (*next).min(now_s);
        }
    }

    /// No STATUS could be measured now: try again in [`STATUS_RETRY_S`].
    pub fn retry(&mut self, now_s: u32) {
        self.next_s = Some(now_s.saturating_add(STATUS_RETRY_S));
    }
}

/// STATUS flag (bit 0, decision 44): the last registration check said "not registered", so an SMS
/// would probably not leave.
pub const FLAG_NO_NETWORK: u16 = 1 << 0;
/// STATUS flag (bit 1, decision 44): the network state is unknown: no modem in this build, modem
/// off (charger), not answering, or no check finished yet.
pub const FLAG_NETWORK_UNKNOWN: u16 = 1 << 1;

/// STATUS flags for a network state (`None`: no modem in this build).
pub fn network_flags(network: Option<Network>) -> u16 {
    match network {
        Some(Network::Registered) => 0,
        Some(Network::NotRegistered) => FLAG_NO_NETWORK,
        Some(Network::Unknown) | None => FLAG_NETWORK_UNKNOWN,
    }
}

/// STATUS packet: `value_a` = battery in mV, `value_b` = flags ([`FLAG_NO_NETWORK`],
/// [`FLAG_NETWORK_UNKNOWN`], other bits 0, PROTOCOL.md). The time is the unix time if known (and plausible), otherwise the uptime,
/// which the app reads as "time unknown" (decision 30).
pub fn status_packet(battery_mv: u32, flags: u16, uptime_s: u32, unix_now: Option<u32>) -> Packet {
    Packet {
        ptype: PacketType::Status,
        timestamp_s: unix_now
            .filter(|&t| t >= MIN_PLAUSIBLE_UNIX_S)
            .unwrap_or(uptime_s),
        value_a: battery_mv,
        lat_e7: COORD_UNKNOWN,
        lon_e7: COORD_UNKNOWN,
        value_b: flags,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_on_subscribe_then_every_period() {
        let mut t = StatusTimer::new();
        assert!(!t.due(false, 5));
        assert!(t.due(true, 10));
        assert!(t.due(true, 11), "stays due until done");
        t.done(11);
        assert!(!t.due(true, 12));
        assert!(!t.due(true, 11 + STATUS_EVERY_S - 1));
        assert!(t.due(true, 11 + STATUS_EVERY_S));
    }

    #[test]
    fn retry_comes_back_sooner() {
        let mut t = StatusTimer::new();
        assert!(t.due(true, 10));
        t.retry(10);
        assert!(!t.due(true, 10 + STATUS_RETRY_S - 1));
        assert!(t.due(true, 10 + STATUS_RETRY_S));
    }

    #[test]
    fn a_new_subscription_is_due_at_once() {
        let mut t = StatusTimer::new();
        assert!(t.due(true, 10));
        t.done(10);
        assert!(!t.due(false, 20));
        assert!(t.due(true, 30), "reconnect must send a fresh STATUS");
    }

    #[test]
    fn packet_uses_unix_time_only_when_plausible() {
        let p = status_packet(3870, 0, 42, Some(MIN_PLAUSIBLE_UNIX_S + 5));
        assert_eq!(p.ptype, PacketType::Status);
        assert_eq!(p.value_a, 3870);
        assert_eq!(p.timestamp_s, MIN_PLAUSIBLE_UNIX_S + 5);
        assert_eq!(
            (p.lat_e7, p.lon_e7, p.value_b),
            (COORD_UNKNOWN, COORD_UNKNOWN, 0)
        );
        assert_eq!(status_packet(3870, 0, 42, None).timestamp_s, 42);
        assert_eq!(status_packet(3870, FLAG_NO_NETWORK, 42, None).value_b, 1);
        assert_eq!(status_packet(3870, 0, 42, Some(1000)).timestamp_s, 42);
    }

    #[test]
    fn network_flags_per_state() {
        assert_eq!(network_flags(Some(Network::Registered)), 0);
        assert_eq!(network_flags(Some(Network::NotRegistered)), 1);
        assert_eq!(network_flags(Some(Network::Unknown)), 2);
        assert_eq!(network_flags(None), 2);
    }

    #[test]
    fn soon_brings_the_next_status_forward_only_while_subscribed() {
        let mut t = StatusTimer::new();
        t.soon(5);
        assert!(!t.due(false, 5));
        assert!(t.due(true, 10));
        t.done(10);
        assert!(!t.due(true, 20));
        t.soon(20);
        assert!(t.due(true, 20));
    }
}
