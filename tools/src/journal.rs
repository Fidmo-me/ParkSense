// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-20); the team must review it.
//! `read-journal <journal.bin>`: prints the belt's event journal (decision 33) from a raw copy
//! of the `journal` flash partition, oldest record first, with the same reader the firmware
//! uses (`parksense_core::flashlog`). The copy is read only, nothing is written back.
//!
//! Getting the copy (the belt connected by USB, offset and size from
//! `firmware/wearable/partitions.csv`):
//!
//! ```text
//! espflash read-flash 0x310000 0x4000 journal.bin
//! ```
//!
//! The offset is right only if the belt was flashed with the project's runner
//! (`firmware/wearable/.cargo/config.toml`, `--partition-table partitions.csv`); otherwise
//! espflash writes its own table and there is no journal at that address.

use parksense_core::flashlog::{Flash, FlashLog};
use parksense_core::journal::{RECORD_LEN, ReadError, Record};
use parksense_core::proto::{FallCancel, Packet, PacketType};
use parksense_core::status::{FLAG_NETWORK_UNKNOWN, FLAG_NO_NETWORK};
use std::fmt::Write;

/// Erase unit of the ESP32-S3 flash, as in the firmware.
const SECTOR: usize = 4096;

/// A dump in memory; writes and erases are refused, so a bug cannot change it.
struct Dump<'a>(&'a [u8]);

impl Flash for Dump<'_> {
    type Error = &'static str;
    fn sector_size(&self) -> usize {
        SECTOR
    }
    fn sectors(&self) -> usize {
        self.0.len() / SECTOR
    }
    fn read(&mut self, offset: usize, buf: &mut [u8]) -> Result<(), Self::Error> {
        let src = self
            .0
            .get(offset..offset + buf.len())
            .ok_or("read past the end")?;
        buf.copy_from_slice(src);
        Ok(())
    }
    fn write(&mut self, _: usize, _: &[u8]) -> Result<(), Self::Error> {
        Err("the dump is read only")
    }
    fn erase(&mut self, _: usize) -> Result<(), Self::Error> {
        Err("the dump is read only")
    }
}

