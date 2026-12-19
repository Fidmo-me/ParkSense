// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review it.
//! ICM-42688-P register setup and FIFO decoding, without the bus (plumbing only, rule A3.3).
//!
//! The firmware sends the `(register, value)` writes over I2C, reads the FIFO in bursts and
//! hands each decoded sample to `imu::ImuConfig::sample`. Nothing here filters or decides
//! anything about falls.
//!
//! Source: the Linux driver `inv_icm42600` (`inv_icm42600.h`, `inv_icm42600_buffer.c`,
//! `inv_icm42600_core.c`, master branch, read by AI subagents on 2026-12-19 and cross-checked
//! by the AI review; `invensense,icm42688` is in its compatible
//! list). The datasheet DS-000347 was not opened (HTTP 503), so every fact here is "as the
//! Linux driver uses it". Values the driver builds from enums (mode, range and ODR codes) are
//! counted from the enum order, not quoted numbers.
//!
//! Why the FIFO: the main loop runs every 50 ms and a flash write can stall it longer, while
//! the IMU samples at 100 Hz. In stream mode the chip keeps the newest 2048 bytes (128 records
//! of 16 bytes, about 1.3 s at 100 Hz), so the loop can read a batch each pass without losing
//! samples.
//!
//! NOT VERIFIED: the I2C address (0x68 with AD0 low, 0x69 with AD0 high is the usual InvenSense
//! wiring, not in the driver header; the firmware tries both), and everything on the board.

use crate::imu::{AccelRange, GyroRange};

/// One register write.
pub type Write = (u8, u8);

/// I2C addresses to try: AD0 low, then AD0 high. NOT VERIFIED (see the module doc).
pub const ADDRESSES: [u8; 2] = [0x68, 0x69];

/// DEVICE_CONFIG: bit 0 soft reset.
pub const REG_DEVICE_CONFIG: u8 = 0x11;
/// FIFO_CONFIG: bits 7..6 mode (0 bypass, 1 stream, 2 stop on full).
pub const REG_FIFO_CONFIG: u8 = 0x16;
/// FIFO_COUNT: 2 bytes, big-endian, in bytes (default `INTF_CONFIG0`).
pub const REG_FIFO_COUNT: u8 = 0x2E;
/// FIFO_DATA: read repeatedly to drain the FIFO.
pub const REG_FIFO_DATA: u8 = 0x30;
/// SIGNAL_PATH_RESET: bit 1 flushes the FIFO.
pub const REG_SIGNAL_PATH_RESET: u8 = 0x4B;
/// INTF_CONFIG0: bit 6 FIFO count in records, bit 5 FIFO count endian, bit 4 data endian.
pub const REG_INTF_CONFIG0: u8 = 0x4C;
/// PWR_MGMT0: bits 3..2 gyro mode, bits 1..0 accel mode.
pub const REG_PWR_MGMT0: u8 = 0x4E;
/// GYRO_CONFIG0: bits 7..5 full scale, bits 3..0 ODR.
pub const REG_GYRO_CONFIG0: u8 = 0x4F;
/// ACCEL_CONFIG0: bits 7..5 full scale, bits 3..0 ODR.
pub const REG_ACCEL_CONFIG0: u8 = 0x50;
/// FIFO_CONFIG1: bit 2 temperature, bit 1 gyro, bit 0 accel into the FIFO.
pub const REG_FIFO_CONFIG1: u8 = 0x5F;
/// WHO_AM_I.
pub const REG_WHOAMI: u8 = 0x75;

/// WHO_AM_I value of the ICM-42688 (`INV_ICM42600_WHOAMI_ICM42688`).
pub const WHOAMI_ICM42688: u8 = 0x47;

/// Wait after power-up before the first access (`INV_ICM42600_POWER_UP_TIME_MS`).
pub const POWER_UP_MS: u32 = 100;
/// Wait after the soft reset (`INV_ICM42600_RESET_TIME_MS`). A 1-tick FreeRTOS delay can be
/// shorter than this, so the firmware waits a little longer and retries.
pub const RESET_MS: u32 = 1;
/// Wait after turning the gyro on, the slower of the two (`INV_ICM42600_GYRO_STARTUP_TIME_MS`).
pub const STARTUP_MS: u32 = 60;

/// Size of one FIFO record with accel and gyro (`INV_ICM42600_FIFO_2SENSORS_PACKET_SIZE`).
pub const RECORD_LEN: usize = 16;
/// FIFO size in bytes (comment on `INV_ICM42600_FIFO_WATERMARK_MAX`).
pub const FIFO_LEN: usize = 2048;

