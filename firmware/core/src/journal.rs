// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-17); the team must review and understand it before use.
//! One record of the belt's event journal in flash memory (decision 33).
//!
//! The record is written once when the event happens. Later only two things change, and both
//! are written into bytes that were left erased (0xFF), because NOR flash can turn 1 bits into 0
//! without erasing a whole sector but not the other way round:
//! - the "sent" mark, after the event packet went to the app;
//! - the backfilled time (decisions 30 and 34), stored with its bitwise complement so that a
//!   write cut short by a power loss is seen as "no time" instead of a wrong time.
//!
//! Neither of them is covered by the record CRC, since they change after the CRC is written.
//!
//! ```text
//! off  size  field
//!   0  u8    magic (0x5A)
//!   1  u8    version (= 1)
//!   2  u16   boot number (which power-on wrote the record)
//!   4  u32   sequence number (grows by one per record, never reused)
//!   8  u32   event uptime, seconds from that power-on to the event
//!  12  [22]  event packet in the BLE format (`proto`), with its own CRC
//!  34  u16   CRC-16/CCITT-FALSE of bytes 0..34
//!  36  u8    sent mark: 0xFF not sent, anything else sent
//!  37  [3]   reserved, 0xFF
//!  40  u32   backfilled unix time, 0xFFFFFFFF = none
//!  44  u32   bitwise complement of bytes 40..44
//! ```
//!
//! Little-endian, like the BLE packet. Layout proposed by the AI and approved by the team on
//! 2026-12-17 (decision 35).

use crate::modem::MIN_PLAUSIBLE_UNIX_S;
use crate::proto::{PACKET_LEN, Packet, crc16_ccitt_false};

/// Record length in bytes. Later marks are 1- and 8-byte writes at offsets 36 and 40, so the
/// flash must allow byte-granular writes (see `flashlog::Flash`).
pub const RECORD_LEN: usize = 48;
/// First byte of every written record.
pub const MAGIC: u8 = 0x5A;
/// Record format version written by `encode` and required by `decode`.
pub const VERSION: u8 = 1;
/// Offset of the sent mark: write [`SENT_MARK`] here once the packet went out.
pub const SENT_OFFSET: usize = 36;
/// Byte written at [`SENT_OFFSET`].
pub const SENT_MARK: [u8; 1] = [0x00];
/// Offset of the backfilled time: write [`time_mark`] here.
pub const TIME_OFFSET: usize = 40;

const PACKET_OFFSET: usize = 12;
const CRC_OFFSET: usize = PACKET_OFFSET + PACKET_LEN;

/// Decoded journal record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record {
    pub boot: u16,
    pub seq: u32,
    /// Seconds from power-on number `boot` to the event.
    pub event_s: u32,
    /// The event as recorded; its timestamp is the uptime if the time was unknown.
    pub packet: Packet,
    pub sent: bool,
    /// Time found later and counted back to the event, if any.
    pub unix_s: Option<u32>,
}

/// Why a slot did not hold a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// Buffer is not `RECORD_LEN` bytes.
    WrongLength,
    /// The whole slot is 0xFF: nothing was ever written here.
    Erased,
    /// Something was written, but the record is not intact (cut by a power loss, unknown
    /// version, bad CRC). Skip it.
    Corrupt,
}

/// Bytes to write at [`TIME_OFFSET`] for a backfilled `unix_s`.
pub fn time_mark(unix_s: u32) -> [u8; 8] {
    let mut m = [0u8; 8];
    m[..4].copy_from_slice(&unix_s.to_le_bytes());
    m[4..].copy_from_slice(&(!unix_s).to_le_bytes());
    m
}

