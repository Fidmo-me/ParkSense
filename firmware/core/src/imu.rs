// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-15); the team must review and understand it before use.
//! ICM-42688-P raw counts -> project convention (plumbing only, rule A3.3).
//!
//! Project convention (`ml/src/preprocess.py`): channels `ax, ay, az, gx, gy, gz`, accelerometer
//! in g, gyroscope in deg/s, body frame x forward, y left, z up (right-handed). This module only
//! scales and rotates; filtering and anything that decides about falls is the team's work.
//!
//! Scales: 16-bit signed output, `counts per unit = 32768 / full scale`, as in the Linux driver
//! `inv_icm42600` (`docs/research/imu-axes.md` 5.1; the datasheet DS-000347 itself was not
//! opened). E.g. +-16 g -> 2048 counts per g, +-2000 deg/s -> 16.384 counts per deg/s.
//!
//! Mounting: `Mount` maps chip axes to body axes, `body = M * chip`. Its entries are 0 and +-1,
//! one non-zero per row and column, determinant +1 (a rotation, not a mirror). The real matrix
//! is measured on the assembled belt (`docs/research/imu-axes.md` section 7, item 5); until
//! then use `Mount::IDENTITY`. The same matrix applies to accelerometer and gyroscope.

/// Accelerometer full-scale range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccelRange {
    G2,
    G4,
    G8,
    G16,
}

/// Gyroscope full-scale range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GyroRange {
    Dps250,
    Dps500,
    Dps1000,
    Dps2000,
}

impl AccelRange {
    /// Raw counts per 1 g.
    pub const fn counts_per_g(self) -> f32 {
        match self {
            Self::G2 => 32768.0 / 2.0,
            Self::G4 => 32768.0 / 4.0,
            Self::G8 => 32768.0 / 8.0,
            Self::G16 => 32768.0 / 16.0,
        }
    }
}

impl GyroRange {
    /// Raw counts per 1 deg/s.
    pub const fn counts_per_dps(self) -> f32 {
        match self {
            Self::Dps250 => 32768.0 / 250.0,
            Self::Dps500 => 32768.0 / 500.0,
            Self::Dps1000 => 32768.0 / 1000.0,
            Self::Dps2000 => 32768.0 / 2000.0,
        }
    }
}

/// Signed permutation matrix from chip axes to body axes (`body = M * chip`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mount {
    m: [[i8; 3]; 3],
}

impl Mount {
    pub const IDENTITY: Mount = Mount {
        m: [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
    };

    /// `None` unless every row and column has exactly one entry of +-1 (others 0) and the
    /// determinant is +1.
    pub fn new(m: [[i8; 3]; 3]) -> Option<Self> {
        for row in &m {
            if row.iter().any(|v| !matches!(v, -1..=1)) {
                return None;
            }
            if row.iter().filter(|&&v| v != 0).count() != 1 {
                return None;
            }
        }
        // With one +-1 per row, a repeated column makes the determinant 0, so `det == 1`
        // also guarantees one entry per column.
        let e = |i: usize, j: usize| i32::from(m[i][j]);
        let det = e(0, 0) * (e(1, 1) * e(2, 2) - e(1, 2) * e(2, 1))
            - e(0, 1) * (e(1, 0) * e(2, 2) - e(1, 2) * e(2, 0))
            + e(0, 2) * (e(1, 0) * e(2, 1) - e(1, 1) * e(2, 0));
        (det == 1).then_some(Self { m })
    }

    /// Rotate one raw 3-axis reading. `i32` because negating `i16::MIN` does not fit in `i16`.
    pub fn apply(&self, raw: [i16; 3]) -> [i32; 3] {
        let mut out = [0i32; 3];
        for (o, row) in out.iter_mut().zip(&self.m) {
            *o = row
                .iter()
                .zip(raw)
                .map(|(&k, r)| i32::from(k) * i32::from(r))
                .sum();
        }
        out
    }
}

/// How the IMU is configured and mounted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImuConfig {
    pub accel: AccelRange,
    pub gyro: GyroRange,
    pub mount: Mount,
}

