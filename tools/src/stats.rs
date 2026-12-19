// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-20); the team must review it.
//! Small-sample statistics for the test reports (docs/test-protocols/README.md): the exact
//! two-sided Clopper-Pearson interval for a proportion, exact Poisson bounds for an event rate
//! and simple order statistics.

/// `P(X <= k)` for `X ~ Binomial(n, p)`, summed in log space (fine for the n of our tests).
fn binom_cdf(k: u32, n: u32, p: f64) -> f64 {
    if p <= 0.0 {
        return 1.0;
    }
    if p >= 1.0 {
        return if k >= n { 1.0 } else { 0.0 };
    }
    let (lp, lq) = (p.ln(), (1.0 - p).ln());
    let mut ln_choose = 0.0; // ln C(n, 0)
    let mut sum = 0.0;
    for i in 0..=k.min(n) {
        if i > 0 {
            ln_choose += f64::from(n - i + 1).ln() - f64::from(i).ln();
        }
        sum += (ln_choose + f64::from(i) * lp + f64::from(n - i) * lq).exp();
    }
    sum.min(1.0)
}

/// Root of a decreasing function `f` on [0, top] by bisection.
fn bisect_decreasing(f: impl Fn(f64) -> f64, target: f64, top: f64) -> f64 {
    debug_assert!(f(top) <= target, "root above the search range");
    let (mut lo, mut hi) = (0.0_f64, top);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if f(mid) > target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Exact two-sided Clopper-Pearson interval (confidence `1 - alpha`) for `k` successes in `n`
/// trials. `None` for `n == 0` or `k > n`.
pub fn clopper_pearson(k: u32, n: u32, alpha: f64) -> Option<(f64, f64)> {
    if n == 0 || k > n {
        return None;
    }
    let half = alpha / 2.0;
    // Lower: P(X >= k | p) = half, i.e. 1 - cdf(k - 1) = half; cdf(k - 1) decreases in p.
    let lower = if k == 0 {
        0.0
    } else {
        bisect_decreasing(|p| binom_cdf(k - 1, n, p), 1.0 - half, 1.0)
    };
    // Upper: P(X <= k | p) = half.
    let upper = if k == n {
        1.0
    } else {
        bisect_decreasing(|p| binom_cdf(k, n, p), half, 1.0)
    };
    Some((lower, upper))
}

/// `P(X <= k)` for `X ~ Poisson(mean)`, summed in log space.
fn poisson_cdf(k: u32, mean: f64) -> f64 {
    if mean <= 0.0 {
        return 1.0;
    }
    let (mut sum, mut ln_fact) = (0.0, 0.0);
    for i in 0..=k {
        if i > 0 {
            ln_fact += f64::from(i).ln();
        }
        sum += (f64::from(i) * mean.ln() - mean - ln_fact).exp();
    }
    sum.min(1.0)
}

/// Search range for a Poisson mean given `k` events: far above any bound we need.
fn poisson_top(k: u32) -> f64 {
    2.0 * f64::from(k) + 50.0
}

/// Exact two-sided interval (Garwood, confidence `1 - alpha`) for the mean number of events
/// of a Poisson process when `k` events were seen. Divide by the observed time for a rate.
pub fn poisson_interval(k: u32, alpha: f64) -> (f64, f64) {
    let half = alpha / 2.0;
    let top = poisson_top(k);
    let lower = if k == 0 {
        0.0
    } else {
        bisect_decreasing(|m| poisson_cdf(k - 1, m), 1.0 - half, top)
    };
    (lower, bisect_decreasing(|m| poisson_cdf(k, m), half, top))
}

/// Exact one-sided upper bound (confidence `1 - alpha`) for the Poisson mean; for `k == 0`
/// and alpha 0.05 it is `-ln 0.05 = 3.0`, the "rule of three".
pub fn poisson_upper(k: u32, alpha: f64) -> f64 {
    bisect_decreasing(|m| poisson_cdf(k, m), alpha, poisson_top(k))
}

/// Median of the values (mean of the two middle ones for an even count); `None` if empty.
pub fn median(values: &[f64]) -> Option<f64> {
    quantile(values, 0.5)
}

/// Quantile with linear interpolation between order statistics (type 7, the numpy and
/// spreadsheet default); `None` if empty.
pub fn quantile(values: &[f64], q: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let pos = q.clamp(0.0, 1.0) * (v.len() - 1) as f64;
    let (i, frac) = (pos.floor() as usize, pos.fract());
    Some(match v.get(i + 1) {
        Some(next) => v[i] + frac * (next - v[i]),
        None => v[i],
    })
}

/// Hits out of a number of trials, printed with the exact 95 % interval.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Count {
    pub hit: u32,
    pub total: u32,
}

