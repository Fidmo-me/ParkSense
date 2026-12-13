// AI-DRAFT: written by an AI assistant; the team must review and understand it before use.
//! Balance measurement from the four load cells of the rehab station.
//!
//! Pipeline: four forces -> centre of pressure (CoP) per sample ->
//! streaming metrics over a window (path length, RMS distance from the mean
//! CoP, mean sway velocity, 95% sway ellipse area).
//!
//! Design notes:
//! * Fixed memory: `BalanceAccumulator` keeps only running sums (Welford's
//!   online algorithm for mean / variance / covariance); no buffers, no alloc.
//! * `no_std` has no libm, so the only root needed (`sqrt`) is a small Newton
//!   iteration (`sqrt`).
//! * Everything is `f64`. On an ESP32-S3 `f64` is software-emulated, which is
//!   fine at HX711 rates (10..80 Hz); switch to `f32` only if profiling says so.
//! * Units: coordinates in millimetres, forces in any consistent unit (CoP is
//!   a ratio, so grams, newtons or raw calibrated counts all give the same CoP;
//!   only `min_total_load` must use the same unit).
//! * Population statistics (divide by n), not sample statistics (n - 1).

/// Chi-square 0.95 quantile for 2 degrees of freedom: `-2 * ln(0.05)`.
/// For a bivariate normal cloud the ellipse `d^2 <= 5.991` holds ~95% of points.
pub const CHI2_95_2DOF: f64 = 5.991_464_547_107_982;
const PI: f64 = core::f64::consts::PI;

/// Square root by Newton's method (no libm in `no_std`).
///
/// Returns 0.0 for `x <= 0.0` or NaN, and `x` itself for +infinity.
pub fn sqrt(x: f64) -> f64 {
    if x.is_nan() || x <= 0.0 {
        return 0.0;
    }
    if x == f64::INFINITY {
        return x;
    }
    // Bit-trick initial guess: halve the exponent. Within a few percent of
    // the true root for normal numbers, so 6 Newton steps reach full precision.
    let mut g = f64::from_bits((x.to_bits() >> 1) + 0x1FF8_0000_0000_0000);
    for _ in 0..6 {
        g = 0.5 * (g + x / g);
    }
    g
}

/// Positions of the four load cells in millimetres, in the plate coordinate
/// system (origin and axes are the caller's choice).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlateGeometry {
    /// `(x, y)` of cell 0..3 in mm.
    pub cells_mm: [(f64, f64); 4],
}

impl PlateGeometry {
    /// Rectangular plate centred on the origin, cells at the corners:
    /// cell 0 = (-w/2, -d/2), 1 = (+w/2, -d/2), 2 = (+w/2, +d/2), 3 = (-w/2, +d/2).
    pub const fn rectangle(width_mm: f64, depth_mm: f64) -> Self {
        let hx = width_mm / 2.0;
        let hy = depth_mm / 2.0;
        Self {
            cells_mm: [(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)],
        }
    }
}

/// Centre of pressure in millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cop {
    pub x_mm: f64,
    pub y_mm: f64,
}

/// Why a sample or a metrics request was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BalanceError {
    /// Total load is zero, negative or not above `min_total_load`
    /// (nobody on the plate, or a sensor glitch).
    NoLoad,
    /// A force, coordinate or timestamp was NaN or infinite.
    NonFinite,
    /// Timestamp is earlier than the previous accepted sample.
    TimeWentBackwards,
    /// Fewer than 2 accepted samples, or zero elapsed time.
    TooFewSamples,
}