impl ImuConfig {
    /// One sample in project order `[ax, ay, az, gx, gy, gz]` (g, deg/s), ready for
    /// `window::Windower<_, 6>`.
    pub fn sample(&self, accel_raw: [i16; 3], gyro_raw: [i16; 3]) -> [f32; 6] {
        let a = self.mount.apply(accel_raw);
        let g = self.mount.apply(gyro_raw);
        let (ka, kg) = (self.accel.counts_per_g(), self.gyro.counts_per_dps());
        [
            a[0] as f32 / ka,
            a[1] as f32 / ka,
            a[2] as f32 / ka,
            g[0] as f32 / kg,
            g[1] as f32 / kg,
            g[2] as f32 / kg,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn counts_per_unit_follow_32768_over_full_scale() {
        assert_eq!(AccelRange::G16.counts_per_g(), 2048.0);
        assert_eq!(AccelRange::G8.counts_per_g(), 4096.0);
        assert_eq!(AccelRange::G4.counts_per_g(), 8192.0);
        assert_eq!(AccelRange::G2.counts_per_g(), 16384.0);
        assert_eq!(GyroRange::Dps2000.counts_per_dps(), 16.384);
        assert_eq!(GyroRange::Dps1000.counts_per_dps(), 32.768);
        assert_eq!(GyroRange::Dps500.counts_per_dps(), 65.536);
        assert_eq!(GyroRange::Dps250.counts_per_dps(), 131.072);
    }

    #[test]
    fn mount_accepts_identity_and_a_quarter_turn() {
        assert_eq!(
            Mount::new([[1, 0, 0], [0, 1, 0], [0, 0, 1]]),
            Some(Mount::IDENTITY)
        );
        // 90 degrees about z: body x = -chip y, body y = chip x
        assert!(Mount::new([[0, -1, 0], [1, 0, 0], [0, 0, 1]]).is_some());
        // upside down about x: y and z flip
        assert!(Mount::new([[1, 0, 0], [0, -1, 0], [0, 0, -1]]).is_some());
    }

    #[test]
    fn mount_rejects_mirrors_and_non_permutations() {
        assert!(Mount::new([[-1, 0, 0], [0, 1, 0], [0, 0, 1]]).is_none()); // det -1
        assert!(Mount::new([[0, 1, 0], [1, 0, 0], [0, 0, 1]]).is_none()); // swap: det -1
        assert!(Mount::new([[1, 1, 0], [0, 1, 0], [0, 0, 1]]).is_none()); // two in a row
        assert!(Mount::new([[1, 0, 0], [1, 0, 0], [0, 0, 1]]).is_none()); // column twice
        assert!(Mount::new([[2, 0, 0], [0, 1, 0], [0, 0, 1]]).is_none()); // not +-1
        assert!(Mount::new([[0, 0, 0], [0, 1, 0], [0, 0, 1]]).is_none()); // empty row
    }

    #[test]
    fn mount_rotates_and_survives_the_most_negative_reading() {
        let m = Mount::new([[0, -1, 0], [1, 0, 0], [0, 0, 1]]).unwrap();
        assert_eq!(m.apply([10, 20, 30]), [-20, 10, 30]);
        assert_eq!(m.apply([0, i16::MIN, 0]), [32768, 0, 0]);
    }

    #[test]
    fn flat_chip_reads_one_g_up_and_gyro_scales() {
        let cfg = ImuConfig {
            accel: AccelRange::G16,
            gyro: GyroRange::Dps2000,
            mount: Mount::IDENTITY,
        };
        let s = cfg.sample([0, 0, 2048], [16384, -1638, 0]);
        assert!(close(s[2], 1.0));
        assert!(close(s[3], 1000.0));
        assert!(close(s[4], -99.9756)); // -1638 / 16.384
        assert_eq!((s[0], s[1], s[5]), (0.0, 0.0, 0.0));
    }

    #[test]
    fn the_same_mount_rotates_accelerometer_and_gyroscope() {
        let cfg = ImuConfig {
            accel: AccelRange::G8,
            gyro: GyroRange::Dps500,
            mount: Mount::new([[0, -1, 0], [1, 0, 0], [0, 0, 1]]).unwrap(),
        };
        // chip x reads +1 g and +10 deg/s; after the quarter turn that is body y
        let s = cfg.sample([4096, 0, 0], [655, 0, 0]);
        assert!(close(s[0], 0.0) && close(s[1], 1.0) && close(s[2], 0.0));
        assert!(close(s[3], 0.0) && close(s[4], 655.0 / 65.536) && close(s[5], 0.0));
    }
}
