// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-17); the team must review it.
//! The `journal` flash partition behind `parksense_core::flashlog::Flash` (decision 33).
//!
//! A thin wrapper over esp-idf-svc's `EspPartition`: all journal logic lives in the
//! host-tested core, this file only maps sector numbers to partition offsets.

use core::sync::atomic::{AtomicBool, Ordering};
use std::ffi::CStr;

use esp_idf_svc::partition::EspPartition;
use esp_idf_svc::sys::EspError;
use parksense_core::flashlog::Flash;

/// Label of the journal partition in `partitions.csv`. Private on purpose: opening another
/// partition (nvs, phy_init) through this type would erase data that is not ours.
const JOURNAL_LABEL: &CStr = c"journal";

/// Set while a `PartitionFlash` exists: `EspPartition` must not be opened twice.
static OPEN: AtomicBool = AtomicBool::new(false);

#[derive(Debug)]
pub enum OpenError {
    /// No `journal` partition: the board was flashed without `partitions.csv`
    /// (only the `cargo run` runner in `.cargo/config.toml` passes it to espflash).
    NotFound,
    /// A `PartitionFlash` is already open.
    AlreadyOpen,
    /// The partition is encrypted. The journal writes 1- and 8-byte marks, but encrypted
    /// partitions take only 16-byte writes (ESP-IDF `esp_partition_write` docs; decision 39).
    Encrypted,
    /// Erase size is 0 or the partition is not a whole number of sectors.
    BadGeometry {
        size: usize,
        erase_size: usize,
    },
    Esp(EspError),
}

impl From<EspError> for OpenError {
    fn from(e: EspError) -> Self {
        OpenError::Esp(e)
    }
}

pub struct PartitionFlash {
    part: EspPartition,
    sector_size: usize,
    sectors: usize,
}

impl PartitionFlash {
    /// Open the `journal` partition. Only one `PartitionFlash` may exist at a time.
    pub fn open_journal() -> Result<Self, OpenError> {
        if OPEN.swap(true, Ordering::AcqRel) {
            return Err(OpenError::AlreadyOpen);
        }
        let result = Self::open_inner(JOURNAL_LABEL);
        if result.is_err() {
            OPEN.store(false, Ordering::Release);
        }
        result
    }

    fn open_inner(label: &CStr) -> Result<Self, OpenError> {
        // SAFETY: EspPartition must not be wrapped twice; the OPEN flag guarantees that only
        // one PartitionFlash (and so one EspPartition for the journal) exists.
        let part = unsafe { EspPartition::cnew(label) }?.ok_or(OpenError::NotFound)?;
        if part.encrypted() {
            return Err(OpenError::Encrypted);
        }
        let size = part.size();
        let erase_size = part.erase_size();
        if erase_size == 0 || size % erase_size != 0 {
            return Err(OpenError::BadGeometry { size, erase_size });
        }
        Ok(Self {
            part,
            sector_size: erase_size,
            sectors: size / erase_size,
        })
    }
}

impl Drop for PartitionFlash {
    fn drop(&mut self) {
        OPEN.store(false, Ordering::Release);
    }
}

impl Flash for PartitionFlash {
    type Error = EspError;

    fn sector_size(&self) -> usize {
        self.sector_size
    }

    fn sectors(&self) -> usize {
        self.sectors
    }

    /// Out-of-range reads and writes are rejected by ESP-IDF (`ESP_ERR_INVALID_ARG` or
    /// `ESP_ERR_INVALID_SIZE`), never passed to a neighbouring partition.
    fn read(&mut self, offset: usize, buf: &mut [u8]) -> Result<(), EspError> {
        self.part.read(offset, buf)
    }

    /// Any offset and length: unencrypted partitions have no write alignment rule
    /// (verified in the ESP-IDF v5.5 `esp_partition.h` docs of `esp_partition_write`).
    fn write(&mut self, offset: usize, data: &[u8]) -> Result<(), EspError> {
        self.part.write(offset, data)
    }

    /// [NOT VERIFIED on the board] The flash cache is off for the whole sector erase, so
    /// other tasks stall for that time; it happens once per sector (about every 85 events).
    fn erase(&mut self, index: usize) -> Result<(), EspError> {
        self.part.erase(index * self.sector_size, self.sector_size)
    }
}
