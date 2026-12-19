// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review it.
//! ICM-42688-P driver on the shared I2C bus: setup at boot, then each loop pass drains the
//! FIFO and hands every sample (g, deg/s, body axes) to the caller. Plumbing only (rule A3.3):
//! what to do with the samples is the team's detector.
//!
//! Register facts come from the Linux driver, see `parksense_core::icm42688`. NOT VERIFIED on
//! the board: the address (both usual ones are tried), the module's pull-ups, and the mounting
//! (`Mount::IDENTITY` until it is measured on the belt). If the chip does not identify itself,
//! the belt runs without the IMU (logged): the fall test button and alarms still work.
//!
//! Keeping the loop responsive: after a failed read the IMU is polled once a second, not every
//! pass, so a stuck bus (100 ms timeout) does not slow the "I'm OK" button. If no sample comes
//! for [`SILENCE`] (the chip may have reset on a supply dip and lost its setup), the setup runs
//! again. Warnings are logged at most once per [`WARN_EVERY`].

use std::time::{Duration, Instant};

use esp_idf_svc::hal::delay::{FreeRtos, TickType};
use esp_idf_svc::sys::EspError;
use parksense_core::icm42688::{self as chip, Record, RECORD_LEN};
use parksense_core::imu::{AccelRange, GyroRange, ImuConfig, Mount};

use crate::bus::Bus;

/// Timeout of one transaction. A full burst (below) is about 46 ms at 100 kHz.
const TIMEOUT: TickType = TickType::new_millis(100);
/// Records read per pass at most: 32 x 16 bytes. At 100 Hz a 50 ms pass gathers 5.
const BURST_RECORDS: usize = 32;
/// Wait after the soft reset: the chip needs 1 ms, a 1-tick delay may give less.
const RESET_WAIT_MS: u32 = chip::RESET_MS + 2;
/// Setup attempts at boot.
const START_TRIES: u32 = 3;
/// Pause between polls after a failed read.
const ERROR_PAUSE: Duration = Duration::from_secs(1);
/// No sample for this long: run the setup again.
const SILENCE: Duration = Duration::from_secs(3);
/// Minimum time between two warnings of the same driver.
const WARN_EVERY: Duration = Duration::from_secs(10);
/// How often the sample rate goes to the log, for the bench check (about 100 per second).
const RATE_LOG: Duration = Duration::from_secs(10);
/// Ranges: the widest, so a fall does not clip (decision of the AI, the team may narrow them to
/// match the training data).
const CONFIG: ImuConfig = ImuConfig {
    accel: AccelRange::G16,
    gyro: GyroRange::Dps2000,
    mount: Mount::IDENTITY,
};

/// The IMU driver.
pub struct Imu {
    bus: Bus,
    address: u8,
    buf: [u8; BURST_RECORDS * RECORD_LEN],
    /// Whether the last read failed, so a dead bus is logged once.
    failing: bool,
    /// No poll before this moment (after a failed read).
    poll_at: Instant,
    /// When the last sample came (or the setup last ran).
    sample_at: Instant,
    /// No warning before this moment.
    warn_at: Instant,
    /// Samples since `logged_at`, and the last one, for the rate log.
    count: u32,
    last: [f32; 6],
    logged_at: Instant,
}

impl Imu {
    /// Find the chip, reset it and start the FIFO. Blocks about 0.2 s (more on retries); call
    /// before the loop. `None` (logged) if no ICM-42688 answers or the setup keeps failing.
    pub fn open(bus: Bus) -> Option<Self> {
        FreeRtos::delay_ms(chip::POWER_UP_MS);
        let address = chip::ADDRESSES.into_iter().find(|&a| {
            let mut id = [0u8; 1];
            bus.borrow_mut()
                .write_read(a, &[chip::REG_WHOAMI], &mut id, TIMEOUT.ticks())
                .is_ok_and(|()| id[0] == chip::WHOAMI_ICM42688)
        });
        let Some(address) = address else {
            log::warn!(
                "imu: no ICM-42688 at {:02X?}, running without the IMU",
                chip::ADDRESSES
            );
            return None;
        };
        let now = Instant::now();
        let mut imu = Self {
            bus,
            address,
            buf: [0; BURST_RECORDS * RECORD_LEN],
            failing: false,
            poll_at: now,
            sample_at: now,
            warn_at: now,
            count: 0,
            last: [0.0; 6],
            logged_at: now,
        };
        let mut result = imu.start();
        for _ in 1..START_TRIES {
            if result.is_ok() {
                break;
            }
            result = imu.start();
        }
        match result {
            Ok(()) => {
                log::info!("imu: ICM-42688 at 0x{address:02X}, 100 Hz into the FIFO");
                Some(imu)
            }
            Err(e) => {
                log::warn!("imu: setup failed {START_TRIES} times: {e:?}, running without the IMU");
                None
            }
        }
    }