/// CoP from four forces.
///
/// `cop_x = sum(F_i * x_i) / sum(F_i)`, same for y. Individual forces may be
/// slightly negative (zero offset noise); the CoP is then allowed to fall a
/// little outside the plate. Returns `NoLoad` unless the total is strictly
/// greater than `min_total_load` (and greater than 0).
pub fn centre_of_pressure(
    geometry: &PlateGeometry,
    forces: [f64; 4],
    min_total_load: f64,
) -> Result<Cop, BalanceError> {
    let mut total = 0.0;
    let mut sx = 0.0;
    let mut sy = 0.0;
    for (f, (x, y)) in forces.iter().zip(geometry.cells_mm.iter()) {
        if !f.is_finite() {
            return Err(BalanceError::NonFinite);
        }
        total += f;
        sx += f * x;
        sy += f * y;
    }
    // A NaN or negative threshold behaves like 0.
    let floor = if min_total_load > 0.0 {
        min_total_load
    } else {
        0.0
    };
    if total.is_nan() || total <= floor {
        return Err(BalanceError::NoLoad);
    }
    let cop = Cop {
        x_mm: sx / total,
        y_mm: sy / total,
    };
    if !cop.x_mm.is_finite() || !cop.y_mm.is_finite() {
        return Err(BalanceError::NonFinite);
    }
    Ok(cop)
}

/// Metrics over the accepted samples of one window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BalanceMetrics {
    /// Number of accepted samples.
    pub samples: u32,
    /// Elapsed time between first and last accepted sample, ms.
    pub duration_ms: u32,
    /// Mean CoP position, mm.
    pub mean: Cop,
    /// Sum of distances between consecutive CoP points, mm.
    pub path_length_mm: f64,
    /// RMS distance of the CoP from the mean CoP, mm
    /// (`sqrt(var_x + var_y)`).
    pub rms_mm: f64,
    /// `path_length / duration`, mm/s.
    pub mean_velocity_mm_s: f64,
    /// Area of the 95% prediction ellipse, mm^2:
    /// `pi * 5.991 * sqrt(var_x * var_y - cov_xy^2)`.
    pub area95_mm2: f64,
}

impl BalanceMetrics {
    /// RMS sway in micrometres for the BLE `BALANCE_RESULT` packet
    /// (`value_a`), rounded, saturating at `u32::MAX`.
    pub fn sway_rms_um(&self) -> u32 {
        let um = self.rms_mm * 1000.0 + 0.5;
        if um >= u32::MAX as f64 {
            u32::MAX
        } else {
            um as u32
        }
    }
}

/// Streaming accumulator: feed one sample at a time, read the metrics at the
/// end of the window.
#[derive(Debug, Clone, Copy)]
pub struct BalanceAccumulator {
    geometry: PlateGeometry,
    min_total_load: f64,
    n: u32,
    first_t_ms: u32,
    last_t_ms: u32,
    last: Cop,
    mean_x: f64,
    mean_y: f64,
    m2_x: f64,
    m2_y: f64,
    c_xy: f64,
    path_mm: f64,
}

impl BalanceAccumulator {
    pub const fn new(geometry: PlateGeometry, min_total_load: f64) -> Self {
        Self {
            geometry,
            min_total_load,
            n: 0,
            first_t_ms: 0,
            last_t_ms: 0,
            last: Cop {
                x_mm: 0.0,
                y_mm: 0.0,
            },
            mean_x: 0.0,
            mean_y: 0.0,
            m2_x: 0.0,
            m2_y: 0.0,
            c_xy: 0.0,
            path_mm: 0.0,
        }
    }

    /// Start a new window (geometry and threshold are kept).
    pub fn reset(&mut self) {
        *self = Self::new(self.geometry, self.min_total_load);
    }

    /// Number of accepted samples so far.
    pub const fn samples(&self) -> u32 {
        self.n
    }

    /// Feed one sample taken at `t_ms` (monotonic milliseconds).
    ///
    /// On error the sample is ignored and the accumulator is unchanged, so
    /// the caller may simply count rejected samples and continue.
    pub fn push(&mut self, t_ms: u32, forces: [f64; 4]) -> Result<Cop, BalanceError> {
        let cop = centre_of_pressure(&self.geometry, forces, self.min_total_load)?;
        if self.n > 0 && t_ms < self.last_t_ms {
            return Err(BalanceError::TimeWentBackwards);
        }

        if self.n == 0 {
            self.first_t_ms = t_ms;
        } else {
            let dx = cop.x_mm - self.last.x_mm;
            let dy = cop.y_mm - self.last.y_mm;
            self.path_mm += sqrt(dx * dx + dy * dy);
        }
        self.n += 1;

        // Welford update for means, M2 and the cross term.
        let n = self.n as f64;
        let dx = cop.x_mm - self.mean_x;
        let dy = cop.y_mm - self.mean_y;
        self.mean_x += dx / n;
        self.mean_y += dy / n;
        self.m2_x += dx * (cop.x_mm - self.mean_x);
        self.m2_y += dy * (cop.y_mm - self.mean_y);
        self.c_xy += dx * (cop.y_mm - self.mean_y);

        self.last = cop;
        self.last_t_ms = t_ms;
        Ok(cop)
    }