fn u32_at(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

impl Record {
    /// A fresh record: not sent, no backfilled time.
    pub const fn new(boot: u16, seq: u32, event_s: u32, packet: Packet) -> Self {
        Self {
            boot,
            seq,
            event_s,
            packet,
            sent: false,
            unix_s: None,
        }
    }

    /// Bytes of the whole record, including the sent mark and the time.
    pub fn encode(&self) -> [u8; RECORD_LEN] {
        let mut b = [0xFF; RECORD_LEN];
        b[0] = MAGIC;
        b[1] = VERSION;
        b[2..4].copy_from_slice(&self.boot.to_le_bytes());
        b[4..8].copy_from_slice(&self.seq.to_le_bytes());
        b[8..12].copy_from_slice(&self.event_s.to_le_bytes());
        b[PACKET_OFFSET..CRC_OFFSET].copy_from_slice(&self.packet.encode());
        let crc = crc16_ccitt_false(&b[..CRC_OFFSET]);
        b[CRC_OFFSET..CRC_OFFSET + 2].copy_from_slice(&crc.to_le_bytes());
        if self.sent {
            b[SENT_OFFSET..SENT_OFFSET + 1].copy_from_slice(&SENT_MARK);
        }
        if let Some(unix_s) = self.unix_s {
            b[TIME_OFFSET..TIME_OFFSET + 8].copy_from_slice(&time_mark(unix_s));
        }
        b
    }

    pub fn decode(buf: &[u8]) -> Result<Self, ReadError> {
        if buf.len() != RECORD_LEN {
            return Err(ReadError::WrongLength);
        }
        if buf.iter().all(|&x| x == 0xFF) {
            return Err(ReadError::Erased);
        }
        let stored = u16::from_le_bytes([buf[CRC_OFFSET], buf[CRC_OFFSET + 1]]);
        if buf[0] != MAGIC || buf[1] != VERSION || stored != crc16_ccitt_false(&buf[..CRC_OFFSET]) {
            return Err(ReadError::Corrupt);
        }
        let packet =
            Packet::decode(&buf[PACKET_OFFSET..CRC_OFFSET]).map_err(|_| ReadError::Corrupt)?;
        let unix_s = u32_at(buf, TIME_OFFSET);
        let valid_time = u32_at(buf, TIME_OFFSET + 4) == !unix_s
            && unix_s != u32::MAX
            && unix_s >= MIN_PLAUSIBLE_UNIX_S;
        Ok(Self {
            boot: u16::from_le_bytes([buf[2], buf[3]]),
            seq: u32_at(buf, 4),
            event_s: u32_at(buf, 8),
            packet,
            sent: buf[SENT_OFFSET] != 0xFF,
            unix_s: valid_time.then_some(unix_s),
        })
    }

    /// The packet to send to the app: with the backfilled time, if there is one.
    pub fn packet_to_send(&self) -> Packet {
        match self.unix_s {
            Some(unix_s) => Packet {
                timestamp_s: unix_s,
                ..self.packet
            },
            None => self.packet,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{COORD_UNKNOWN, PacketType};

    const UNIX: u32 = 1_781_000_000;

    fn fog() -> Packet {
        Packet {
            ptype: PacketType::FogEvent,
            timestamp_s: 1234,
            value_a: 7,
            lat_e7: COORD_UNKNOWN,
            lon_e7: COORD_UNKNOWN,
            value_b: 0,
        }
    }

    fn rec() -> Record {
        Record::new(3, 0x0102_0304, 1234, fog())
    }

    #[test]
    fn layout_of_a_fresh_record() {
        let b = rec().encode();
        assert_eq!(b[0], MAGIC);
        assert_eq!(b[1], VERSION);
        assert_eq!(&b[2..4], &[3, 0]);
        assert_eq!(&b[4..8], &[4, 3, 2, 1]);
        assert_eq!(&b[8..12], &1234u32.to_le_bytes());
        assert_eq!(&b[12..34], &fog().encode());
        assert_eq!(&b[34..36], &crc16_ccitt_false(&b[..34]).to_le_bytes());
        // Everything that may be written later is still erased.
        assert!(b[36..].iter().all(|&x| x == 0xFF));
    }

    #[test]
    fn round_trip() {
        let mut r = rec();
        assert_eq!(Record::decode(&r.encode()), Ok(r));
        r.sent = true;
        r.unix_s = Some(UNIX);
        assert_eq!(Record::decode(&r.encode()), Ok(r));
    }

    #[test]
    fn marks_written_in_place_match_encode() {
        // What the firmware does in flash: write the fresh record, later write the marks.
        let mut b = rec().encode();
        b[SENT_OFFSET..SENT_OFFSET + 1].copy_from_slice(&SENT_MARK);
        b[TIME_OFFSET..TIME_OFFSET + 8].copy_from_slice(&time_mark(UNIX));
        let r = Record::decode(&b).unwrap();
        assert!(r.sent);
        assert_eq!(r.unix_s, Some(UNIX));
        assert_eq!(b, r.encode());
    }

    #[test]
    fn marks_only_clear_bits() {
        // NOR flash: a later write may only turn 1 into 0 in erased bytes.
        let fresh = rec().encode();
        let mut done = rec();
        done.sent = true;
        done.unix_s = Some(UNIX);
        let done = done.encode();
        for (a, b) in fresh.iter().zip(done.iter()) {
            assert_eq!(a & b, *b);
        }
    }

    #[test]
    fn erased_slot() {
        assert_eq!(Record::decode(&[0xFF; RECORD_LEN]), Err(ReadError::Erased));
    }

    #[test]
    fn wrong_length() {
        assert_eq!(
            Record::decode(&[0xFF; RECORD_LEN - 1]),
            Err(ReadError::WrongLength)
        );
        let mut long = [0u8; RECORD_LEN + 1];
        long[..RECORD_LEN].copy_from_slice(&rec().encode());
        assert_eq!(Record::decode(&long), Err(ReadError::WrongLength));
    }

    #[test]
    fn any_flipped_bit_in_the_crc_area_is_corrupt() {
        let b = rec().encode();
        for i in 0..CRC_OFFSET + 2 {
            for bit in 0..8 {
                let mut c = b;
                c[i] ^= 1 << bit;
                assert_eq!(
                    Record::decode(&c),
                    Err(ReadError::Corrupt),
                    "byte {i} bit {bit}"
                );
            }
        }
    }

    #[test]
    fn write_cut_short_is_corrupt() {
        // A cut at byte 35 is complete if the high CRC byte is 0xFF; not the case here.
        assert_ne!(rec().encode()[CRC_OFFSET + 1], 0xFF);
        // Power lost after the first n bytes: the rest stays erased.
        let b = rec().encode();
        for n in 1..CRC_OFFSET + 2 {
            let mut c = [0xFF; RECORD_LEN];
            c[..n].copy_from_slice(&b[..n]);
            assert_eq!(Record::decode(&c), Err(ReadError::Corrupt), "cut at {n}");
        }
    }

    #[test]
    fn other_version_is_corrupt() {
        let mut b = rec().encode();
        b[1] = 2;
        let crc = crc16_ccitt_false(&b[..34]).to_le_bytes();
        b[34..36].copy_from_slice(&crc);
        assert_eq!(Record::decode(&b), Err(ReadError::Corrupt));
    }

    #[test]
    fn other_magic_is_corrupt() {
        // Data of some other format that happens to carry a valid CRC.
        let mut b = rec().encode();
        b[0] = 0x00;
        let crc = crc16_ccitt_false(&b[..34]).to_le_bytes();
        b[34..36].copy_from_slice(&crc);
        assert_eq!(Record::decode(&b), Err(ReadError::Corrupt));
    }

    #[test]
    fn bad_inner_packet_is_corrupt() {
        // Outer CRC fine, inner packet broken: still not a usable record.
        let mut b = rec().encode();
        b[12] = 9; // packet version
        let crc = crc16_ccitt_false(&b[..34]).to_le_bytes();
        b[34..36].copy_from_slice(&crc);
        assert_eq!(Record::decode(&b), Err(ReadError::Corrupt));
    }

    #[test]
    fn any_written_sent_byte_means_sent() {
        // A cut write may leave some bits set; the packet may already be out, so do not
        // send it again (decision 34).
        let mut b = rec().encode();
        b[SENT_OFFSET] = 0xF7;
        assert!(Record::decode(&b).unwrap().sent);
    }

    #[test]
    fn half_written_time_is_none() {
        let mut b = rec().encode();
        b[TIME_OFFSET..TIME_OFFSET + 4].copy_from_slice(&UNIX.to_le_bytes());
        assert_eq!(Record::decode(&b).unwrap().unix_s, None);
        // Complement written but wrong.
        b[TIME_OFFSET + 4..TIME_OFFSET + 8].copy_from_slice(&(!UNIX ^ 1).to_le_bytes());
        assert_eq!(Record::decode(&b).unwrap().unix_s, None);
    }

    #[test]
    fn time_mark_layout() {
        let m = time_mark(UNIX);
        assert_eq!(&m[..4], &UNIX.to_le_bytes());
        assert_eq!(&m[4..], &(!UNIX).to_le_bytes());
    }

    #[test]
    fn implausible_time_is_none() {
        // 0xFFFFFFFF with complement 0 would pass the check; it is far in the future and also
        // the erased value, so it must not count as a time. Same for anything before 2026.
        let mut b = rec().encode();
        b[TIME_OFFSET..TIME_OFFSET + 8].copy_from_slice(&time_mark(u32::MAX));
        assert_eq!(Record::decode(&b).unwrap().unix_s, None);
        b = rec().encode();
        b[TIME_OFFSET..TIME_OFFSET + 8].copy_from_slice(&time_mark(MIN_PLAUSIBLE_UNIX_S - 1));
        assert_eq!(Record::decode(&b).unwrap().unix_s, None);
    }

    #[test]
    fn packet_to_send_uses_backfilled_time() {
        let mut r = rec();
        assert_eq!(r.packet_to_send(), fog());
        r.unix_s = Some(UNIX);
        let p = r.packet_to_send();
        assert_eq!(p.timestamp_s, UNIX);
        assert!(p.has_time());
        assert_eq!(
            Packet {
                timestamp_s: 1234,
                ..p
            },
            fog()
        );
    }
}
