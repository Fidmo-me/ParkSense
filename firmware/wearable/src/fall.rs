// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19, charger interlock the same day); the
// team must review it.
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
//! - a fall right after power-up (charger just unplugged, or boot) meets a modem still booting:
//!   the first commands may time out.
//!
//! Charger interlock (decision 24): the modem supply steps (`parksense_core::modemsupply`) run
//! here, and a fall reported while the charger is connected and nothing runs is ignored (nobody
//! wears the belt on charge). An incident that started off the charger runs to its end. Bench
//! tests with a modem therefore need the belt off USB once `CHARGER_SENSE_WIRED` is set (the
//! XIAO's own USB counts as a charger). Without a modem nothing is ignored.
//! - the clock: event times are "unknown" and wait for the time (decision 34).

use parksense_core::alarm::DEFAULT_COUNTDOWN_MS;
use parksense_core::atlink::{classify, deliver, Chunk};
use parksense_core::delivery::Delivery;
use parksense_core::falljournal::FallJournal;
use parksense_core::flashlog::FlashLog;
use parksense_core::incident::{Incident, Phase, Step, DEFAULT_CALL_CAP_MS};
use parksense_core::modem::{Action, Event, FinalResult, SequenceConfig};
use parksense_core::modemsupply::{ModemSupply, SupplyState};
use parksense_core::netcheck::{NetCheck, Network, ANSWER_WAIT_MS};

// A registration query open when a fall starts must be over before the sequence owns the line.
const _: () = assert!(DEFAULT_COUNTDOWN_MS as u64 > ANSWER_WAIT_MS + 5_000);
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
    /// Modem power steps (decision 24).
    supply: ModemSupply,
    /// Uptime zero of `supply`.
    started: Instant,
    /// A charger was connected at the last [`FallLoop::poll`].
    charging: bool,
    /// Network registration check (decision 44).
    net: NetCheck,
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
            supply: ModemSupply::new(),
            started: now,
            charging: false,
            net: NetCheck::new(),
        }
    }

    /// The detector reports a fall at uptime `now_s` lasting `duration_ms` (decision 40).
    /// Ignored (logged) on the charger, see the module docs. Returns `false` after a flash
    /// error (already logged).
    pub fn fall<const N: usize>(
        &mut self,
        journal: &mut Journal,
        delivery: &mut Delivery<N>,
        now_s: u32,
        duration_ms: u32,
    ) -> bool {
        // Only with a modem: decision 24 is about the modem, and a bench build without one
        // (no number) keeps every fall.
        if self.charging && self.modem.is_some() && !self.incident.active() {
            log::warn!("fall: IGNORED, the belt is on charge (decision 24)");
            return true;
        }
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

    /// Last registration check; `None` when this build has no modem (decision 44).
    pub fn network(&self) -> Option<Network> {
        self.modem.as_ref().map(|_| self.net.network())
    }

    /// A fall incident (countdown, SMS, call or GPS) is running.
    pub fn active(&self) -> bool {
        self.incident.active()
    }

    /// Run once per loop. `pressed`: the button went down since the last call. `charging`:
    /// debounced, both charger inputs OR-ed (`Power::charger_connected`).
    /// Returns `false` after a flash error (already logged).
    pub fn poll<const N: usize>(
        &mut self,
        journal: &mut Journal,
        delivery: &mut Delivery<N>,
        now_s: u32,
        pressed: bool,
        charging: bool,
    ) -> bool {
        let now = Instant::now();
        let mut ok = true;
        self.charging = charging;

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
            let ms =
                u64::try_from(now.duration_since(self.started).as_millis()).unwrap_or(u64::MAX);
            // The sequence owns the line after the countdown; before, a probe may still go out.
            let busy = matches!(self.incident.phase(), Phase::Emergency | Phase::CallOpen);
            let was = self.supply.state();
            modem.apply(self.supply.tick(ms, charging, self.incident.active(), busy));
            let ready = self.supply.state() == SupplyState::Ready;
            let net_was = self.net.network();
            if let Some(q) = self.net.tick(ms, ready, !self.incident.active()) {
                modem.query(q);
            }
            let incident = &mut self.incident;
            let supply = &mut self.supply;
            let net = &mut self.net;
            modem.read(|chunk| {
                if busy {
                    steps.push(deliver(incident, chunk));
                    return;
                }
                if let Chunk::Line(line) = chunk {
                    net.line(line, ms);
                }
                if classify(chunk) == Some(Event::Final(FinalResult::Ok)) {
                    // A probe answer (counts only while booting), a registration answer or
                    // the `OK` to `gnss_off`.
                    supply.answered();
                }
            });
            log_supply(was, self.supply.state());
            log_network(net_was, self.net.network());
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

/// Log a change of the registration check result.
fn log_network(was: Network, now: Network) {
    if was == now {
        return;
    }
    match now {
        Network::Registered => log::info!("modem: registered in the network (SMS not guaranteed)"),
        Network::NotRegistered => {
            log::warn!("modem: NOT registered in the network, an SMS would probably not leave")
        }
        Network::Unknown => log::info!("modem: network state unknown"),
    }
}

/// Log the supply steps worth knowing on the bench.
fn log_supply(was: SupplyState, now: SupplyState) {
    if was == now {
        return;
    }
    match now {
        SupplyState::Ready => log::info!("modem: answers"),
        SupplyState::Silent => {
            log::warn!("modem: no OK to ATE0 after PWRKEY, modem off or broken (kept powered)")
        }
        SupplyState::Off => log::info!("modem: off, charger connected (decision 24)"),
        _ => {}
    }
}
