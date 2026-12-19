// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review it.
//! The fall incident in the firmware loop: countdown, "I'm OK" button, modem steps and the fall
//! record in the journal (`parksense_core::falljournal`, decision 41).
//!
//! Not detection (rule A3.3): the team's detector calls [`FallLoop::fall`]. Until it exists,
//! the feature `fake-fall-button` turns a press of the button while nothing runs into a fall,
//! for bench tests only.
//!
//! Buzzer and LED follow the incident (`crate::alert`). [Prototype] Still missing:
//! - vibration (DRV2605L);
//! - without a modem (no number at build time, see `modem_uart`) every AT command is answered
//!   with a timeout at once, as if the modem never replied, so the sequence ends without SMS or
//!   call. GNSS follow-up polls are then off (`followup_max_polls: 0`), else a bench fall would
//!   stay open about 5 minutes. A press after the countdown is recorded as "cancelled after the
//!   alarm" (the call was attempted), though nothing went out;
//! - the charger sense (decision 24): the belt assumes it is not on charge;
//! - the clock: event times are "unknown" and wait for the time (decision 34).

use parksense_core::alarm::DEFAULT_COUNTDOWN_MS;
use parksense_core::atlink::deliver;
use parksense_core::delivery::Delivery;
use parksense_core::falljournal::FallJournal;
use parksense_core::flashlog::FlashLog;
use parksense_core::incident::{Incident, Step, DEFAULT_CALL_CAP_MS};
use parksense_core::modem::{Action, Event, SequenceConfig};
use std::time::{Duration, Instant};

use crate::alert::Alert;
use crate::journal_flash::PartitionFlash;
use crate::modem_uart::ModemPort;

#[cfg(all(feature = "fake-fall-button", not(debug_assertions)))]
compile_error!("fake-fall-button is for bench tests: not in a release build");

/// Pause before retrying a record the flash refused.
const RETRY_PAUSE: Duration = Duration::from_secs(1);

/// The journal, if it opened at boot.
pub type Journal = Option<FlashLog<PartitionFlash>>;

/// One fall incident at a time and its record.
pub struct FallLoop {
    incident: Incident,
    record: FallJournal,
    last_tick: Instant,
    /// The modem, if it opened.
    modem: Option<ModemPort>,
    /// Steps from modem lines this pass (kept to reuse the allocation).
    steps: Vec<Step>,
    /// The timeout or delay event due and when.
    modem_due: Option<(Instant, Event)>,
    /// No flash retry of the final record before this moment.
    retry_at: Instant,
    /// Buzzer and LED.
    alert: Alert,
}

impl FallLoop {
    /// Nothing running.
    pub fn new(now: Instant, modem: Option<ModemPort>, alert: Alert) -> Self {
        let mut seq = SequenceConfig::default();
        if modem.is_none() {
            // Nothing to wait for (see the module docs).
            seq.followup_max_polls = 0;
        }
        Self {
            incident: Incident::new(DEFAULT_COUNTDOWN_MS, seq, DEFAULT_CALL_CAP_MS),
            record: FallJournal::new(),
            last_tick: now,
            modem,
            steps: Vec::new(),
            modem_due: None,
            retry_at: now,
            alert,
        }
    }

    /// The detector reports a fall at uptime `now_s` lasting `duration_ms` (decision 40).
    /// Returns `false` after a flash error (already logged).
    pub fn fall<const N: usize>(
        &mut self,
        journal: &mut Journal,
        delivery: &mut Delivery<N>,
        now_s: u32,
        duration_ms: u32,
    ) -> bool {
        let step = self.incident.fall_detected(false);
        self.act(step, Instant::now());
        let Some(log) = journal.as_mut() else {
            return true;
        };
        match self
            .record
            .fall_detected(log, delivery, step, now_s, None, duration_ms)
        {
            Ok(()) => true,
            Err(e) => {
                log::error!("fall: cannot store the draft: {e:?}");
                false
            }
        }
    }

    /// A fall incident (countdown, SMS, call or GPS) is running.
    pub fn active(&self) -> bool {
        self.incident.active()
    }

