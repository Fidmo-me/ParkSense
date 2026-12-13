// AI-DRAFT: written by an AI assistant; the team must review and understand it before use.
//! Step targets and reaction-time logic for the rehab station.
//!
//! Six targets (a WS2812B ring plus an FSR-406 pressure sensor each). The
//! caller supplies the order of the targets and the time; this module decides
//! which target is lit, detects presses and measures reaction times. It does
//! no I/O: the caller reads `lit_target()` to drive the LEDs and passes the
//! six pressure readings to `update()`.
//!
//! Timeline of one trial:
//! ```text
//!  Gap (all LEDs off, gap_ms)  ->  Lit (one LED ring on, up to timeout_ms)
//!       |  press here = EarlyPress          |  right pad  = Hit (reaction time)
//!       |                                   |  other pad  = WrongPress (trial continues)
//!       v                                   |  nothing    = Timeout
//!  next trial ... until the order is used up -> Done
//! ```
//!
//! Rules worth knowing:
//! * A press is a *rising edge*: `debounce_samples` consecutive samples at or
//!   above the threshold. To press again the pad must first be released (the
//!   same number of consecutive samples below the threshold). A foot that is
//!   already standing on a pad when it lights up therefore does NOT count as a
//!   hit (the press began in the gap and was counted as an early press).
//! * Reaction time = time of the sample that *confirms* the press minus the
//!   time the target was lit. It therefore includes the debounce latency
//!   `(debounce_samples - 1) * sample_period`.
//! * `update()` returns at most one event per call, by priority
//!   Hit/Timeout/TargetLit, then EarlyPress/WrongPress. Faulty presses are
//!   always counted in `stats()` even when a higher-priority event hides them.
//! * Timeout fires when `elapsed > timeout_ms` (strictly greater); a confirmed
//!   press at `elapsed <= timeout_ms` is a hit.
//! * Time uses wrapping `u32` milliseconds, so a counter wrap is harmless.

/// Number of step targets on the station.
pub const N_TARGETS: usize = 6;
/// Maximum number of trials in one session (arbitrary capacity, fixed memory).
pub const MAX_TRIALS: usize = 24;

/// Press detection and trial timing parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepsConfig {
    /// Reading (raw ADC counts) at or above which the pad counts as pressed.
    pub press_threshold: u16,
    /// Consecutive samples needed to confirm a press or a release (min 1).
    pub debounce_samples: u8,
    /// A lit target that is not hit within this time is a miss.
    pub timeout_ms: u32,
    /// Pause with all LEDs off before each target is lit.
    pub gap_ms: u32,
}

/// Debounced pressed/released detector for one pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PressDetector {
    threshold: u16,
    debounce: u8,
    pressed: bool,
    run: u8,
}

impl PressDetector {
    pub const fn new(threshold: u16, debounce_samples: u8) -> Self {
        Self {
            threshold,
            debounce: if debounce_samples == 0 {
                1
            } else {
                debounce_samples
            },
            pressed: false,
            run: 0,
        }
    }

    /// Debounced state (true while a confirmed press is held).
    pub const fn is_pressed(&self) -> bool {
        self.pressed
    }

    /// Feed one reading. Returns true exactly once per press: on the sample
    /// that completes `debounce` consecutive readings at or above the threshold.
    /// Release needs `debounce` consecutive readings below the threshold, so
    /// contact bounce on release cannot cause a second press.
    pub fn update(&mut self, reading: u16) -> bool {
        let above = reading >= self.threshold;
        // `above != pressed` means the reading disagrees with the debounced state.
        if above == self.pressed {
            self.run = 0;
            return false;
        }
        self.run = self.run.saturating_add(1);
        if self.run >= self.debounce {
            self.pressed = above;
            self.run = 0;
            return above;
        }
        false
    }
}

/// Things the caller may want to show or log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepEvent {
    /// Target `target` just lit up (the caller switches the LED ring on).
    TargetLit { target: u8 },
    /// The lit target was pressed.
    Hit { target: u8, reaction_ms: u32 },
    /// The lit target was not pressed in time.
    Timeout { target: u8 },
    /// A pad was pressed while no target was lit.
    EarlyPress { target: u8 },
    /// A pad other than the lit one was pressed.
    WrongPress { target: u8 },
}