    /// Metrics of the window so far. Needs at least 2 accepted samples and
    /// non-zero elapsed time.
    pub fn metrics(&self) -> Result<BalanceMetrics, BalanceError> {
        let duration_ms = self.last_t_ms.wrapping_sub(self.first_t_ms);
        if self.n < 2 || duration_ms == 0 {
            return Err(BalanceError::TooFewSamples);
        }
        let n = self.n as f64;
        let var_x = self.m2_x / n;
        let var_y = self.m2_y / n;
        let cov = self.c_xy / n;
        // Rounding can push the determinant a hair below zero.
        let det = var_x * var_y - cov * cov;
        let det = if det > 0.0 { det } else { 0.0 };
        Ok(BalanceMetrics {
            samples: self.n,
            duration_ms,
            mean: Cop {
                x_mm: self.mean_x,
                y_mm: self.mean_y,
            },
            path_length_mm: self.path_mm,
            rms_mm: sqrt(var_x + var_y),
            mean_velocity_mm_s: self.path_mm / (duration_ms as f64 / 1000.0),
            area95_mm2: PI * CHI2_95_2DOF * sqrt(det),
        })
    }
}

/// PLACEHOLDER mapping from RMS sway to a 0..100 score for the BLE packet
/// (`value_b`). Linear: `rms <= good_mm` -> 100, `rms >= bad_mm` -> 0.
/// The two limits are NOT clinical values; the team must choose them.
pub fn placeholder_score(rms_mm: f64, good_mm: f64, bad_mm: f64) -> u8 {
    if rms_mm.is_nan() || good_mm.is_nan() || bad_mm.is_nan() || bad_mm <= good_mm {
        return 0;
    }
    if rms_mm <= good_mm {
        return 100;
    }
    if rms_mm >= bad_mm {
        return 0;
    }
    let frac = (bad_mm - rms_mm) / (bad_mm - good_mm);
    (frac * 100.0 + 0.5) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f64 = 1e-9;

    fn close(a: f64, b: f64, eps: f64) {
        assert!((a - b).abs() <= eps, "{a} vs {b} (eps {eps})");
    }

    /// 400 mm x 200 mm example plate. NOT the real station size.
    fn plate() -> PlateGeometry {
        PlateGeometry::rectangle(400.0, 200.0)
    }

    #[test]
    fn sqrt_matches_std() {
        for x in [
            0.0f64, 1.0, 2.0, 600.0, 80640.0, 1e-12, 1e-300, 1e300, 123456.789,
        ] {
            let want = x.sqrt();
            let got = sqrt(x);
            assert!(
                (got - want).abs() <= want * 1e-14,
                "sqrt({x}): {got} vs {want}"
            );
        }
        assert_eq!(sqrt(-4.0), 0.0);
        assert_eq!(sqrt(f64::NAN), 0.0);
        assert_eq!(sqrt(f64::INFINITY), f64::INFINITY);
    }

    #[test]
    fn rectangle_corners() {
        let g = plate();
        assert_eq!(g.cells_mm[0], (-200.0, -100.0));
        assert_eq!(g.cells_mm[1], (200.0, -100.0));
        assert_eq!(g.cells_mm[2], (200.0, 100.0));
        assert_eq!(g.cells_mm[3], (-200.0, 100.0));
    }

    #[test]
    fn cop_equal_load_is_centre() {
        // Equal forces: sum(F x) = 10*(-200+200+200-200) = 0, same for y.
        let c = centre_of_pressure(&plate(), [10.0; 4], 1.0).unwrap();
        close(c.x_mm, 0.0, EPS);
        close(c.y_mm, 0.0, EPS);
    }

    #[test]
    fn cop_single_cell_is_that_corner() {
        let c = centre_of_pressure(&plate(), [0.0, 50.0, 0.0, 0.0], 1.0).unwrap();
        close(c.x_mm, 200.0, EPS);
        close(c.y_mm, -100.0, EPS);
    }

    #[test]
    fn cop_unequal_load() {
        // F = [30,10,10,10], total 60.
        // x = (30*-200 + 10*200 + 10*200 + 10*-200) / 60
        //   = (-6000 + 2000 + 2000 - 2000) / 60 = -4000/60 = -66.6667
        // y = (30*-100 + 10*-100 + 10*100 + 10*100) / 60
        //   = (-3000 - 1000 + 1000 + 1000) / 60 = -2000/60 = -33.3333
        let c = centre_of_pressure(&plate(), [30.0, 10.0, 10.0, 10.0], 1.0).unwrap();
        close(c.x_mm, -4000.0 / 60.0, 1e-9);
        close(c.y_mm, -2000.0 / 60.0, 1e-9);
    }

    #[test]
    fn cop_is_scale_invariant() {
        let a = centre_of_pressure(&plate(), [30.0, 10.0, 10.0, 10.0], 1.0).unwrap();
        let b = centre_of_pressure(&plate(), [300.0, 100.0, 100.0, 100.0], 1.0).unwrap();
        close(a.x_mm, b.x_mm, EPS);
        close(a.y_mm, b.y_mm, EPS);
    }

    #[test]
    fn cop_rejects_no_load() {
        let g = plate();
        assert_eq!(
            centre_of_pressure(&g, [0.0; 4], 0.0),
            Err(BalanceError::NoLoad)
        );
        assert_eq!(
            centre_of_pressure(&g, [-1.0, -2.0, 0.0, 0.5], 0.0),
            Err(BalanceError::NoLoad)
        );
        // total = 4 is not above the threshold 5
        assert_eq!(
            centre_of_pressure(&g, [1.0; 4], 5.0),
            Err(BalanceError::NoLoad)
        );
        // total exactly equal to the threshold is rejected too (strict >)
        assert_eq!(
            centre_of_pressure(&g, [1.0; 4], 4.0),
            Err(BalanceError::NoLoad)
        );
        // negative threshold behaves like 0
        assert_eq!(
            centre_of_pressure(&g, [0.0; 4], -3.0),
            Err(BalanceError::NoLoad)
        );
    }

    #[test]
    fn cop_rejects_non_finite() {
        let g = plate();
        assert_eq!(
            centre_of_pressure(&g, [f64::NAN, 1.0, 1.0, 1.0], 0.0),
            Err(BalanceError::NonFinite)
        );
        assert_eq!(
            centre_of_pressure(&g, [f64::INFINITY, 1.0, 1.0, 1.0], 0.0),
            Err(BalanceError::NonFinite)
        );
    }

    #[test]
    fn cop_allows_small_negative_cell() {
        // F = [-1,11,10,0], total 20; x = (200 + 2200 + 2000 + 0)/20 = 220,
        // slightly outside the plate half-width 200: allowed, not an error.
        let c = centre_of_pressure(&plate(), [-1.0, 11.0, 10.0, 0.0], 1.0).unwrap();
        close(c.x_mm, 220.0, EPS);
    }

    // Forces (total 100) giving the CoP points used below on the 400x200 plate:
    //   x = 2*(-a+b+c-d),  y = (-a-b+c+d)   for a+b+c+d = 100
    //   P0 = (0, 0)    <- [25,25,25,25]
    //   P1 = (40, 0)   <- [20,30,30,20]: x=2*(-20+30+30-20)=40, y=-20-30+30+20=0
    //   P2 = (40, 30)  <- [15,20,40,25]: x=2*(-15+20+40-25)=40, y=-15-20+40+25=30
    //   P3 = (0, 30)   <- [20,15,35,30]: x=2*(-20+15+35-30)=0,  y=-20-15+35+30=30
    const F0: [f64; 4] = [25.0, 25.0, 25.0, 25.0];
    const F1: [f64; 4] = [20.0, 30.0, 30.0, 20.0];
    const F2: [f64; 4] = [15.0, 20.0, 40.0, 25.0];
    const F3: [f64; 4] = [20.0, 15.0, 35.0, 30.0];

    #[test]
    fn test_points_are_as_documented() {
        let g = plate();
        for (f, x, y) in [
            (F0, 0.0, 0.0),
            (F1, 40.0, 0.0),
            (F2, 40.0, 30.0),
            (F3, 0.0, 30.0),
        ] {
            let c = centre_of_pressure(&g, f, 1.0).unwrap();
            close(c.x_mm, x, EPS);
            close(c.y_mm, y, EPS);
        }
    }

    fn square_walk() -> BalanceAccumulator {
        let mut acc = BalanceAccumulator::new(plate(), 1.0);
        // Samples every 100 ms: P0 P1 P2 P3 P0
        for (i, f) in [F0, F1, F2, F3, F0].iter().enumerate() {
            acc.push(1000 + 100 * i as u32, *f).unwrap();
        }
        acc
    }

    #[test]
    fn metrics_square_walk() {
        let m = square_walk().metrics().unwrap();
        assert_eq!(m.samples, 5);
        // duration = 1400 - 1000 = 400 ms
        assert_eq!(m.duration_ms, 400);
        // mean x = (0+40+40+0+0)/5 = 16, mean y = (0+0+30+30+0)/5 = 12
        close(m.mean.x_mm, 16.0, 1e-9);
        close(m.mean.y_mm, 12.0, 1e-9);
        // path = 40 + 30 + 40 + 30 = 140 mm
        close(m.path_length_mm, 140.0, 1e-9);
        // dx = [-16,24,24,-16,-16] -> sum sq = 256+576+576+256+256 = 1920 -> var_x = 384
        // dy = [-12,-12,18,18,-12] -> sum sq = 144+144+324+324+144 = 1080 -> var_y = 216
        // rms = sqrt(384 + 216) = sqrt(600) = 24.494897...
        close(m.rms_mm, 600f64.sqrt(), 1e-9);
        // velocity = 140 mm / 0.4 s = 350 mm/s
        close(m.mean_velocity_mm_s, 350.0, 1e-9);
        // cross sum = 192 - 288 + 432 - 288 + 192 = 240 -> cov = 48
        // det = 384*216 - 48^2 = 82944 - 2304 = 80640
        // area = pi * 5.99146 * sqrt(80640) = 18.8227 * 283.9718 = 5345.13 mm^2
        close(m.area95_mm2, 5_345.128_201_19, 1e-3);
        // sway_rms_um = round(24.494897 * 1000) = 24495
        assert_eq!(m.sway_rms_um(), 24_495);
    }

    #[test]
    fn metrics_stationary_is_zero() {
        let mut acc = BalanceAccumulator::new(plate(), 1.0);
        for i in 0..10u32 {
            acc.push(i * 20, F1).unwrap();
        }
        let m = acc.metrics().unwrap();
        close(m.path_length_mm, 0.0, EPS);
        close(m.rms_mm, 0.0, 1e-9);
        close(m.mean_velocity_mm_s, 0.0, EPS);
        close(m.area95_mm2, 0.0, 1e-6);
        close(m.mean.x_mm, 40.0, 1e-9);
        assert_eq!(m.sway_rms_um(), 0);
    }

    #[test]
    fn metrics_line_has_zero_area() {
        // Points on a line y = 0: P0, P1, P0, P1 -> var_y = 0, area 0.
        let mut acc = BalanceAccumulator::new(plate(), 1.0);
        for (i, f) in [F0, F1, F0, F1].iter().enumerate() {
            acc.push(i as u32 * 10, *f).unwrap();
        }
        let m = acc.metrics().unwrap();
        // x in {0,40,0,40}: mean 20, var_x = 400 -> rms = 20; path = 3*40 = 120
        close(m.rms_mm, 20.0, 1e-9);
        close(m.path_length_mm, 120.0, 1e-9);
        close(m.area95_mm2, 0.0, 1e-6);
        // 120 mm over 30 ms = 4000 mm/s
        close(m.mean_velocity_mm_s, 4000.0, 1e-6);
    }

    #[test]
    fn rejected_samples_do_not_change_state() {
        let mut acc = BalanceAccumulator::new(plate(), 1.0);
        acc.push(0, F0).unwrap();
        assert_eq!(acc.push(10, [0.0; 4]), Err(BalanceError::NoLoad));
        assert_eq!(
            acc.push(10, [f64::NAN, 1.0, 1.0, 1.0]),
            Err(BalanceError::NonFinite)
        );
        assert_eq!(acc.samples(), 1);
        acc.push(100, F1).unwrap();
        let m = acc.metrics().unwrap();
        assert_eq!(m.samples, 2);
        // only the accepted pair counts: path P0->P1 = 40 mm, duration 100 ms
        close(m.path_length_mm, 40.0, 1e-9);
        assert_eq!(m.duration_ms, 100);
        close(m.mean_velocity_mm_s, 400.0, 1e-9);
    }

    #[test]
    fn time_going_backwards_is_rejected() {
        let mut acc = BalanceAccumulator::new(plate(), 1.0);
        acc.push(500, F0).unwrap();
        assert_eq!(acc.push(499, F1), Err(BalanceError::TimeWentBackwards));
        assert_eq!(acc.samples(), 1);
    }

    #[test]
    fn too_few_samples() {
        let mut acc = BalanceAccumulator::new(plate(), 1.0);
        assert_eq!(acc.metrics(), Err(BalanceError::TooFewSamples));
        acc.push(0, F0).unwrap();
        assert_eq!(acc.metrics(), Err(BalanceError::TooFewSamples));
        // second sample with the same timestamp: zero duration
        acc.push(0, F1).unwrap();
        assert_eq!(acc.metrics(), Err(BalanceError::TooFewSamples));
        acc.push(10, F0).unwrap();
        assert!(acc.metrics().is_ok());
    }

    #[test]
    fn reset_starts_a_new_window() {
        let mut acc = square_walk();
        acc.reset();
        assert_eq!(acc.samples(), 0);
        assert_eq!(acc.metrics(), Err(BalanceError::TooFewSamples));
        acc.push(5, F0).unwrap();
        acc.push(15, F1).unwrap();
        let m = acc.metrics().unwrap();
        close(m.path_length_mm, 40.0, 1e-9);
    }

    #[test]
    fn timestamps_may_start_anywhere() {
        let mut acc = BalanceAccumulator::new(plate(), 1.0);
        acc.push(u32::MAX - 1000, F0).unwrap();
        acc.push(u32::MAX - 500, F1).unwrap();
        assert_eq!(acc.metrics().unwrap().duration_ms, 500);
    }

    #[test]
    fn placeholder_score_is_linear_and_clamped() {
        // good = 5, bad = 25: rms 15 is halfway -> 50
        assert_eq!(placeholder_score(5.0, 5.0, 25.0), 100);
        assert_eq!(placeholder_score(0.0, 5.0, 25.0), 100);
        assert_eq!(placeholder_score(15.0, 5.0, 25.0), 50);
        assert_eq!(placeholder_score(25.0, 5.0, 25.0), 0);
        assert_eq!(placeholder_score(40.0, 5.0, 25.0), 0);
        // frac = (25-10)/20 = 0.75 -> 75
        assert_eq!(placeholder_score(10.0, 5.0, 25.0), 75);
        // invalid limits / NaN -> 0
        assert_eq!(placeholder_score(10.0, 25.0, 5.0), 0);
        assert_eq!(placeholder_score(f64::NAN, 5.0, 25.0), 0);
    }
}
