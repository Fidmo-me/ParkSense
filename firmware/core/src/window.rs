// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-14); the team must review and understand it before use.
//! Sliding-window buffer for IMU samples. Plumbing only: it cuts a sample stream into windows
//! and decides nothing about what a window means (rule A3.3).
//!
//! Window length `LEN` and channel count `CH` are const generics; the step is a runtime value.
//! Semantics match `ml/src/windowing.py`: the first window is ready after `LEN` samples, then a
//! new one every `step` samples, so `n` samples give `(n - LEN) / step + 1` windows when
//! `n >= LEN`, else none. Window `k` covers samples `k*step .. k*step + LEN` (oldest first).
//! A `step` larger than `LEN` is allowed; the samples between windows are skipped.

/// Fixed-capacity ring buffer that reports when a full window is ready.
#[derive(Debug, Clone)]
pub struct Windower<const LEN: usize, const CH: usize> {
    ring: [[f32; CH]; LEN],
    /// Index where the next sample is written (also the index of the oldest sample once full).
    next: usize,
    filled: usize,
    step: usize,
    /// Samples still needed before the next window is ready.
    until_next: usize,
}

impl<const LEN: usize, const CH: usize> Windower<LEN, CH> {
    /// `step` is the distance between window starts in samples. `None` if `step` or `LEN` is 0.
    pub fn new(step: usize) -> Option<Self> {
        if step == 0 || LEN == 0 {
            return None;
        }
        Some(Self {
            ring: [[0.0; CH]; LEN],
            next: 0,
            filled: 0,
            step,
            until_next: LEN,
        })
    }

    /// Add one sample. Returns `true` when a window is ready to be read with `copy_window`.
    pub fn push(&mut self, sample: [f32; CH]) -> bool {
        self.ring[self.next] = sample;
        self.next = (self.next + 1) % LEN;
        if self.filled < LEN {
            self.filled += 1;
        }
        self.until_next -= 1;
        if self.until_next == 0 {
            self.until_next = self.step;
            return true;
        }
        false
    }

    /// Copy the latest `LEN` samples into `out`, oldest first. Call right after `push` returned
    /// `true`; before the buffer is full the unfilled part of `out` is left untouched.
    pub fn copy_window(&self, out: &mut [[f32; CH]; LEN]) {
        if self.filled < LEN {
            return;
        }
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = self.ring[(self.next + i) % LEN];
        }
    }

    /// Forget all samples and start counting from scratch (e.g. after a gap in the stream).
    pub fn reset(&mut self) {
        self.next = 0;
        self.filled = 0;
        self.until_next = LEN;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sample `i` has every channel equal to `i`, so a window shows which samples it holds.
    fn sample(i: usize) -> [f32; 2] {
        [i as f32, i as f32]
    }

    fn first_values<const LEN: usize>(w: &[[f32; 2]; LEN]) -> [f32; LEN] {
        let mut out = [0.0; LEN];
        for (o, s) in out.iter_mut().zip(w.iter()) {
            *o = s[0];
        }
        out
    }

    #[test]
    fn rejects_zero_step() {
        assert!(Windower::<4, 2>::new(0).is_none());
    }

    #[test]
    fn no_window_until_buffer_is_full() {
        let mut w = Windower::<4, 2>::new(2).unwrap();
        assert!(!w.push(sample(0)));
        assert!(!w.push(sample(1)));
        assert!(!w.push(sample(2)));
        assert!(w.push(sample(3)));
    }

    #[test]
    fn first_window_holds_first_samples_oldest_first() {
        let mut w = Windower::<4, 2>::new(2).unwrap();
        for i in 0..3 {
            w.push(sample(i));
        }
        assert!(w.push(sample(3)));
        let mut out = [[0.0; 2]; 4];
        w.copy_window(&mut out);
        assert_eq!(first_values(&out), [0.0, 1.0, 2.0, 3.0]);
    }

    #[test]
    fn next_window_after_step_samples_and_wraps_the_ring() {
        let mut w = Windower::<4, 2>::new(2).unwrap();
        let mut ready = [false; 6];
        for (i, r) in ready.iter_mut().enumerate() {
            *r = w.push(sample(i));
        }
        // Windows end after samples 3 and 5 (indices); the second covers samples 2..6.
        assert_eq!(ready, [false, false, false, true, false, true]);
        let mut out = [[0.0; 2]; 4];
        w.copy_window(&mut out);
        assert_eq!(first_values(&out), [2.0, 3.0, 4.0, 5.0]);
    }

    #[test]
    fn step_larger_than_window_skips_samples_between_windows() {
        let mut w = Windower::<2, 2>::new(5).unwrap();
        let mut starts = [0usize; 3];
        let mut found = 0;
        for i in 0..12 {
            if w.push(sample(i)) {
                let mut out = [[0.0; 2]; 2];
                w.copy_window(&mut out);
                starts[found] = out[0][0] as usize;
                found += 1;
            }
        }
        // Window k starts at k*step: 0, 5, 10.
        assert_eq!(found, 3);
        assert_eq!(starts, [0, 5, 10]);
    }

    #[test]
    fn window_count_matches_the_python_formula() {
        // n_windows = (n - L) // S + 1 for n >= L, else 0 (ml/src/windowing.py).
        for step in 1..=6usize {
            for n in 0..40usize {
                let mut w = Windower::<8, 1>::new(step).unwrap();
                let count = (0..n).filter(|&i| w.push([i as f32])).count();
                let expected = if n >= 8 { (n - 8) / step + 1 } else { 0 };
                assert_eq!(count, expected, "step={step} n={n}");
            }
        }
    }

    #[test]
    fn reset_starts_counting_from_scratch() {
        let mut w = Windower::<4, 2>::new(2).unwrap();
        for i in 0..6 {
            w.push(sample(i));
        }
        w.reset();
        assert!(!w.push(sample(10)));
        assert!(!w.push(sample(11)));
        assert!(!w.push(sample(12)));
        assert!(w.push(sample(13)));
        let mut out = [[0.0; 2]; 4];
        w.copy_window(&mut out);
        assert_eq!(first_values(&out), [10.0, 11.0, 12.0, 13.0]);
    }
}
