// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-17); the team must review and understand it before use.
//! Ring journal of event records ([`crate::journal::Record`]) in a flash region (decision 33).
//!
//! The region is split into sectors (the smallest piece flash can erase, 4096 bytes on the
//! ESP32-S3). Each sector holds as many whole records as fit. Records are written one after
//! another; when the journal reaches the start of a sector that still holds old records, the
//! whole sector is erased first, so the oldest records are lost and the newest kept.
//!
//! On power-on [`FlashLog::open`] scans every slot and continues after the record with the
//! highest sequence number. A record cut by a power loss reads as corrupt and is skipped; its
//! slot is not reused until its sector is erased.
//!
//! The flash itself is behind the [`Flash`] trait: the firmware implements it with the ESP-IDF
//! partition API, tests use RAM. Sequence numbers are `u32`: at one event a minute that is
//! thousands of years, so wrap-around is not handled.

use crate::journal::{
    RECORD_LEN, ReadError, Record, SENT_MARK, SENT_OFFSET, TIME_OFFSET, time_mark,
};
use crate::modem::MIN_PLAUSIBLE_UNIX_S;
use crate::proto::Packet;

/// A flash region. Offsets are relative to its start.
pub trait Flash {
    type Error;
    /// Erase unit in bytes.
    fn sector_size(&self) -> usize;
    /// Number of sectors in the region.
    fn sectors(&self) -> usize;
    fn read(&mut self, offset: usize, buf: &mut [u8]) -> Result<(), Self::Error>;
    /// Write `data`. Flash can only turn 1 bits into 0; the caller writes only erased bytes.
    /// Must accept any length at any offset: marks are 1 and 8 bytes at unaligned offsets.
    /// Plain ESP-IDF partitions allow this; encrypted ones need 16-byte writes (verified in the
    /// ESP-IDF v5.5 `esp_partition.h` docs of `esp_partition_write`, 2026-12-17).
    fn write(&mut self, offset: usize, data: &[u8]) -> Result<(), Self::Error>;
    /// Set every byte of sector `index` to 0xFF.
    fn erase(&mut self, index: usize) -> Result<(), Self::Error>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error<E> {
    Flash(E),
    /// Fewer than two sectors, or a sector smaller than one record. With one sector the
    /// journal would have to erase all records to make room for a new one.
    TooSmall,
    /// No record with this sequence number in the journal (never written or already erased).
    NotFound,
    /// The mark is already written (or a write of it was cut short); flash cannot rewrite it.
    AlreadySet,
    /// `set_time` on a record already sent: decision 34 forbids a corrected second packet.
    AlreadySent,
    /// `set_time` with a time before 2026 or 0xFFFFFFFF: it would spend the one write.
    BadTime,
    /// Every slot is corrupt: nowhere to write. Should not happen outside of broken flash.
    Full,
}

impl<E> From<E> for Error<E> {
    fn from(e: E) -> Self {
        Error::Flash(e)
    }
}

/// Position for reading the journal oldest first, see [`FlashLog::next`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    slot: usize,
    left: usize,
}

/// The journal.
///
/// Order for the firmware when an event leaves (decision 34, one event is sent once):
/// 1. if the time was found, [`set_time`](Self::set_time) first;
/// 2. send [`Record::packet_to_send`] over BLE;
/// 3. [`mark_sent`](Self::mark_sent).
///
/// A power cut between 2 and 3 resends the same bytes, which the app drops as a duplicate
/// (decision 14). Sending first and storing the time later could, after a cut, send the event
/// again with a different timestamp, and the app would show two events.
pub struct FlashLog<F: Flash> {
    flash: F,
    per_sector: usize,
    slots: usize,
    /// Slot for the next record.
    head: usize,
    next_seq: u32,
    next_boot: u16,
}

