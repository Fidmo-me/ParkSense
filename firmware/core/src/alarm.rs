// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-07); the team must review and understand it before use.
//! Emergency countdown: after a detected fall the wearable waits for the
//! user to press "I'm OK"; if the time runs out, the emergency call starts.

/// Default countdown length in milliseconds.
pub const DEFAULT_COUNTDOWN_MS: u32 = 30_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlarmState {
    Idle,
    Counting {
        remaining_ms: u32,
    },
    Cancelled,
    /// Countdown expired: the caller must send SMS and place the call.
    Triggered,
}

#[derive(Debug, Clone, Copy)]
pub struct Alarm {
    state: AlarmState,
    countdown_ms: u32,
}

impl Alarm {
    pub const fn new(countdown_ms: u32) -> Self {
        Self {
            state: AlarmState::Idle,
            countdown_ms,
        }
    }

    pub const fn state(&self) -> AlarmState {
        self.state
    }

    /// Start the countdown after a fall. Ignored if already counting or triggered.
    pub fn start(&mut self) {
        if matches!(self.state, AlarmState::Idle | AlarmState::Cancelled) {
            self.state = AlarmState::Counting {
                remaining_ms: self.countdown_ms,
            };
        }
    }

    /// The user pressed the "I'm OK" button.
    pub fn cancel(&mut self) {
        if matches!(self.state, AlarmState::Counting { .. }) {
            self.state = AlarmState::Cancelled;
        }
    }

    /// Advance time by `dt_ms`; returns the new state.
    pub fn tick(&mut self, dt_ms: u32) -> AlarmState {
        if let AlarmState::Counting { remaining_ms } = self.state {
            self.state = if dt_ms >= remaining_ms {
                AlarmState::Triggered
            } else {
                AlarmState::Counting {
                    remaining_ms: remaining_ms - dt_ms,
                }
            };
        }
        self.state
    }

    /// Return to idle after the emergency was handled or the user was cleared.
    pub fn reset(&mut self) {
        self.state = AlarmState::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triggers_after_countdown() {
        let mut a = Alarm::new(DEFAULT_COUNTDOWN_MS);
        a.start();
        assert_eq!(a.tick(29_999), AlarmState::Counting { remaining_ms: 1 });
        assert_eq!(a.tick(1), AlarmState::Triggered);
    }

    #[test]
    fn cancel_stops_countdown() {
        let mut a = Alarm::new(DEFAULT_COUNTDOWN_MS);
        a.start();
        a.tick(10_000);
        a.cancel();
        assert_eq!(a.tick(60_000), AlarmState::Cancelled);
    }

    #[test]
    fn cancel_after_trigger_does_nothing() {
        let mut a = Alarm::new(1_000);
        a.start();
        a.tick(1_000);
        a.cancel();
        assert_eq!(a.state(), AlarmState::Triggered);
    }

    #[test]
    fn start_is_ignored_while_counting() {
        let mut a = Alarm::new(1_000);
        a.start();
        a.tick(400);
        a.start();
        assert_eq!(a.state(), AlarmState::Counting { remaining_ms: 600 });
    }
}