/// Why `start` refused the order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartError {
    EmptyOrder,
    TooManyTrials,
    /// An entry is not in `0..N_TARGETS`.
    BadTarget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    Gap { since_ms: u32 },
    Lit { target: u8, since_ms: u32 },
    Done,
}

/// Counters of one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StepsStats {
    pub hits: u32,
    pub timeouts: u32,
    /// Presses while no target was lit.
    pub early_presses: u32,
    /// Presses on a pad other than the lit one.
    pub wrong_presses: u32,
}

/// Score weights. ALL VALUES ARE PLACEHOLDERS for the team to tune; none is
/// based on clinical data [НЕ ПРОВЕРЕНО].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScoreWeights {
    /// Points a hit is worth regardless of speed (placeholder 60).
    pub hit_points: u32,
    /// Extra points for a perfectly fast hit (placeholder 40).
    /// `hit_points + speed_points` should be 100.
    pub speed_points: u32,
    /// Reaction at or below this earns full speed points (placeholder 300 ms).
    pub fast_ms: u32,
    /// Reaction at or above this earns no speed points (placeholder 2000 ms).
    pub slow_ms: u32,
    /// Points subtracted per early or wrong press (placeholder 3).
    pub false_press_penalty: u32,
}

impl Default for ScoreWeights {
    fn default() -> Self {
        Self {
            hit_points: 60,
            speed_points: 40,
            fast_ms: 300,
            slow_ms: 2000,
            false_press_penalty: 3,
        }
    }
}

/// Speed factor of one hit in per-mille (0..=1000): linear from 1000 at
/// `fast_ms` down to 0 at `slow_ms`.
fn speed_per_mille(reaction_ms: u32, w: &ScoreWeights) -> i64 {
    if reaction_ms <= w.fast_ms {
        return 1000;
    }
    if reaction_ms >= w.slow_ms || w.slow_ms <= w.fast_ms {
        return 0;
    }
    (w.slow_ms - reaction_ms) as i64 * 1000 / (w.slow_ms - w.fast_ms) as i64
}

/// Score 0..=100 of a run.
///
/// ```text
/// per hit      = hit_points + speed_points * speed_factor      (speed_factor 0..1, linear
///                                                               between slow_ms and fast_ms)
/// per miss     = 0
/// score        = mean over `trials` of the per-trial points
///                - false_press_penalty * false_presses,  clamped to 0..=100, rounded
/// ```
/// Returns 0 when `trials == 0`.
pub fn compute_score(
    reactions_ms: &[u32],
    trials: usize,
    false_presses: u32,
    w: &ScoreWeights,
) -> u8 {
    if trials == 0 {
        return 0;
    }
    // Everything in thousandths of a point.
    let mut total: i64 = 0;
    for &rt in reactions_ms {
        total += w.hit_points as i64 * 1000 + w.speed_points as i64 * speed_per_mille(rt, w);
    }
    let mean = total / trials as i64;
    let score_milli = mean - w.false_press_penalty as i64 * false_presses as i64 * 1000;
    if score_milli <= 0 {
        return 0;
    }
    let rounded = (score_milli + 500) / 1000;
    if rounded > 100 { 100 } else { rounded as u8 }
}

/// One rehab run over a caller-supplied order of targets.
#[derive(Debug, Clone, Copy)]
pub struct StepSession {
    cfg: StepsConfig,
    detectors: [PressDetector; N_TARGETS],
    state: State,
    order: [u8; MAX_TRIALS],
    len: usize,
    next: usize,
    stats: StepsStats,
    reactions_ms: [u32; MAX_TRIALS],
}

impl StepSession {
    pub const fn new(cfg: StepsConfig) -> Self {
        Self {
            cfg,
            detectors: [PressDetector::new(cfg.press_threshold, cfg.debounce_samples); N_TARGETS],
            state: State::Idle,
            order: [0; MAX_TRIALS],
            len: 0,
            next: 0,
            stats: StepsStats {
                hits: 0,
                timeouts: 0,
                early_presses: 0,
                wrong_presses: 0,
            },
            reactions_ms: [0; MAX_TRIALS],
        }
    }