impl<F: Flash> FlashLog<F> {
    /// Scan the region and continue after the newest record.
    pub fn open(flash: F) -> Result<Self, Error<F::Error>> {
        let per_sector = flash.sector_size() / RECORD_LEN;
        if flash.sectors() < 2 || per_sector == 0 {
            return Err(Error::TooSmall);
        }
        let mut log = Self {
            per_sector,
            slots: flash.sectors() * per_sector,
            flash,
            head: 0,
            next_seq: 0,
            next_boot: 0,
        };
        let mut newest: Option<(usize, Record)> = None;
        for slot in 0..log.slots {
            if let Ok(r) = log.read_slot(slot)?
                && newest.is_none_or(|(_, n)| r.seq > n.seq)
            {
                newest = Some((slot, r));
            }
        }
        if let Some((slot, r)) = newest {
            log.head = (slot + 1) % log.slots;
            log.next_seq = r.seq + 1;
            log.next_boot = r.boot.wrapping_add(1);
        }
        Ok(log)
    }

    fn offset(&self, slot: usize) -> usize {
        (slot / self.per_sector) * self.flash.sector_size() + (slot % self.per_sector) * RECORD_LEN
    }

    fn read_raw(&mut self, slot: usize) -> Result<[u8; RECORD_LEN], F::Error> {
        let mut buf = [0u8; RECORD_LEN];
        let offset = self.offset(slot);
        self.flash.read(offset, &mut buf)?;
        Ok(buf)
    }

    fn read_slot(&mut self, slot: usize) -> Result<Result<Record, ReadError>, F::Error> {
        Ok(Record::decode(&self.read_raw(slot)?))
    }

    /// Erase the sector of `slot` unless it is erased already.
    fn prepare_sector(&mut self, slot: usize) -> Result<(), F::Error> {
        let first = slot - slot % self.per_sector;
        for s in first..first + self.per_sector {
            if self.read_slot(s)? != Err(ReadError::Erased) {
                return self.flash.erase(slot / self.per_sector);
            }
        }
        Ok(())
    }

    fn find_slot(&mut self, seq: u32) -> Result<(usize, Record), Error<F::Error>> {
        for slot in 0..self.slots {
            if let Ok(r) = self.read_slot(slot)?
                && r.seq == seq
            {
                return Ok((slot, r));
            }
        }
        Err(Error::NotFound)
    }

    /// Write `data` at `at` inside the record with `seq`, if those bytes are still erased.
    fn write_mark(&mut self, seq: u32, at: usize, data: &[u8]) -> Result<(), Error<F::Error>> {
        let (slot, _) = self.find_slot(seq)?;
        let raw = self.read_raw(slot)?;
        if raw[at..at + data.len()].iter().any(|&b| b != 0xFF) {
            return Err(Error::AlreadySet);
        }
        let offset = self.offset(slot) + at;
        self.flash.write(offset, data)?;
        Ok(())
    }

    /// Give the flash back, for example to reopen it in a test.
    pub fn into_inner(self) -> F {
        self.flash
    }

    /// Records that fit in the region.
    pub fn capacity(&self) -> usize {
        self.slots
    }

    /// Boot number for this power-on: one more than in the newest record, 0 on an empty journal.
    pub fn next_boot(&self) -> u16 {
        self.next_boot
    }

    /// Sequence number the next record will get.
    pub fn next_seq(&self) -> u32 {
        self.next_seq
    }

    /// Write a new record and return its sequence number.
    pub fn append(
        &mut self,
        boot: u16,
        event_s: u32,
        packet: Packet,
    ) -> Result<u32, Error<F::Error>> {
        for _ in 0..self.slots {
            let slot = self.head;
            // Move head only after the erase worked, so a failed erase is retried on the same
            // sector instead of skipping it.
            if slot.is_multiple_of(self.per_sector) {
                self.prepare_sector(slot)?;
            }
            self.head = (slot + 1) % self.slots;
            // A slot cut by a power loss stays unused until its sector is erased.
            if self.read_slot(slot)? != Err(ReadError::Erased) {
                continue;
            }
            let seq = self.next_seq;
            self.next_seq += 1;
            let offset = self.offset(slot);
            self.flash
                .write(offset, &Record::new(boot, seq, event_s, packet).encode())?;
            return Ok(seq);
        }
        Err(Error::Full)
    }