    /// Reset and set up the chip. Blocks about 65 ms.
    fn start(&mut self) -> Result<(), EspError> {
        self.write(chip::RESET)?;
        FreeRtos::delay_ms(RESET_WAIT_MS);
        let intf = self.read_reg(chip::REG_INTF_CONFIG0)?;
        self.write((chip::REG_INTF_CONFIG0, chip::intf_config0(intf)))?;
        for w in chip::setup(CONFIG.accel, CONFIG.gyro) {
            self.write(w)?;
        }
        FreeRtos::delay_ms(chip::STARTUP_MS);
        self.restart_fifo()?;
        self.sample_at = Instant::now();
        Ok(())
    }

    /// Drain what the FIFO holds (up to one burst) and call `on_sample` for each sample, in
    /// order, as `[ax, ay, az, gx, gy, gz]` (g, deg/s).
    pub fn poll(&mut self, mut on_sample: impl FnMut([f32; 6])) {
        let now = Instant::now();
        if now < self.poll_at {
            return;
        }
        let result = if now.duration_since(self.sample_at) >= SILENCE {
            self.warn(format_args!(
                "imu: no samples for {} s, setting the chip up again",
                SILENCE.as_secs()
            ));
            self.start()
        } else {
            self.drain(&mut on_sample)
        };
        match result {
            Ok(()) => {
                if self.failing {
                    log::info!("imu: reads work again");
                }
                self.failing = false;
            }
            Err(e) => {
                if !self.failing {
                    log::error!("imu: read failed: {e:?} (further failures not logged)");
                }
                self.failing = true;
                self.poll_at = Instant::now() + ERROR_PAUSE;
            }
        }
        let elapsed = self.logged_at.elapsed();
        if elapsed >= RATE_LOG {
            let [ax, ay, az, gx, gy, gz] = self.last;
            log::info!(
                "imu: {} samples in {:.1} s, last a=({ax:.2}, {ay:.2}, {az:.2}) g, \
                 w=({gx:.1}, {gy:.1}, {gz:.1}) deg/s",
                self.count,
                elapsed.as_secs_f32()
            );
            self.count = 0;
            self.logged_at = Instant::now();
        }
    }

    fn drain(&mut self, on_sample: &mut impl FnMut([f32; 6])) -> Result<(), EspError> {
        let mut count = [0u8; 2];
        self.bus.borrow_mut().write_read(
            self.address,
            &[chip::REG_FIFO_COUNT],
            &mut count,
            TIMEOUT.ticks(),
        )?;
        let waiting = chip::fifo_count(count);
        if waiting + RECORD_LEN > chip::FIFO_LEN {
            // Stream mode dropped the oldest records: the loop stalled for over a second.
            self.warn(format_args!(
                "imu: FIFO full ({waiting} bytes), older samples lost"
            ));
        }
        let records = (waiting / RECORD_LEN).min(BURST_RECORDS);
        if records == 0 {
            return Ok(());
        }
        let len = records * RECORD_LEN;
        self.bus.borrow_mut().write_read(
            self.address,
            &[chip::REG_FIFO_DATA],
            &mut self.buf[..len],
            TIMEOUT.ticks(),
        )?;
        for i in 0..records {
            let mut record = [0u8; RECORD_LEN];
            record.copy_from_slice(&self.buf[i * RECORD_LEN..(i + 1) * RECORD_LEN]);
            match chip::decode(&record) {
                Record::Sample { accel, gyro } => {
                    let sample = CONFIG.sample(accel, gyro);
                    self.count += 1;
                    self.last = sample;
                    self.sample_at = Instant::now();
                    on_sample(sample);
                }
                Record::NotReady => {}
                Record::Empty => break,
                Record::Bad => {
                    self.warn(format_args!(
                        "imu: FIFO out of step (header 0x{:02X}), restarting it",
                        record[0]
                    ));
                    return self.restart_fifo();
                }
            }
        }
        Ok(())
    }

    fn restart_fifo(&mut self) -> Result<(), EspError> {
        for w in chip::RESTART_FIFO {
            self.write(w)?;
        }
        Ok(())
    }

    /// Log a warning, at most once per [`WARN_EVERY`].
    fn warn(&mut self, message: std::fmt::Arguments) {
        let now = Instant::now();
        if now >= self.warn_at {
            log::warn!("{message}");
            self.warn_at = now + WARN_EVERY;
        }
    }

    fn write(&mut self, (reg, value): chip::Write) -> Result<(), EspError> {
        self.bus
            .borrow_mut()
            .write(self.address, &[reg, value], TIMEOUT.ticks())
    }

    fn read_reg(&mut self, reg: u8) -> Result<u8, EspError> {
        let mut value = [0u8; 1];
        self.bus
            .borrow_mut()
            .write_read(self.address, &[reg], &mut value, TIMEOUT.ticks())?;
        Ok(value[0])
    }
}