impl Count {
    pub fn add(&mut self, hit: bool) {
        self.total += 1;
        self.hit += u32::from(hit);
    }

    pub fn line(&self) -> String {
        match clopper_pearson(self.hit, self.total, 0.05) {
            None => "no rows".to_string(),
            Some((lo, hi)) => format!(
                "{} of {} = {:.1} %, 95 % CI {:.1} ... {:.1} %",
                self.hit,
                self.total,
                100.0 * f64::from(self.hit) / f64::from(self.total),
                100.0 * lo,
                100.0 * hi
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pct(x: f64) -> f64 {
        (x * 1000.0).round() / 10.0
    }

    /// The table in docs/test-protocols/README.md (computed there with a separate script).
    #[test]
    fn matches_the_protocol_table() {
        let cases = [
            (43, 50, 73.3, 94.2),
            (45, 50, 78.2, 96.7),
            (2, 50, 0.5, 13.7),
            (0, 50, 0.0, 7.1),
        ];
        for (k, n, lo, hi) in cases {
            let (l, u) = clopper_pearson(k, n, 0.05).unwrap();
            assert_eq!((pct(l), pct(u)), (lo, hi), "{k}/{n}");
        }
    }

    #[test]
    fn edge_cases() {
        assert_eq!(clopper_pearson(0, 0, 0.05), None);
        assert_eq!(clopper_pearson(3, 2, 0.05), None);
        let (l, u) = clopper_pearson(10, 10, 0.05).unwrap();
        assert_eq!(u, 1.0);
        // (alpha/2)^(1/n) for k == n.
        assert!((l - 0.025_f64.powf(0.1)).abs() < 1e-9, "{l}");
        let (l, u) = clopper_pearson(1, 1, 0.05).unwrap();
        assert!((l - 0.025).abs() < 1e-9 && u == 1.0);
    }

    #[test]
    fn quantiles() {
        assert_eq!(median(&[]), None);
        assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), Some(2.5));
        assert_eq!(quantile(&[1.0, 2.0, 3.0, 4.0, 5.0], 0.95), Some(4.8));
        assert_eq!(quantile(&[7.0], 0.95), Some(7.0));
    }

    #[test]
    fn poisson_bounds_match_scipy_chi2() {
        // scipy.stats.chi2: lower ppf(a/2, 2k)/2, upper ppf(1-a/2, 2k+2)/2, one-sided ppf(1-a, 2k+2)/2
        let cases = [
            (0, 0.0, 3.688879, 2.995732),
            (1, 0.025318, 5.571643, 4.743865),
            (2, 0.242209, 7.224688, 6.295794),
            (3, 0.618672, 8.767273, 7.753657),
            (10, 4.795389, 18.390356, 16.962219),
            (50, 37.110964, 65.918767, 63.287074),
            (200, 173.240883, 229.721982, 224.874351),
        ];
        for (k, lo, hi, up) in cases {
            let (l, h) = poisson_interval(k, 0.05);
            assert!((l - lo).abs() < 1e-5, "k={k} lower {l}");
            assert!((h - hi).abs() < 1e-5, "k={k} upper {h}");
            let u = poisson_upper(k, 0.05);
            assert!((u - up).abs() < 1e-5, "k={k} one-sided {u}");
        }
    }

    #[test]
    fn clopper_pearson_stays_exact_for_large_n() {
        // scipy.stats.beta.ppf(.025, 500, 501), beta.ppf(.975, 501, 500)
        let (lo, hi) = clopper_pearson(500, 1000, 0.05).unwrap();
        assert!((lo - 0.468549173).abs() < 1e-8, "{lo}");
        assert!((hi - 0.531450827).abs() < 1e-8, "{hi}");
    }
}