/// Soft reset.
pub const RESET: Write = (REG_DEVICE_CONFIG, 1);
/// Restart the FIFO clean, as the Linux driver does it: bypass, flush while bypassed, then
/// stream. Used after setup and after a record that does not decode.
pub const RESTART_FIFO: [Write; 3] = [
    (REG_FIFO_CONFIG, FIFO_BYPASS),
    (REG_SIGNAL_PATH_RESET, 1 << 1),
    (REG_FIFO_CONFIG, FIFO_STREAM),
];

/// ODR code for 100 Hz (`INV_ICM42600_ODR_100HZ`, 8 by enum order).
const ODR_100HZ: u8 = 8;
/// Sensor mode "low noise" (`INV_ICM42600_SENSOR_MODE_LOW_NOISE`, 3 by enum order).
const MODE_LOW_NOISE: u8 = 3;
/// FIFO_CONFIG values for bypass (FIFO off) and stream mode.
const FIFO_BYPASS: u8 = 0;
const FIFO_STREAM: u8 = 1 << 6;
/// FIFO_CONFIG1: temperature, gyro and accel into the FIFO.
const FIFO_TEMP_GYRO_ACCEL: u8 = 0b111;

/// Full-scale code of the accelerometer (`enum inv_icm42600_accel_fs`: 16 g first).
const fn accel_fs(range: AccelRange) -> u8 {
    match range {
        AccelRange::G16 => 0,
        AccelRange::G8 => 1,
        AccelRange::G4 => 2,
        AccelRange::G2 => 3,
    }
}

/// Full-scale code of the gyroscope (`enum inv_icm42600_gyro_fs`: 2000 deg/s first).
const fn gyro_fs(range: GyroRange) -> u8 {
    match range {
        GyroRange::Dps2000 => 0,
        GyroRange::Dps1000 => 1,
        GyroRange::Dps500 => 2,
        GyroRange::Dps250 => 3,
    }
}

/// New INTF_CONFIG0 from the value read: FIFO count in bytes and big-endian (bits 7..5 =
/// 0b001, as the Linux buffer setup writes them) and sensor data big-endian (bit 4, which the
/// Linux core setup sets). The low bits (interface settings) are kept.
pub const fn intf_config0(read: u8) -> u8 {
    (read & 0b0000_1111) | (1 << 5) | (1 << 4)
}

/// Writes after the reset: ranges and 100 Hz, accel and gyro into the FIFO, then both sensors
/// on in low-noise mode. Write them in this order, wait [`STARTUP_MS`], then
/// [`RESTART_FIFO`].
pub const fn setup(accel: AccelRange, gyro: GyroRange) -> [Write; 4] {
    [
        (REG_GYRO_CONFIG0, (gyro_fs(gyro) << 5) | ODR_100HZ),
        (REG_ACCEL_CONFIG0, (accel_fs(accel) << 5) | ODR_100HZ),
        (REG_FIFO_CONFIG1, FIFO_TEMP_GYRO_ACCEL),
        (REG_PWR_MGMT0, (MODE_LOW_NOISE << 2) | MODE_LOW_NOISE),
    ]
}

/// FIFO_COUNT bytes -> number of bytes waiting.
pub const fn fifo_count(bytes: [u8; 2]) -> usize {
    u16::from_be_bytes(bytes) as usize
}

/// FIFO header bits.
const HEADER_MSG: u8 = 1 << 7;
const HEADER_ACCEL: u8 = 1 << 6;
const HEADER_GYRO: u8 = 1 << 5;
/// Value of all three axes of a sensor with no valid data yet.
const DATA_INVALID: i16 = i16::MIN;

/// One decoded FIFO record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Record {
    /// Raw accel and gyro counts in chip axes, for `imu::ImuConfig::sample`.
    Sample { accel: [i16; 3], gyro: [i16; 3] },
    /// A record whose accel or gyro has no valid data yet (just after start): skip it.
    NotReady,
    /// The FIFO is empty (header bit 7): stop reading this batch.
    Empty,
    /// Not an accel + gyro record: the stream is out of step, flush the FIFO.
    Bad,
}