    /// Mark a record as sent to the app.
    pub fn mark_sent(&mut self, seq: u32) -> Result<(), Error<F::Error>> {
        self.write_mark(seq, SENT_OFFSET, &SENT_MARK)
    }

    /// Store the backfilled time of a record (decisions 30 and 34).
    pub fn set_time(&mut self, seq: u32, unix_s: u32) -> Result<(), Error<F::Error>> {
        if unix_s < MIN_PLAUSIBLE_UNIX_S || unix_s == u32::MAX {
            return Err(Error::BadTime);
        }
        if self.find(seq)?.sent {
            return Err(Error::AlreadySent);
        }
        self.write_mark(seq, TIME_OFFSET, &time_mark(unix_s))
    }

    /// Find a record by sequence number.
    pub fn find(&mut self, seq: u32) -> Result<Record, Error<F::Error>> {
        Ok(self.find_slot(seq)?.1)
    }

    /// Cursor at the oldest record.
    pub fn oldest(&self) -> Cursor {
        // Slots are written in ring order, so the oldest record is the first one after head.
        // Leftovers of a cut sector erase can only sit in the sector at head, which is read
        // first, and they are older than everything else, so the order still holds.
        Cursor {
            slot: self.head,
            left: self.slots,
        }
    }

    /// Next record at or after `cursor`, oldest first; `None` at the end.
    pub fn next(&mut self, cursor: &mut Cursor) -> Result<Option<Record>, Error<F::Error>> {
        while cursor.left > 0 {
            let slot = cursor.slot;
            cursor.slot = (slot + 1) % self.slots;
            cursor.left -= 1;
            if let Ok(r) = self.read_slot(slot)? {
                return Ok(Some(r));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{COORD_UNKNOWN, PacketType};

    const UNIX: u32 = 1_781_000_000;
    /// Small sectors keep the tests short: 3 records per sector, 32 bytes left over.
    const SECTOR: usize = 3 * RECORD_LEN + 32;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct PowerCut;

    /// RAM flash that behaves like NOR: writes AND the bits, erase sets 0xFF. `budget` counts
    /// bytes that may still be written or erased before a simulated power loss.
    struct RamFlash {
        mem: Vec<u8>,
        sectors: usize,
        budget: Option<usize>,
    }

    impl RamFlash {
        fn new(sectors: usize) -> Self {
            Self {
                mem: vec![0xFF; sectors * SECTOR],
                sectors,
                budget: None,
            }
        }

        /// How many of `n` bytes get through before the power cut.
        fn spend(&mut self, n: usize) -> usize {
            match &mut self.budget {
                None => n,
                Some(b) => {
                    let done = n.min(*b);
                    *b -= done;
                    done
                }
            }
        }
    }

    impl Flash for RamFlash {
        type Error = PowerCut;
        fn sector_size(&self) -> usize {
            SECTOR
        }
        fn sectors(&self) -> usize {
            self.sectors
        }
        fn read(&mut self, offset: usize, buf: &mut [u8]) -> Result<(), PowerCut> {
            buf.copy_from_slice(&self.mem[offset..offset + buf.len()]);
            Ok(())
        }
        fn write(&mut self, offset: usize, data: &[u8]) -> Result<(), PowerCut> {
            assert!(
                offset / SECTOR == (offset + data.len() - 1) / SECTOR,
                "write crosses a sector"
            );
            let n = self.spend(data.len());
            for (i, &d) in data[..n].iter().enumerate() {
                let cell = &mut self.mem[offset + i];
                assert_eq!(
                    *cell & d,
                    d,
                    "write sets a 0 bit back to 1 at {}",
                    offset + i
                );
                *cell &= d;
            }
            if n < data.len() {
                Err(PowerCut)
            } else {
                Ok(())
            }
        }
        fn erase(&mut self, index: usize) -> Result<(), PowerCut> {
            let n = self.spend(SECTOR);
            self.mem[index * SECTOR..index * SECTOR + n].fill(0xFF);
            if n < SECTOR { Err(PowerCut) } else { Ok(()) }
        }
    }

    fn pkt(i: u32) -> Packet {
        Packet {
            ptype: PacketType::FallEvent,
            timestamp_s: i,
            value_a: i,
            lat_e7: COORD_UNKNOWN,
            lon_e7: COORD_UNKNOWN,
            value_b: 0,
        }
    }

    fn all(log: &mut FlashLog<RamFlash>) -> Vec<Record> {
        let mut c = log.oldest();
        let mut v = Vec::new();
        while let Some(r) = log.next(&mut c).unwrap() {
            v.push(r);
        }
        v
    }

    fn seqs(log: &mut FlashLog<RamFlash>) -> Vec<u32> {
        all(log).iter().map(|r| r.seq).collect()
    }

    fn reopen(log: FlashLog<RamFlash>) -> FlashLog<RamFlash> {
        let mut f = log.into_inner();
        f.budget = None;
        FlashLog::open(f).unwrap()
    }

    #[test]
    fn empty_flash() {
        let mut log = FlashLog::open(RamFlash::new(3)).unwrap();
        assert_eq!(log.capacity(), 9);
        assert_eq!(log.next_seq(), 0);
        assert!(all(&mut log).is_empty());
    }

    #[test]
    fn too_small() {
        assert!(matches!(
            FlashLog::open(RamFlash::new(1)),
            Err(Error::TooSmall)
        ));
    }

    #[test]
    fn append_and_read_back() {
        let mut log = FlashLog::open(RamFlash::new(3)).unwrap();
        for i in 0..4 {
            assert_eq!(log.append(2, 100 + i, pkt(i)).unwrap(), i);
        }
        let v = all(&mut log);
        assert_eq!(v.len(), 4);
        assert_eq!(v[3], Record::new(2, 3, 103, pkt(3)));
    }

    #[test]
    fn reopen_continues() {
        let mut log = FlashLog::open(RamFlash::new(3)).unwrap();
        for i in 0..4 {
            log.append(1, i, pkt(i)).unwrap();
        }
        let mut log = reopen(log);
        assert_eq!(log.next_seq(), 4);
        assert_eq!(log.append(2, 0, pkt(4)).unwrap(), 4);
        assert_eq!(seqs(&mut log), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn wraps_and_drops_oldest_sector() {
        let mut log = FlashLog::open(RamFlash::new(3)).unwrap();
        for i in 0..10 {
            log.append(1, i, pkt(i)).unwrap();
        }
        // Record 9 needed sector 0 again: records 0..3 are gone.
        assert_eq!(seqs(&mut log), [3, 4, 5, 6, 7, 8, 9]);
        let mut log = reopen(log);
        assert_eq!(seqs(&mut log), [3, 4, 5, 6, 7, 8, 9]);
        for i in 10..30 {
            log.append(1, i, pkt(i)).unwrap();
        }
        let mut log = reopen(log);
        assert_eq!(log.next_seq(), 30);
        assert_eq!(seqs(&mut log), [21, 22, 23, 24, 25, 26, 27, 28, 29]);
    }

    #[test]
    fn marks_survive_reopen() {
        let mut log = FlashLog::open(RamFlash::new(3)).unwrap();
        for i in 0..3 {
            log.append(1, i, pkt(i)).unwrap();
        }
        log.mark_sent(1).unwrap();
        log.set_time(2, UNIX).unwrap();
        let mut log = reopen(log);
        let v = all(&mut log);
        assert_eq!((v[0].sent, v[0].unix_s), (false, None));
        assert_eq!((v[1].sent, v[1].unix_s), (true, None));
        assert_eq!((v[2].sent, v[2].unix_s), (false, Some(UNIX)));
        assert_eq!(log.find(2).unwrap().packet_to_send().timestamp_s, UNIX);
    }

    #[test]
    fn marks_cannot_be_written_twice() {
        let mut log = FlashLog::open(RamFlash::new(3)).unwrap();
        log.append(1, 0, pkt(0)).unwrap();
        log.set_time(0, UNIX).unwrap();
        assert_eq!(log.set_time(0, UNIX + 1), Err(Error::AlreadySet));
        assert_eq!(log.find(0).unwrap().unix_s, Some(UNIX));
        log.mark_sent(0).unwrap();
        assert_eq!(log.mark_sent(0), Err(Error::AlreadySet));
    }

    #[test]
    fn unknown_seq() {
        let mut log = FlashLog::open(RamFlash::new(3)).unwrap();
        log.append(1, 0, pkt(0)).unwrap();
        assert_eq!(log.find(7), Err(Error::NotFound));
        assert_eq!(log.mark_sent(7), Err(Error::NotFound));
        assert_eq!(log.set_time(7, UNIX), Err(Error::NotFound));
    }

    #[test]
    fn erased_records_are_not_found() {
        let mut log = FlashLog::open(RamFlash::new(2)).unwrap();
        for i in 0..4 {
            log.append(1, i, pkt(i)).unwrap();
        }
        for i in 4..7 {
            log.append(1, i, pkt(i)).unwrap();
        }
        // Sector 0 held records 0..3, sector 1 records 3..6; record 6 erased sector 0.
        assert_eq!(log.find(0), Err(Error::NotFound));
        assert_eq!(log.mark_sent(2), Err(Error::NotFound));
        assert!(log.find(6).is_ok());
    }

    #[test]
    fn power_cut_during_append() {
        // A cut after byte 35 leaves a complete record only because the high CRC byte is not
        // 0xFF for this data; check that the assumption holds.
        assert_ne!(Record::new(1, 2, 2, pkt(2)).encode()[SENT_OFFSET - 1], 0xFF);
        for cut in 0..RECORD_LEN {
            let mut log = FlashLog::open(RamFlash::new(3)).unwrap();
            log.append(1, 0, pkt(0)).unwrap();
            log.append(1, 1, pkt(1)).unwrap();
            let mut f = log.into_inner();
            f.budget = Some(cut);
            let mut log = FlashLog::open(f).unwrap();
            assert_eq!(log.append(1, 2, pkt(2)), Err(Error::Flash(PowerCut)));
            let mut log = reopen(log);
            // From SENT_OFFSET on the record bytes are 0xFF anyway: the record is complete.
            let kept: &[u32] = if cut < SENT_OFFSET {
                &[0, 1]
            } else {
                &[0, 1, 2]
            };
            assert_eq!(seqs(&mut log), kept, "cut at {cut}");
            // A cut record is never trusted, and the next one still lands.
            let seq = log.append(2, 0, pkt(3)).unwrap();
            let mut log = reopen(log);
            assert_eq!(seqs(&mut log), [kept, &[seq]].concat(), "cut at {cut}");
            assert_eq!(log.find(seq).unwrap().packet, pkt(3));
        }
    }

    #[test]
    fn power_cut_during_sector_erase() {
        for cut in [0, 1, RECORD_LEN, RECORD_LEN + 5, SECTOR - 1] {
            let mut log = FlashLog::open(RamFlash::new(2)).unwrap();
            for i in 0..6 {
                log.append(1, i, pkt(i)).unwrap();
            }
            // Record 6 must erase sector 0 first; power dies during the erase.
            let mut f = log.into_inner();
            f.budget = Some(cut);
            let mut log = FlashLog::open(f).unwrap();
            assert_eq!(log.append(1, 6, pkt(6)), Err(Error::Flash(PowerCut)));
            let mut log = reopen(log);
            let after_cut = seqs(&mut log);
            assert!(
                after_cut.ends_with(&[3, 4, 5]),
                "cut at {cut}: {after_cut:?}"
            );
            assert!(
                after_cut.windows(2).all(|w| w[0] < w[1]),
                "cut at {cut}: {after_cut:?}"
            );
            let seq = log.append(1, 6, pkt(6)).unwrap();
            let mut log = reopen(log);
            assert_eq!(seqs(&mut log), [3, 4, 5, seq], "cut at {cut}");
        }
    }

    #[test]
    fn power_cut_during_mark() {
        let mut log = FlashLog::open(RamFlash::new(3)).unwrap();
        log.append(1, 0, pkt(0)).unwrap();
        let mut f = log.into_inner();
        f.budget = Some(3);
        let mut log = FlashLog::open(f).unwrap();
        assert_eq!(log.set_time(0, UNIX), Err(Error::Flash(PowerCut)));
        let mut log = reopen(log);
        // Half a time is no time, and it cannot be written again.
        assert_eq!(log.find(0).unwrap().unix_s, None);
        assert_eq!(log.set_time(0, UNIX), Err(Error::AlreadySet));
    }

    #[test]
    fn failed_erase_is_retried_on_the_same_sector() {
        // The erase fails once without a reboot; the next append must retry sector 0,
        // not skip it and erase the newer sector 1 (review finding, 2026-12-17).
        let mut log = FlashLog::open(RamFlash::new(2)).unwrap();
        for i in 0..6 {
            log.append(1, i, pkt(i)).unwrap();
        }
        log.flash.budget = Some(0);
        assert_eq!(log.append(1, 6, pkt(6)), Err(Error::Flash(PowerCut)));
        log.flash.budget = None;
        let seq = log.append(1, 6, pkt(6)).unwrap();
        assert_eq!(seqs(&mut log), [3, 4, 5, seq]);
    }

    #[test]
    fn set_time_rejects_implausible_time() {
        let mut log = FlashLog::open(RamFlash::new(3)).unwrap();
        log.append(1, 0, pkt(0)).unwrap();
        for bad in [0, 5, MIN_PLAUSIBLE_UNIX_S - 1, u32::MAX] {
            assert_eq!(log.set_time(0, bad), Err(Error::BadTime), "{bad}");
        }
        // Nothing was spent: a good time still goes in.
        log.set_time(0, UNIX).unwrap();
        assert_eq!(log.find(0).unwrap().unix_s, Some(UNIX));
    }

    #[test]
    fn no_time_after_sent() {
        // Decision 34: once sent, the event is never sent again with a corrected time.
        let mut log = FlashLog::open(RamFlash::new(3)).unwrap();
        log.append(1, 0, pkt(0)).unwrap();
        log.mark_sent(0).unwrap();
        assert_eq!(log.set_time(0, UNIX), Err(Error::AlreadySent));
        assert_eq!(log.find(0).unwrap().unix_s, None);
    }

    #[test]
    fn next_boot_follows_the_newest_record() {
        let mut log = FlashLog::open(RamFlash::new(2)).unwrap();
        assert_eq!(log.next_boot(), 0);
        log.append(0, 0, pkt(0)).unwrap();
        let mut log = reopen(log);
        assert_eq!(log.next_boot(), 1);
        log.append(1, 0, pkt(1)).unwrap();
        log.append(1, 5, pkt(2)).unwrap();
        // A boot without events does not move the number on: nothing carries the old one.
        let log = reopen(reopen(log));
        assert_eq!(log.next_boot(), 2);
    }

    #[test]
    fn records_never_cross_a_sector() {
        // RamFlash::write asserts this; fill several rounds to hit every slot.
        let mut log = FlashLog::open(RamFlash::new(3)).unwrap();
        for i in 0..40 {
            log.append(1, i, pkt(i)).unwrap();
        }
    }
}