    /// Run once per loop. `pressed`: the button went down since the last call.
    /// Returns `false` after a flash error (already logged).
    pub fn poll<const N: usize>(
        &mut self,
        journal: &mut Journal,
        delivery: &mut Delivery<N>,
        now_s: u32,
        pressed: bool,
    ) -> bool {
        let now = Instant::now();
        let mut ok = true;

        if pressed {
            if cfg!(feature = "fake-fall-button") && !self.incident.active() {
                log::warn!("test: the button stands in for the detector, fake fall");
                ok &= self.fall(journal, delivery, now_s, 0);
            } else {
                let step = self.incident.button();
                ok &= self.after(journal, delivery, step, now_s, now);
            }
        }

        let mut steps = core::mem::take(&mut self.steps);
        if let Some(modem) = self.modem.as_mut() {
            let incident = &mut self.incident;
            modem.read(|chunk| steps.push(deliver(incident, chunk)));
        }
        for step in steps.drain(..) {
            ok &= self.after(journal, delivery, step, now_s, now);
        }
        self.steps = steps;

        if let Some((due, event)) = self.modem_due {
            if now >= due {
                self.modem_due = None;
                let step = self.incident.modem_event(event);
                ok &= self.after(journal, delivery, step, now_s, now);
            }
        }

        let dt_ms =
            u32::try_from(now.duration_since(self.last_tick).as_millis()).unwrap_or(u32::MAX);
        self.last_tick = now;
        let step = self.incident.tick(dt_ms);
        // Always, even for `Step::None`: the call cap closes the incident so.
        ok &= self.after(journal, delivery, step, now_s, now);
        self.alert
            .update(self.incident.phase(), self.incident.cancel_pressed(), dt_ms);
        ok
    }

    /// Do what `step` asks, then let the fall record see it. A record the flash refused is
    /// retried at most once per [`RETRY_PAUSE`].
    fn after<const N: usize>(
        &mut self,
        journal: &mut Journal,
        delivery: &mut Delivery<N>,
        step: Step,
        now_s: u32,
        now: Instant,
    ) -> bool {
        self.act(step, now);
        let Some(log) = journal.as_mut() else {
            return true;
        };
        self.record
            .note(delivery, step, self.incident.fall_cancel(), now_s);
        if !self.record.pending() || now < self.retry_at {
            return true;
        }
        match self.record.flush(log, delivery) {
            Ok(()) => true,
            Err(e) => {
                log::error!("fall: cannot store the record, retrying: {e:?}");
                self.retry_at = now + RETRY_PAUSE;
                false
            }
        }
    }

    fn act(&mut self, step: Step, now: Instant) {
        match step {
            Step::None | Step::Modem(Action::None) => {}
            Step::CountdownStarted => log::warn!("fall: countdown started"),
            Step::CancelledInTime => {
                log::info!("fall: cancelled in time");
                self.modem_due = None;
            }
            Step::Modem(Action::Send { cmd, timeout_ms }) => {
                let position = self.incident.position();
                let due = match self.modem.as_mut().map(|m| m.send(cmd, position)) {
                    Some(Ok(())) => {
                        log::info!("modem: -> {cmd:?}");
                        now + Duration::from_millis(u64::from(timeout_ms))
                    }
                    Some(Err(e)) => {
                        log::error!("modem: {cmd:?} not sent: {e:?}");
                        now
                    }
                    None => {
                        log::warn!("modem: off, {cmd:?} not sent");
                        now
                    }
                };
                self.modem_due = Some((due, Event::Timeout));
            }
            Step::Modem(Action::Wait { ms }) => {
                self.modem_due = Some((
                    now + Duration::from_millis(u64::from(ms)),
                    Event::DelayElapsed,
                ));
            }
            Step::Modem(Action::Finished(outcome)) => {
                log::info!("fall: emergency sequence over: {outcome:?}");
                self.modem_due = None;
                if let Some(modem) = self.modem.as_mut() {
                    modem.gnss_off();
                }
            }
        }
    }
}