/// Decode one 16-byte record.
pub fn decode(record: &[u8; RECORD_LEN]) -> Record {
    let header = record[0];
    if header & HEADER_MSG != 0 {
        return Record::Empty;
    }
    if header & (HEADER_ACCEL | HEADER_GYRO) != HEADER_ACCEL | HEADER_GYRO {
        return Record::Bad;
    }
    let axis = |i: usize| i16::from_be_bytes([record[i], record[i + 1]]);
    let accel = [axis(1), axis(3), axis(5)];
    let gyro = [axis(7), axis(9), axis(11)];
    if accel == [DATA_INVALID; 3] || gyro == [DATA_INVALID; 3] {
        return Record::NotReady;
    }
    Record::Sample { accel, gyro }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(header: u8, accel: [i16; 3], gyro: [i16; 3]) -> [u8; RECORD_LEN] {
        let mut r = [0u8; RECORD_LEN];
        r[0] = header;
        for (i, v) in accel.iter().chain(gyro.iter()).enumerate() {
            r[1 + 2 * i..3 + 2 * i].copy_from_slice(&v.to_be_bytes());
        }
        r[13] = 25; // temperature
        r[14..16].copy_from_slice(&0x1234u16.to_be_bytes()); // timestamp
        r
    }

    #[test]
    fn setup_for_16g_2000dps_at_100hz() {
        assert_eq!(
            setup(AccelRange::G16, GyroRange::Dps2000),
            [(0x4F, 0x08), (0x50, 0x08), (0x5F, 0x07), (0x4E, 0x0F)]
        );
    }

    #[test]
    fn fifo_restarts_by_flushing_while_bypassed_then_streams() {
        assert_eq!(RESTART_FIFO, [(0x16, 0x00), (0x4B, 0x02), (0x16, 0x40)]);
    }

    #[test]
    fn setup_puts_the_range_code_in_bits_7_to_5() {
        let w = setup(AccelRange::G2, GyroRange::Dps250);
        assert_eq!(w[0], (0x4F, (3 << 5) | 8));
        assert_eq!(w[1], (0x50, (3 << 5) | 8));
        let w = setup(AccelRange::G8, GyroRange::Dps500);
        assert_eq!(w[0], (0x4F, (2 << 5) | 8));
        assert_eq!(w[1], (0x50, (1 << 5) | 8));
        let w = setup(AccelRange::G4, GyroRange::Dps1000);
        assert_eq!(w[0], (0x4F, (1 << 5) | 8));
        assert_eq!(w[1], (0x50, (2 << 5) | 8));
    }

    #[test]
    fn sensors_go_on_last() {
        // Ranges and FIFO are set while the sensors are still off.
        assert_eq!(
            setup(AccelRange::G16, GyroRange::Dps2000)[3].0,
            REG_PWR_MGMT0
        );
    }

    #[test]
    fn intf_config0_sets_bytes_and_big_endian_and_keeps_low_bits() {
        assert_eq!(intf_config0(0x00), 0x30);
        assert_eq!(intf_config0(0xFF), 0x3F);
        assert_eq!(intf_config0(0x30), 0x30);
        assert_eq!(intf_config0(0x43), 0x33);
        assert_eq!(intf_config0(0xC5), 0x35);
    }

    #[test]
    fn fifo_count_is_big_endian_bytes() {
        assert_eq!(fifo_count([0x00, 0x30]), 48);
        assert_eq!(fifo_count([0x08, 0x00]), 2048);
    }

    #[test]
    fn decodes_a_big_endian_accel_gyro_record() {
        let r = record(0x68, [2048, -1, i16::MAX], [-16384, 0, 300]);
        assert_eq!(
            decode(&r),
            Record::Sample {
                accel: [2048, -1, i16::MAX],
                gyro: [-16384, 0, 300]
            }
        );
        // Byte order: 2048 = 0x0800, high byte first.
        assert_eq!(&r[1..3], &[0x08, 0x00]);
    }

    #[test]
    fn odr_and_timestamp_header_bits_do_not_matter() {
        let r = record(0b0110_1111, [1, 2, 3], [4, 5, 6]);
        assert!(matches!(decode(&r), Record::Sample { .. }));
    }

    #[test]
    fn empty_fifo_header_stops_the_batch() {
        assert_eq!(decode(&[0xFF; RECORD_LEN]), Record::Empty);
        assert_eq!(decode(&record(0x80, [1, 2, 3], [4, 5, 6])), Record::Empty);
    }

    #[test]
    fn a_one_sensor_or_garbage_header_is_bad() {
        assert_eq!(decode(&record(0x40, [1, 2, 3], [4, 5, 6])), Record::Bad);
        assert_eq!(decode(&record(0x20, [1, 2, 3], [4, 5, 6])), Record::Bad);
        assert_eq!(decode(&record(0x00, [1, 2, 3], [4, 5, 6])), Record::Bad);
    }

    #[test]
    fn invalid_data_marker_means_not_ready_only_when_all_three_axes_carry_it() {
        let m = i16::MIN;
        assert_eq!(decode(&record(0x60, [m; 3], [4, 5, 6])), Record::NotReady);
        assert_eq!(decode(&record(0x60, [1, 2, 3], [m; 3])), Record::NotReady);
        // A real reading of -32768 on one axis is data, not the marker.
        assert!(matches!(
            decode(&record(0x60, [m, 0, 0], [4, 5, 6])),
            Record::Sample { .. }
        ));
    }
}