    /// Begin a run at `now_ms`. The first target lights up after `gap_ms`.
    /// Statistics are cleared; pad detectors keep their state.
    pub fn start(&mut self, now_ms: u32, order: &[u8]) -> Result<(), StartError> {
        if order.is_empty() {
            return Err(StartError::EmptyOrder);
        }
        if order.len() > MAX_TRIALS {
            return Err(StartError::TooManyTrials);
        }
        if order.iter().any(|&t| t as usize >= N_TARGETS) {
            return Err(StartError::BadTarget);
        }
        self.order[..order.len()].copy_from_slice(order);
        self.len = order.len();
        self.next = 0;
        self.stats = StepsStats::default();
        self.state = State::Gap { since_ms: now_ms };
        Ok(())
    }

    /// Target whose LED ring must be on right now, if any.
    pub const fn lit_target(&self) -> Option<u8> {
        match self.state {
            State::Lit { target, .. } => Some(target),
            _ => None,
        }
    }

    /// All trials resolved.
    pub const fn is_finished(&self) -> bool {
        matches!(self.state, State::Done)
    }

    pub const fn stats(&self) -> StepsStats {
        self.stats
    }

    /// Number of trials of the current run.
    pub const fn trials(&self) -> usize {
        self.len
    }

    /// Trials that ended in a hit or a timeout so far.
    pub const fn resolved(&self) -> u32 {
        self.stats.hits + self.stats.timeouts
    }

    /// Reaction times of the hits so far, in order.
    pub fn reactions_ms(&self) -> &[u32] {
        &self.reactions_ms[..self.stats.hits as usize]
    }

    /// Mean reaction time of the hits (BLE `STEPS_RESULT` `value_a`).
    pub fn mean_reaction_ms(&self) -> Option<u32> {
        let r = self.reactions_ms();
        if r.is_empty() {
            return None;
        }
        let sum: u64 = r.iter().map(|&x| x as u64).sum();
        Some((sum / r.len() as u64) as u32)
    }

    /// Score 0..=100 over the planned trials (BLE `STEPS_RESULT` `value_b`).
    /// `None` until at least one trial is resolved; call after `is_finished()`
    /// for the final score (unresolved trials count as misses).
    pub fn score(&self, w: &ScoreWeights) -> Option<u8> {
        if self.resolved() == 0 {
            return None;
        }
        let false_presses = self.stats.early_presses + self.stats.wrong_presses;
        Some(compute_score(
            self.reactions_ms(),
            self.len,
            false_presses,
            w,
        ))
    }

    /// Feed one set of pad readings taken at `now_ms`. Call at the sampling
    /// rate of the FSR ADC (the detectors count samples, not time).
    pub fn update(&mut self, now_ms: u32, readings: &[u16; N_TARGETS]) -> Option<StepEvent> {
        let mut edges = [false; N_TARGETS];
        for (i, e) in edges.iter_mut().enumerate() {
            *e = self.detectors[i].update(readings[i]);
        }

        match self.state {
            State::Idle | State::Done => None,
            State::Gap { since_ms } => {
                let mut event = None;
                for (i, &e) in edges.iter().enumerate() {
                    if e {
                        self.stats.early_presses += 1;
                        if event.is_none() {
                            event = Some(StepEvent::EarlyPress { target: i as u8 });
                        }
                    }
                }
                if now_ms.wrapping_sub(since_ms) >= self.cfg.gap_ms {
                    let target = self.order[self.next];
                    self.state = State::Lit {
                        target,
                        since_ms: now_ms,
                    };
                    return Some(StepEvent::TargetLit { target });
                }
                event
            }
            State::Lit { target, since_ms } => {
                let elapsed = now_ms.wrapping_sub(since_ms);
                let mut wrong = None;
                for (i, &e) in edges.iter().enumerate() {
                    if e && i != target as usize {
                        self.stats.wrong_presses += 1;
                        if wrong.is_none() {
                            wrong = Some(StepEvent::WrongPress { target: i as u8 });
                        }
                    }
                }
                if elapsed > self.cfg.timeout_ms {
                    self.stats.timeouts += 1;
                    self.finish_trial(now_ms);
                    return Some(StepEvent::Timeout { target });
                }
                if edges[target as usize] {
                    self.reactions_ms[self.stats.hits as usize] = elapsed;
                    self.stats.hits += 1;
                    self.finish_trial(now_ms);
                    return Some(StepEvent::Hit {
                        target,
                        reaction_ms: elapsed,
                    });
                }
                wrong
            }
        }
    }