/// `YYYY-MM-DD HH:MM:SS UTC` (civil-from-days, H. Hinnant's algorithm).
fn utc(unix_s: u32) -> String {
    let days = i64::from(unix_s / 86_400);
    let secs = unix_s % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

fn when(r: &Record) -> String {
    if r.packet.has_time() {
        utc(r.packet.timestamp_s)
    } else if let Some(t) = r.unix_s {
        format!("{} (counted back later)", utc(t))
    } else {
        "time unknown".to_string()
    }
}

fn what(p: &Packet) -> String {
    match p.ptype {
        PacketType::FallEvent => {
            let outcome = match p.value_b {
                v if v == FallCancel::NotCancelled as u16 => "not cancelled",
                v if v == FallCancel::InTime as u16 => "cancelled in time",
                v if v == FallCancel::AfterAlarm as u16 => {
                    "cancelled after the alarm (SMS or call may have gone out)"
                }
                v if v == FallCancel::Unknown as u16 => "outcome unknown (restart)",
                _ => "unknown cancel code",
            };
            format!("FALL {} ms, {outcome} ({})", p.value_a, p.value_b)
        }
        PacketType::FogEvent => format!("FOG {} ms (value_b {})", p.value_a, p.value_b),
        PacketType::Status => {
            let net = if p.value_b & FLAG_NO_NETWORK != 0 {
                "not registered"
            } else if p.value_b & FLAG_NETWORK_UNKNOWN != 0 {
                "unknown"
            } else {
                "registered"
            };
            format!(
                "STATUS {} mV, network {net} (flags {:#06x})",
                p.value_a, p.value_b
            )
        }
    }
}

/// Size of the belt's `journal` partition (`firmware/wearable/partitions.csv`).
const PARTITION_LEN: usize = 0x4000;

/// Text report of a journal dump, or why it cannot be read.
pub fn report(dump: &[u8]) -> Result<String, String> {
    if !dump.len().is_multiple_of(SECTOR) || dump.len() < 2 * SECTOR {
        return Err(format!(
            "{} bytes is not a journal copy: expected a whole number of {SECTOR}-byte sectors, \
             at least 2 (the belt's partition is 0x4000 = 16384 bytes)",
            dump.len()
        ));
    }
    let per_sector = SECTOR / RECORD_LEN;
    let (mut erased, mut corrupt) = (0usize, 0usize);
    for s in 0..dump.len() / SECTOR {
        for i in 0..per_sector {
            let at = s * SECTOR + i * RECORD_LEN;
            match Record::decode(&dump[at..at + RECORD_LEN]) {
                Err(ReadError::Erased) => erased += 1,
                Err(_) => corrupt += 1,
                Ok(_) => {}
            }
        }
    }
    let mut log = FlashLog::open(Dump(dump)).map_err(|e| format!("cannot open: {e:?}"))?;
    let mut cursor = log.oldest();
    let mut records = Vec::new();
    while let Some(r) = log.next(&mut cursor).map_err(|e| format!("read: {e:?}"))? {
        records.push(r);
    }
    let mut out = String::new();
    if dump.len() != PARTITION_LEN {
        let _ = writeln!(
            out,
            "warning: the belt's journal partition is {PARTITION_LEN} bytes, this file is {}; \
             is it the right part of the flash?",
            dump.len()
        );
    }
    let _ = writeln!(
        out,
        "journal: {} slots, {} records, {erased} empty, {corrupt} damaged (cut by a power loss \
         or not a journal)",
        log.capacity(),
        records.len()
    );
    let mut unsent = 0;
    let mut prev: Option<&Record> = None;
    for r in &records {
        if let Some(p) = prev {
            if r.seq <= p.seq {
                let _ = writeln!(
                    out,
                    "  ... order broken: #{} after #{} (the journal never writes this)",
                    r.seq, p.seq
                );
            } else if r.seq - p.seq == 2 {
                let _ = writeln!(out, "  ... #{} missing (overwritten or damaged)", p.seq + 1);
            } else if r.seq - p.seq > 2 {
                let _ = writeln!(
                    out,
                    "  ... #{}..#{} missing (overwritten or damaged)",
                    p.seq + 1,
                    r.seq - 1
                );
            }
        }
        let pos = if r.packet.has_position() {
            format!(
                "{:.7}, {:.7}",
                f64::from(r.packet.lat_e7) / 1e7,
                f64::from(r.packet.lon_e7) / 1e7
            )
        } else {
            "no position".to_string()
        };
        let sent = if r.sent {
            "to app: sent"
        } else {
            unsent += 1;
            "to app: not marked sent"
        };
        let _ = writeln!(
            out,
            "  #{} boot {} +{} s: {}; {}; {pos}; {sent}",
            r.seq,
            r.boot,
            r.event_s,
            when(r),
            what(&r.packet)
        );
        prev = Some(r);
    }
    if let (Some(first), Some(last)) = (records.first(), records.last()) {
        let _ = writeln!(
            out,
            "sequence {}..{}; {unsent} not marked sent to the app (a power cut right after sending \
             also leaves this); the next power-on that records an event gets boot {}",
            first.seq,
            last.seq,
            log.next_boot()
        );
        if first.seq > 0 {
            let _ = writeln!(
                out,
                "records #0..#{} are not in the journal (overwritten or damaged)",
                first.seq - 1
            );
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use parksense_core::modem::MIN_PLAUSIBLE_UNIX_S;
    use parksense_core::proto::COORD_UNKNOWN;

    const UNIX: u32 = 1_781_000_000;

    fn fall(ts: u32, cancel: FallCancel, lat: i32) -> Packet {
        Packet {
            ptype: PacketType::FallEvent,
            timestamp_s: ts,
            value_a: 640,
            lat_e7: lat,
            lon_e7: if lat == COORD_UNKNOWN {
                COORD_UNKNOWN
            } else {
                769_000_000
            },
            value_b: cancel as u16,
        }
    }

    fn put(dump: &mut [u8], slot: usize, r: &Record) {
        let at =
            (slot / (SECTOR / RECORD_LEN)) * SECTOR + (slot % (SECTOR / RECORD_LEN)) * RECORD_LEN;
        dump[at..at + RECORD_LEN].copy_from_slice(&r.encode());
    }

    #[test]
    fn utc_formatting() {
        assert_eq!(utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(utc(MIN_PLAUSIBLE_UNIX_S), "2026-01-01 00:00:00 UTC");
        assert_eq!(utc(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(utc(1_781_000_000), "2026-06-09 10:13:20 UTC");
    }

    #[test]
    fn records_in_order_with_gaps_marks_and_damage() {
        let mut dump = vec![0xFF; 4 * SECTOR];
        put(
            &mut dump,
            0,
            &Record {
                sent: true,
                ..Record::new(3, 7, 120, fall(UNIX, FallCancel::NotCancelled, 431_234_567))
            },
        );
        let mut late = Record::new(3, 8, 300, fall(300, FallCancel::InTime, COORD_UNKNOWN));
        late.unix_s = Some(UNIX + 180);
        put(&mut dump, 1, &late);
        put(
            &mut dump,
            2,
            &Record::new(
                4,
                10,
                5,
                Packet {
                    ptype: PacketType::Status,
                    timestamp_s: 5,
                    value_a: 3912,
                    lat_e7: COORD_UNKNOWN,
                    lon_e7: COORD_UNKNOWN,
                    value_b: FLAG_NO_NETWORK,
                },
            ),
        );
        // a record cut by a power loss
        dump[3 * RECORD_LEN] = 0x5A;
        let s = report(&dump).unwrap();
        assert!(
            s.contains("journal: 340 slots, 3 records, 336 empty, 1 damaged"),
            "{s}"
        );
        assert!(
            s.contains("  #7 boot 3 +120 s: 2026-06-09 10:13:20 UTC; FALL 640 ms, not cancelled (0); 43.1234567, 76.9000000; to app: sent"),
            "{s}"
        );
        assert!(
            s.contains("  #8 boot 3 +300 s: 2026-06-09 10:16:20 UTC (counted back later); FALL 640 ms, cancelled in time (1); no position; to app: not marked sent"),
            "{s}"
        );
        assert!(
            s.contains("  ... #9 missing (overwritten or damaged)"),
            "{s}"
        );
        assert_eq!(s.matches("missing").count(), 1, "{s}");
        assert!(
            s.contains("  #10 boot 4 +5 s: time unknown; STATUS 3912 mV, network not registered (flags 0x0001); no position; to app: not marked sent"),
            "{s}"
        );
        assert!(
            s.contains("sequence 7..10; 2 not marked sent to the app")
                && s.contains("records an event gets boot 5"),
            "{s}"
        );
        assert!(
            s.contains("records #0..#6 are not in the journal (overwritten or damaged)"),
            "{s}"
        );
    }

    #[test]
    fn status_network_flags() {
        let p = |flags| Packet {
            ptype: PacketType::Status,
            timestamp_s: 5,
            value_a: 3700,
            lat_e7: COORD_UNKNOWN,
            lon_e7: COORD_UNKNOWN,
            value_b: flags,
        };
        assert!(what(&p(0)).contains("network registered"));
        assert!(what(&p(FLAG_NETWORK_UNKNOWN)).contains("network unknown"));
    }

    #[test]
    fn broken_order_wider_gaps_and_odd_sizes() {
        let status = |seq: u32| {
            Record::new(
                1,
                seq,
                5,
                Packet {
                    ptype: PacketType::Status,
                    timestamp_s: 5,
                    value_a: 4000,
                    lat_e7: COORD_UNKNOWN,
                    lon_e7: COORD_UNKNOWN,
                    value_b: 0,
                },
            )
        };
        let mut dump = vec![0xFF; 4 * SECTOR];
        put(&mut dump, 0, &status(7));
        put(&mut dump, 1, &status(3));
        put(&mut dump, 2, &status(9));
        put(&mut dump, 3, &status(12));
        let s = report(&dump).unwrap();
        assert!(s.contains("order broken: #3 after #7"), "{s}");
        assert!(s.contains("  ... #10..#11 missing"), "{s}");
        assert!(!s.contains("warning:"), "{s}");
        let mut twice = vec![0xFF; 4 * SECTOR];
        put(&mut twice, 0, &status(5));
        put(&mut twice, 1, &status(5));
        put(&mut twice, 2, &status(6));
        let s = report(&twice).unwrap();
        assert!(s.contains("order broken: #5 after #5"), "{s}");
        let big = vec![0xFF; 8 * SECTOR];
        assert!(
            report(&big)
                .unwrap()
                .contains("warning: the belt's journal partition")
        );
    }

    #[test]
    fn an_empty_journal_and_bad_sizes() {
        let s = report(&vec![0xFF; 4 * SECTOR]).unwrap();
        assert!(
            s.contains("journal: 340 slots, 0 records, 340 empty, 0 damaged"),
            "{s}"
        );
        assert!(!s.contains("sequence"), "{s}");
        for len in [0, SECTOR, 4 * SECTOR + 1] {
            let err = report(&vec![0xFF; len]).unwrap_err();
            assert!(err.contains("not a journal copy"), "{len}: {err}");
        }
    }
}
