// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-17); the team must review it.
//! On-board check of the event journal on the real `journal` partition.
//!
//! DESTRUCTIVE: erases the whole journal partition at the start, and again at the end on PASS.
//! Run on a test board only: `cargo run --example journal_check`.
//! Prints "journal_check: PASS" or panics with the failed step. After a failure the journal
//! keeps test records (Status packets, not falls); clear it before flashing the real firmware:
//! `espflash erase-region 0x310000 0x4000` (offset and size from partitions.csv).
//! Not covered: a power cut during an erase (decision 38); that needs pulling the battery.

use esp_idf_svc::sys::EspError;
use parksense_core::flashlog::{Flash, FlashLog};
use parksense_core::journal::{RECORD_LEN, SENT_OFFSET, TIME_OFFSET};
use parksense_core::proto::{Packet, PacketType, COORD_UNKNOWN};
use parksense_wearable::journal_flash::PartitionFlash;

const PLAUSIBLE_UNIX_S: u32 = 1_800_000_000; // 2027-01-15

/// A Status packet, so leftover test records can never show up as falls in the app.
fn packet(i: u32) -> Packet {
    Packet {
        ptype: PacketType::Status,
        timestamp_s: 0,
        value_a: i,
        lat_e7: COORD_UNKNOWN,
        lon_e7: COORD_UNKNOWN,
        value_b: 0,
    }
}

fn erase_all(flash: &mut PartitionFlash) -> Result<(), EspError> {
    for s in 0..flash.sectors() {
        flash.erase(s)?;
    }
    Ok(())
}

fn main() {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    let mut flash = PartitionFlash::open_journal().expect("open journal partition");
    let (sector, sectors) = (flash.sector_size(), flash.sectors());
    log::info!("journal partition: {sectors} sectors of {sector} bytes");
    assert_eq!(
        (sector, sectors),
        (4096, 4),
        "geometry differs from partitions.csv"
    );

    // 1. Erase reads back as 0xFF everywhere.
    erase_all(&mut flash).expect("erase");
    let mut buf = vec![0u8; sector];
    for s in 0..sectors {
        flash.read(s * sector, &mut buf).expect("read");
        assert!(buf.iter().all(|&b| b == 0xFF), "sector {s} not erased");
    }
    log::info!("1/5 erase: ok");

    // 2. Unaligned 1-byte and 8-byte writes, as the journal marks do, and NOR behaviour:
    // a second write can only clear more bits.
    flash.write(SENT_OFFSET + 1, &[0xA5]).expect("1-byte write");
    flash
        .write(TIME_OFFSET + 3, &[0x12; 8])
        .expect("8-byte write");
    flash.write(SENT_OFFSET + 1, &[0x0F]).expect("second write");
    let mut b = [0u8; 1];
    flash.read(SENT_OFFSET + 1, &mut b).unwrap();
    assert_eq!(b[0], 0xA5 & 0x0F, "second write did not AND the bits");
    let mut t = [0u8; 10];
    flash.read(TIME_OFFSET + 2, &mut t).unwrap();
    assert_eq!(
        t,
        [0xFF, 0x12, 0x12, 0x12, 0x12, 0x12, 0x12, 0x12, 0x12, 0xFF]
    );
    erase_all(&mut flash).expect("erase");
    log::info!("2/5 unaligned writes: ok");

    // 3. Append, mark, set time, reopen: the records survive.
    let mut log = FlashLog::open(flash).expect("open empty log");
    assert_eq!((log.next_seq(), log.next_boot()), (0, 0));
    let boot = log.next_boot();
    for i in 0..3 {
        assert_eq!(log.append(boot, 100 + i, packet(i)).expect("append"), i);
    }
    log.set_time(1, PLAUSIBLE_UNIX_S).expect("set_time");
    log.mark_sent(1).expect("mark_sent");
    let flash = log.into_inner();
    let mut log = FlashLog::open(flash).expect("reopen");
    assert_eq!((log.next_seq(), log.next_boot()), (3, 1));
    let r = log.find(1).expect("find 1");
    assert!(r.sent && r.unix_s == Some(PLAUSIBLE_UNIX_S) && r.event_s == 101);
    let r = log.find(2).expect("find 2");
    assert!(!r.sent && r.unix_s.is_none());
    log::info!("3/5 append and reopen: ok");

    // 4. Wrap around: write more than fits, the oldest sector is erased, order holds.
    let cap = log.capacity() as u32;
    let total = 3 + cap + 5;
    for i in 3..total {
        log.append(1, i, packet(i)).expect("append while wrapping");
    }
    let mut cursor = log.oldest();
    let mut seqs = Vec::new();
    while let Some(r) = log.next(&mut cursor).expect("read") {
        seqs.push(r.seq);
    }
    assert_eq!(seqs.last(), Some(&(total - 1)), "newest record missing");
    // The wrap erased sector 0 once, losing its first fill: seq 0 .. per_sector - 1.
    let per_sector = (sector / RECORD_LEN) as u32;
    assert_eq!(seqs.first(), Some(&per_sector), "wrong oldest record");
    assert!(
        seqs.windows(2).all(|w| w[1] == w[0] + 1),
        "records out of order"
    );
    assert!(
        seqs.len() as u32 > cap - per_sector,
        "lost more than one sector"
    );
    log::info!("4/5 wrap around: ok ({} of {cap} slots in use)", seqs.len());

    // 5. Reopen after wrapping continues with the next number.
    let flash = log.into_inner();
    let log = FlashLog::open(flash).expect("reopen after wrap");
    assert_eq!(log.next_seq(), total);
    let mut flash = log.into_inner();
    erase_all(&mut flash).expect("final erase");
    log::info!("5/5 reopen after wrap: ok");

    log::info!("journal_check: PASS (journal partition left erased)");
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