    fn finish_trial(&mut self, now_ms: u32) {
        self.next += 1;
        self.state = if self.next >= self.len {
            State::Done
        } else {
            State::Gap { since_ms: now_ms }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CFG: StepsConfig = StepsConfig {
        press_threshold: 500,
        debounce_samples: 3,
        timeout_ms: 2000,
        gap_ms: 500,
    };
    const DT: u32 = 10; // sample period in the tests

    /// Test rig: advances time in DT steps and holds a reading per pad.
    struct Rig {
        s: StepSession,
        t: u32,
        pads: [u16; N_TARGETS],
        log: Vec<(u32, StepEvent)>,
    }

    impl Rig {
        fn new(order: &[u8]) -> Self {
            let mut s = StepSession::new(CFG);
            s.start(0, order).unwrap();
            Rig {
                s,
                t: 0,
                pads: [0; N_TARGETS],
                log: Vec::new(),
            }
        }

        /// One sample at the current time, then advance the clock.
        fn step(&mut self) -> Option<StepEvent> {
            let ev = self.s.update(self.t, &self.pads);
            if let Some(e) = ev {
                self.log.push((self.t, e));
            }
            self.t += DT;
            ev
        }

        /// Run until time `until` (exclusive) with the pads as they are.
        fn run_until(&mut self, until: u32) {
            while self.t < until {
                self.step();
            }
        }

        fn press(&mut self, pad: usize) {
            self.pads[pad] = 800;
        }

        fn release(&mut self, pad: usize) {
            self.pads[pad] = 0;
        }

        fn events(&self) -> Vec<StepEvent> {
            self.log.iter().map(|&(_, e)| e).collect()
        }
    }

    // ---- PressDetector ----

    #[test]
    fn detector_needs_consecutive_samples() {
        let mut d = PressDetector::new(500, 3);
        assert!(!d.update(800));
        assert!(!d.update(800));
        assert!(d.update(800)); // third consecutive sample confirms
        assert!(d.is_pressed());
        assert!(!d.update(800)); // held: no second event
    }

    #[test]
    fn detector_bounce_does_not_confirm() {
        let mut d = PressDetector::new(500, 3);
        // 1 1 0 1 1 0 1 0 ...: never 3 in a row
        for r in [800, 800, 0, 800, 800, 0, 800, 0, 800, 0] {
            assert!(!d.update(r));
        }
        assert!(!d.is_pressed());
        // threshold is inclusive
        assert!(!d.update(500));
        assert!(!d.update(500));
        assert!(d.update(500));
    }

    #[test]
    fn detector_release_bounce_does_not_retrigger() {
        let mut d = PressDetector::new(500, 3);
        for _ in 0..3 {
            d.update(800);
        }
        assert!(d.is_pressed());
        // noisy release: dips of 1-2 samples, never 3 below in a row
        for r in [0, 0, 800, 0, 800, 800, 0, 0, 800] {
            assert!(!d.update(r));
        }
        assert!(d.is_pressed());
        // real release: 3 below, then a fresh press is possible again
        for r in [0, 0, 0] {
            assert!(!d.update(r));
        }
        assert!(!d.is_pressed());
        assert!(!d.update(800));
        assert!(!d.update(800));
        assert!(d.update(800));
    }

    #[test]
    fn detector_debounce_zero_is_one() {
        let mut d = PressDetector::new(10, 0);
        assert!(d.update(10));
    }

    // ---- scoring ----

    #[test]
    fn score_formula_hand_computed() {
        let w = ScoreWeights::default(); // 60 + 40, fast 300, slow 2000, penalty 3
        // rt = 1150: speed = (2000-1150)/(2000-300) = 850/1700 = 0.5
        //   points = 60 + 40*0.5 = 80
        assert_eq!(compute_score(&[1150], 1, 0, &w), 80);
        // fast hit: 60 + 40 = 100; slow hit (rt >= 2000): 60
        assert_eq!(compute_score(&[250], 1, 0, &w), 100);
        assert_eq!(compute_score(&[300], 1, 0, &w), 100);
        assert_eq!(compute_score(&[2000], 1, 0, &w), 60);
        // two trials: one hit at 1150 (80), one miss (0) -> mean 40
        assert_eq!(compute_score(&[1150], 2, 0, &w), 40);
        // ... minus 1 false press * 3 -> 37
        assert_eq!(compute_score(&[1150], 2, 1, &w), 37);
        // penalty cannot push below 0
        assert_eq!(compute_score(&[], 2, 50, &w), 0);
        // never above 100
        assert_eq!(compute_score(&[0, 0], 2, 0, &w), 100);
        // no trials
        assert_eq!(compute_score(&[], 0, 0, &w), 0);
    }

    #[test]
    fn score_degenerate_weights_do_not_panic() {
        let w = ScoreWeights {
            hit_points: 100,
            speed_points: 0,
            fast_ms: 500,
            slow_ms: 500,
            false_press_penalty: 0,
        };
        assert_eq!(compute_score(&[100, 900], 2, 0, &w), 100);
    }

    // ---- session ----

    #[test]
    fn start_validates_order() {
        let mut s = StepSession::new(CFG);
        assert_eq!(s.start(0, &[]), Err(StartError::EmptyOrder));
        assert_eq!(s.start(0, &[0, 6]), Err(StartError::BadTarget));
        assert_eq!(
            s.start(0, &[0; MAX_TRIALS + 1]),
            Err(StartError::TooManyTrials)
        );
        assert!(s.start(0, &[0; MAX_TRIALS]).is_ok());
        assert_eq!(s.lit_target(), None);
    }

    #[test]
    fn idle_session_ignores_everything() {
        let mut s = StepSession::new(CFG);
        for t in 0..20 {
            assert_eq!(s.update(t * DT, &[800; N_TARGETS]), None);
        }
        assert!(!s.is_finished());
        assert_eq!(s.score(&ScoreWeights::default()), None);
    }

    #[test]
    fn normal_run() {
        let mut r = Rig::new(&[2, 0]);
        // gap 500 ms with nothing pressed: target 2 lights at t=500
        r.run_until(500);
        assert_eq!(r.s.lit_target(), None);
        r.step();
        assert_eq!(r.s.lit_target(), Some(2));
        assert_eq!(r.log, vec![(500, StepEvent::TargetLit { target: 2 })]);

        // pad 2 held from t=710: samples at 710, 720, 730 -> confirmed at 730
        r.run_until(710);
        r.press(2);
        r.run_until(740);
        // reaction = 730 - 500 = 230 ms
        assert_eq!(
            r.events()[1],
            StepEvent::Hit {
                target: 2,
                reaction_ms: 230
            }
        );
        assert_eq!(r.s.lit_target(), None);

        // release, next target after a 500 ms gap that starts at 730 -> lit at 1230
        r.release(2);
        r.run_until(1230);
        r.step(); // t = 1230
        assert_eq!(r.s.lit_target(), Some(0));
        assert_eq!(r.log[2], (1230, StepEvent::TargetLit { target: 0 }));

        // press pad 0 from t=1500 -> confirmed at 1520, reaction 290
        r.run_until(1500);
        r.press(0);
        r.run_until(1600);
        assert_eq!(
            r.events()[3],
            StepEvent::Hit {
                target: 0,
                reaction_ms: 290
            }
        );
        assert!(r.s.is_finished());
        assert_eq!(r.s.lit_target(), None);

        let st = r.s.stats();
        assert_eq!(
            (st.hits, st.timeouts, st.early_presses, st.wrong_presses),
            (2, 0, 0, 0)
        );
        assert_eq!(r.s.reactions_ms(), &[230, 290]);
        // mean = (230 + 290) / 2 = 260
        assert_eq!(r.s.mean_reaction_ms(), Some(260));
        // both reactions <= fast_ms (300): 2 * 100 / 2 = 100
        assert_eq!(r.s.score(&ScoreWeights::default()), Some(100));
        assert_eq!(r.events().len(), 4);
    }

    #[test]
    fn timeout() {
        let mut r = Rig::new(&[1]);
        r.run_until(500);
        r.step(); // lit at 500
        assert_eq!(r.s.lit_target(), Some(1));
        // elapsed == timeout_ms (2000) at t=2500: still waiting
        r.run_until(2510);
        assert_eq!(r.s.lit_target(), Some(1));
        assert_eq!(r.log.len(), 1);
        // t=2510: elapsed 2010 > 2000 -> timeout
        r.step();
        assert_eq!(r.log[1], (2510, StepEvent::Timeout { target: 1 }));
        assert!(r.s.is_finished());
        let st = r.s.stats();
        assert_eq!((st.hits, st.timeouts), (0, 1));
        assert_eq!(r.s.mean_reaction_ms(), None);
        assert_eq!(r.s.score(&ScoreWeights::default()), Some(0));
    }

    #[test]
    fn press_exactly_at_timeout_is_a_hit() {
        let mut r = Rig::new(&[1]);
        r.run_until(500);
        r.step(); // lit at 500
        // confirm exactly at t=2500 (elapsed 2000): press from 2480
        r.run_until(2480);
        r.press(1);
        r.run_until(2510);
        assert_eq!(
            r.events()[1],
            StepEvent::Hit {
                target: 1,
                reaction_ms: 2000
            }
        );
        // rt >= slow_ms -> only hit_points: 60
        assert_eq!(r.s.score(&ScoreWeights::default()), Some(60));
    }

    #[test]
    fn timeout_then_next_target_continues() {
        let mut r = Rig::new(&[1, 4]);
        r.run_until(2520); // lit at 500, timeout at 2510
        assert_eq!(r.events()[1], StepEvent::Timeout { target: 1 });
        assert!(!r.s.is_finished());
        // next gap starts at 2510, target 4 lit at 3010
        r.run_until(3020);
        assert_eq!(r.log[2], (3010, StepEvent::TargetLit { target: 4 }));
    }

    #[test]
    fn bounce_on_lit_target_is_not_a_hit() {
        let mut r = Rig::new(&[3]);
        r.run_until(500);
        r.step(); // lit
        // spikes of 1-2 samples on pad 3 at various times: no hit
        for _ in 0..5 {
            r.press(3);
            r.step();
            r.step();
            r.release(3);
            r.run_until(r.t + 50);
        }
        assert_eq!(r.s.stats().hits, 0);
        assert_eq!(r.s.lit_target(), Some(3));
        assert_eq!(r.events().len(), 1); // only TargetLit
        // a proper 3-sample press still works afterwards
        r.press(3);
        r.step();
        r.step();
        let t_confirm = r.t;
        r.step();
        match r.log.last().unwrap() {
            &(
                t,
                StepEvent::Hit {
                    target: 3,
                    reaction_ms,
                },
            ) => {
                assert_eq!(t, t_confirm);
                assert_eq!(reaction_ms, t_confirm - 500);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn early_press_during_gap_is_counted_not_a_hit() {
        let mut r = Rig::new(&[3]);
        // press pad 3 at t=100..: confirmed at t=120 (samples 100,110,120)
        r.run_until(100);
        r.press(3);
        r.run_until(130);
        assert_eq!(r.log, vec![(120, StepEvent::EarlyPress { target: 3 })]);
        assert_eq!(r.s.stats().early_presses, 1);
        assert_eq!(r.s.lit_target(), None);
        // keep standing on the pad: it lights at 500 but no new edge -> no hit
        r.run_until(510);
        assert_eq!(r.s.lit_target(), Some(3));
        r.run_until(2600);
        assert_eq!(r.events()[1], StepEvent::TargetLit { target: 3 });
        assert_eq!(r.events()[2], StepEvent::Timeout { target: 3 });
        assert_eq!(r.s.stats().hits, 0);
    }

    #[test]
    fn early_press_then_release_then_real_hit_is_penalised() {
        let mut r = Rig::new(&[3]);
        r.run_until(100);
        r.press(3);
        r.run_until(200);
        r.release(3);
        r.run_until(500);
        r.step(); // lit at 500
        // press from 800 -> confirmed 820 -> reaction 320
        r.run_until(800);
        r.press(3);
        r.run_until(900);
        assert_eq!(
            r.events().last(),
            Some(&StepEvent::Hit {
                target: 3,
                reaction_ms: 320
            })
        );
        let st = r.s.stats();
        assert_eq!((st.hits, st.early_presses), (1, 1));
        // rt 320: speed = (2000-320)/1700 = 1680/1700 = 0.988235 -> 988 per mille
        // points = 60 + 40*0.988 = 99.53 ; minus 1 false press * 3 = 96.53 -> 97
        assert_eq!(r.s.score(&ScoreWeights::default()), Some(97));
    }

    #[test]
    fn wrong_press_while_lit_does_not_end_the_trial() {
        let mut r = Rig::new(&[2]);
        r.run_until(500);
        r.step(); // lit 2 at 500
        // wrong pad 5 pressed from 600 -> confirmed 620
        r.run_until(600);
        r.press(5);
        r.run_until(700);
        assert_eq!(r.events()[1], StepEvent::WrongPress { target: 5 });
        assert_eq!(r.s.lit_target(), Some(2));
        assert_eq!(r.s.stats().wrong_presses, 1);
        // right pad pressed from 900 -> confirmed 920 -> reaction 420
        r.run_until(900);
        r.press(2);
        r.run_until(1000);
        assert_eq!(
            r.events().last(),
            Some(&StepEvent::Hit {
                target: 2,
                reaction_ms: 420
            })
        );
        assert!(r.s.is_finished());
    }

    #[test]
    fn hit_and_wrong_press_same_tick_both_counted() {
        let mut r = Rig::new(&[2]);
        r.run_until(500);
        r.step();
        r.press(2);
        r.press(4);
        r.run_until(560);
        // hit has priority as the event, the wrong press is still counted
        assert!(matches!(r.events()[1], StepEvent::Hit { target: 2, .. }));
        assert_eq!(r.s.stats().wrong_presses, 1);
        assert_eq!(r.s.stats().hits, 1);
    }

    #[test]
    fn updates_after_done_are_ignored() {
        let mut r = Rig::new(&[0]);
        r.run_until(2600); // timeout
        assert!(r.s.is_finished());
        let before = r.s.stats();
        r.press(0);
        r.press(1);
        r.run_until(3000);
        assert_eq!(r.s.stats(), before);
        assert_eq!(r.log.len(), 2);
    }

    #[test]
    fn restart_clears_statistics() {
        let mut r = Rig::new(&[0]);
        r.run_until(2600);
        assert_eq!(r.s.stats().timeouts, 1);
        r.s.start(r.t, &[1, 2]).unwrap();
        assert_eq!(r.s.stats(), StepsStats::default());
        assert!(!r.s.is_finished());
        assert_eq!(r.s.trials(), 2);
    }

    #[test]
    fn works_across_millisecond_counter_wrap() {
        let mut s = StepSession::new(CFG);
        let t0 = u32::MAX - 200;
        s.start(t0, &[4]).unwrap();
        let mut pads = [0u16; N_TARGETS];
        let mut t = t0;
        let mut lit_at = None;
        for _ in 0..80 {
            if let Some(StepEvent::TargetLit { .. }) = s.update(t, &pads) {
                lit_at = Some(t);
            }
            t = t.wrapping_add(DT);
        }
        // lit at the first sample with elapsed >= 500 (wraps past u32::MAX)
        assert_eq!(lit_at, Some(t0.wrapping_add(500)));
        pads[4] = 900;
        let mut hit = None;
        for _ in 0..5 {
            if let Some(StepEvent::Hit { reaction_ms, .. }) = s.update(t, &pads) {
                hit = Some(reaction_ms);
            }
            t = t.wrapping_add(DT);
        }
        // lit at t0+500; t at press start = t0 + 800; confirmed at t0 + 820
        assert_eq!(hit, Some(320));
    }
}
