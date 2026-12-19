// AI-DRAFT: written by an AI assistant; the team must review and understand it before use.
//! BLE packet format shared by the belt module and the app.
//!
//! Fixed 22 bytes, little-endian. The same layout is implemented in
//! TypeScript in the PWA; see `firmware/core/PROTOCOL.md` for the table and
//! the golden vectors that both implementations must reproduce byte for byte.
//!
//! ```text
//! off  size  field
//!   0  u8    version (= 1)
//!   1  u8    type (1 FALL, 2 FOG, 5 STATUS; 3 and 4 are reserved)
//!   2  u32   timestamp_s (unix seconds; before 2026-01-01 = unknown, see `event_timestamp`)
//!   6  u32   value_a
//!  10  i32   lat_e7  (0x7FFFFFFF = unknown)
//!  14  i32   lon_e7  (0x7FFFFFFF = unknown)
//!  18  u16   value_b
//!  20  u16   crc16 of bytes 0..20, CRC-16/CCITT-FALSE
//! ```

use crate::modem::MIN_PLAUSIBLE_UNIX_S;

/// Total packet length in bytes.
pub const PACKET_LEN: usize = 22;
/// Number of bytes covered by the CRC (everything before the CRC field).
pub const PAYLOAD_LEN: usize = PACKET_LEN - 2;
/// Protocol version written by `encode` and required by `decode`.
pub const VERSION: u8 = 1;
/// Marker for "coordinate unknown" in `lat_e7` / `lon_e7`.
pub const COORD_UNKNOWN: i32 = 0x7FFF_FFFF;

/// Length of the first fragment: header `0x00` + the first 19 packet bytes. It fills the 20 bytes
/// one notification carries at the default ATT MTU of 23 (decision 2, fallback mode).
pub const FIRST_FRAGMENT_LEN: usize = 20;
/// Length of the second fragment: header `0x01` + the last 3 packet bytes.
pub const SECOND_FRAGMENT_LEN: usize = 4;
/// Packet bytes carried by the first fragment.
const FIRST_PART: usize = FIRST_FRAGMENT_LEN - 1;
const _: () = assert!(FIRST_PART + SECOND_FRAGMENT_LEN - 1 == PACKET_LEN);

/// Split an encoded packet into two fragments for a link whose MTU is below 25 (decision 2).
///
/// The receiver tells the modes apart by length: a whole packet is always 22 bytes, fragments
/// are 20 and 4. The packet itself, CRC included, does not change. Halves of two different
/// packets usually fail the CRC, but not always (CRC-16 misses about 1 in 65536): the belt always
/// restarts a record from the first fragment, so this needs a lost first fragment in the app.
pub fn split(packet: &[u8; PACKET_LEN]) -> ([u8; FIRST_FRAGMENT_LEN], [u8; SECOND_FRAGMENT_LEN]) {
    let mut first = [0u8; FIRST_FRAGMENT_LEN];
    first[1..].copy_from_slice(&packet[..FIRST_PART]);
    let mut second = [0x01u8; SECOND_FRAGMENT_LEN];
    second[1..].copy_from_slice(&packet[FIRST_PART..]);
    (first, second)
}

/// `timestamp_s` of an event (decision 30). `clock`: unix time of the event if the belt has a
/// clock; `uptime_s`: seconds from power-on to the event.
///
/// Without a plausible clock the uptime is sent. Readers treat everything before
/// [`MIN_PLAUSIBLE_UNIX_S`] as "time unknown" ([`Packet::has_time`]), and the uptime keeps two
/// otherwise equal events from becoming byte-identical packets, which the app drops.
pub const fn event_timestamp(clock: Option<u32>, uptime_s: u32) -> u32 {
    match clock {
        Some(unix_s) if unix_s >= MIN_PLAUSIBLE_UNIX_S => unix_s,
        _ if uptime_s < MIN_PLAUSIBLE_UNIX_S => uptime_s,
        _ => MIN_PLAUSIBLE_UNIX_S - 1,
    }
}

/// Packet type (byte 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PacketType {
    /// `value_a` = duration_ms, `value_b` = [`FallCancel`].
    FallEvent = 1,
    /// `value_a` = duration_ms, `value_b` = 0 until the team decides what the button does during
    /// freezing (decision 31).
    FogEvent = 2,
    // 3 and 4 were the rehab station results (station removed on 2026-12-14).
    // They stay reserved and are rejected as `UnknownType`; do not reuse them.
    /// `value_a` = battery_mv, `value_b` = flags.
    Status = 5,
}

impl PacketType {
    /// Parse the wire value; `None` for unknown types.
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::FallEvent),
            2 => Some(Self::FogEvent),
            5 => Some(Self::Status),
            _ => None,
        }
    }
}

/// "I'm OK" in a fall record: `value_b` of [`PacketType::FallEvent`] (decision 31).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum FallCancel {
    /// The button was not pressed: the belt tried to call for help. NOT proof that the SMS or the
    /// call went through.
    NotCancelled = 0,
    /// Cancelled before anything could reach the relative.
    InTime = 1,
    /// Cancelled when the alarm SMS or the call may already have reached the relative.
    AfterAlarm = 2,
    /// The belt restarted during the alarm, so the outcome is not known: the alarm SMS or the
    /// call may or may not have gone out (decision 41, the draft record of a fall).
    Unknown = 3,
}

/// Decoded packet. The meaning of `value_a` / `value_b` depends on `ptype`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packet {
    pub ptype: PacketType,
    pub timestamp_s: u32,
    pub value_a: u32,
    pub lat_e7: i32,
    pub lon_e7: i32,
    pub value_b: u16,
}

/// Why a buffer was rejected by `decode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// Buffer is not exactly `PACKET_LEN` bytes.
    WrongLength,
    /// Byte 0 is not `VERSION`.
    WrongVersion,
    /// Version and CRC are fine, but the type byte is not 1, 2 or 5.
    UnknownType,
    /// CRC-16 does not match bytes 0..20.
    BadCrc,
}

/// CRC-16/CCITT-FALSE: poly 0x1021, init 0xFFFF, no reflection, no xorout.
/// Check value for ASCII "123456789" is 0x29B1.
pub fn crc16_ccitt_false(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

impl Packet {
    /// Both coordinates are known (neither equals `COORD_UNKNOWN`).
    pub const fn has_position(&self) -> bool {
        self.lat_e7 != COORD_UNKNOWN && self.lon_e7 != COORD_UNKNOWN
    }

    /// `timestamp_s` is a real time, not an uptime ([`event_timestamp`]) or a clock never set.
    pub const fn has_time(&self) -> bool {
        self.timestamp_s >= MIN_PLAUSIBLE_UNIX_S
    }

    /// Serialise to the 22-byte wire format (version and CRC are filled in).
    pub fn encode(&self) -> [u8; PACKET_LEN] {
        let mut buf = [0u8; PACKET_LEN];
        buf[0] = VERSION;
        buf[1] = self.ptype as u8;
        buf[2..6].copy_from_slice(&self.timestamp_s.to_le_bytes());
        buf[6..10].copy_from_slice(&self.value_a.to_le_bytes());
        buf[10..14].copy_from_slice(&self.lat_e7.to_le_bytes());
        buf[14..18].copy_from_slice(&self.lon_e7.to_le_bytes());
        buf[18..20].copy_from_slice(&self.value_b.to_le_bytes());
        let crc = crc16_ccitt_false(&buf[..PAYLOAD_LEN]);
        buf[20..22].copy_from_slice(&crc.to_le_bytes());
        buf
    }

    /// Parse and validate a packet.
    ///
    /// Check order: length, version, CRC, type. The CRC is checked before the
    /// type so that a corrupted type byte is reported as `BadCrc`, and
    /// `UnknownType` means "intact packet with a type this build does not know".
    pub fn decode(buf: &[u8]) -> Result<Self, DecodeError> {
        if buf.len() != PACKET_LEN {
            return Err(DecodeError::WrongLength);
        }
        if buf[0] != VERSION {
            return Err(DecodeError::WrongVersion);
        }
        let stored = u16::from_le_bytes([buf[20], buf[21]]);
        if stored != crc16_ccitt_false(&buf[..PAYLOAD_LEN]) {
            return Err(DecodeError::BadCrc);
        }
        let ptype = PacketType::from_u8(buf[1]).ok_or(DecodeError::UnknownType)?;
        Ok(Self {
            ptype,
            timestamp_s: u32::from_le_bytes([buf[2], buf[3], buf[4], buf[5]]),
            value_a: u32::from_le_bytes([buf[6], buf[7], buf[8], buf[9]]),
            lat_e7: i32::from_le_bytes([buf[10], buf[11], buf[12], buf[13]]),
            lon_e7: i32::from_le_bytes([buf[14], buf[15], buf[16], buf[17]]),
            value_b: u16::from_le_bytes([buf[18], buf[19]]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Golden vector shared with the TypeScript implementation.
    const FALL_HEX: &str = "010100d2496b94110000072cdb20ea97711600001eda";
    /// Golden vector shared with the TypeScript implementation.
    const STATUS_HEX: &str = "010564d2496b1e0f0000ffffff7fffffff7f00000c77";
    /// Golden vector shared with the TypeScript implementation: no clock, 125 s after power-on.
    const FALL_NO_TIME_HEX: &str = "01017d00000094110000ffffff7fffffff7f0000dde5";
    /// Golden vector shared with the TypeScript implementation: cancelled after the alarm.
    const FALL_AFTER_ALARM_HEX: &str = "010100d2496b94110000072cdb20ea97711602007cbc";

    #[test]
    fn golden_fragments() {
        // Fragment vectors from PROTOCOL.md, the same hex is tested in TypeScript.
        for (packet, first, second) in [
            (
                FALL_HEX,
                "00010100d2496b94110000072cdb20ea97711600",
                "01001eda",
            ),
            (
                STATUS_HEX,
                "00010564d2496b1e0f0000ffffff7fffffff7f00",
                "01000c77",
            ),
        ] {
            let (a, b) = split(&hex_to_bytes(packet));
            let hex = |x: &[u8]| x.iter().map(|b| format!("{b:02x}")).collect::<String>();
            assert_eq!(hex(&a), first);
            assert_eq!(hex(&b), second);
        }
    }

    #[test]
    fn fragments_rejoin_to_the_packet() {
        let packet = hex_to_bytes(FALL_AFTER_ALARM_HEX);
        let (a, b) = split(&packet);
        assert_eq!((a[0], b[0]), (0x00, 0x01));
        let joined: Vec<u8> = a[1..].iter().chain(&b[1..]).copied().collect();
        assert_eq!(joined, packet);
        assert_ne!(a.len(), PACKET_LEN);
        assert_ne!(b.len(), PACKET_LEN);
    }

    fn hex_to_bytes(s: &str) -> [u8; PACKET_LEN] {
        assert_eq!(s.len(), PACKET_LEN * 2);
        let mut out = [0u8; PACKET_LEN];
        for (i, b) in out.iter_mut().enumerate() {
            *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap();
        }
        out
    }

    fn fall_packet() -> Packet {
        Packet {
            ptype: PacketType::FallEvent,
            timestamp_s: 1_800_000_000,
            value_a: 4500,
            lat_e7: 551_234_567,
            lon_e7: 376_543_210,
            value_b: 0,
        }
    }

    fn status_packet() -> Packet {
        Packet {
            ptype: PacketType::Status,
            timestamp_s: 1_800_000_100,
            value_a: 3870,
            lat_e7: COORD_UNKNOWN,
            lon_e7: COORD_UNKNOWN,
            value_b: 0,
        }
    }

    #[test]
    fn crc_check_value() {
        assert_eq!(crc16_ccitt_false(b"123456789"), 0x29B1);
    }

    #[test]
    fn crc_of_empty_is_init() {
        assert_eq!(crc16_ccitt_false(&[]), 0xFFFF);
    }

    #[test]
    fn golden_fall_encode() {
        assert_eq!(fall_packet().encode(), hex_to_bytes(FALL_HEX));
    }

    #[test]
    fn golden_fall_decode() {
        assert_eq!(Packet::decode(&hex_to_bytes(FALL_HEX)), Ok(fall_packet()));
    }

    #[test]
    fn golden_status_encode() {
        assert_eq!(status_packet().encode(), hex_to_bytes(STATUS_HEX));
    }

    #[test]
    fn golden_status_decode() {
        let p = Packet::decode(&hex_to_bytes(STATUS_HEX)).unwrap();
        assert_eq!(p, status_packet());
        assert!(!p.has_position());
    }

    #[test]
    fn golden_fall_without_time() {
        let p = Packet {
            timestamp_s: event_timestamp(None, 125),
            lat_e7: COORD_UNKNOWN,
            lon_e7: COORD_UNKNOWN,
            ..fall_packet()
        };
        assert_eq!(p.encode(), hex_to_bytes(FALL_NO_TIME_HEX));
        assert_eq!(Packet::decode(&hex_to_bytes(FALL_NO_TIME_HEX)), Ok(p));
        assert!(!p.has_time());
    }

    #[test]
    fn golden_fall_cancelled_after_the_alarm() {
        let p = Packet {
            value_b: FallCancel::AfterAlarm as u16,
            ..fall_packet()
        };
        assert_eq!(p.encode(), hex_to_bytes(FALL_AFTER_ALARM_HEX));
        assert_eq!(Packet::decode(&hex_to_bytes(FALL_AFTER_ALARM_HEX)), Ok(p));
    }

    #[test]
    fn a_known_clock_is_used_as_is() {
        assert_eq!(event_timestamp(Some(1_800_000_000), 125), 1_800_000_000);
        assert_eq!(event_timestamp(Some(1_767_225_600), 125), 1_767_225_600);
    }

    #[test]
    fn without_a_clock_the_uptime_is_sent() {
        assert_eq!(event_timestamp(None, 0), 0);
        assert_eq!(event_timestamp(None, 125), 125);
        // a clock that nobody set (2004) is no clock
        assert_eq!(event_timestamp(Some(1_072_915_200), 125), 125);
        assert_eq!(event_timestamp(Some(1_767_225_599), 125), 125);
    }

    #[test]
    fn an_uptime_never_looks_like_a_real_time() {
        assert_eq!(event_timestamp(None, 1_767_225_600), 1_767_225_599);
        assert_eq!(event_timestamp(None, u32::MAX), 1_767_225_599);
    }

    #[test]
    fn equal_falls_without_a_clock_stay_different_packets() {
        // the app drops byte-identical packets (decision 14)
        let at = |uptime_s| Packet {
            timestamp_s: event_timestamp(None, uptime_s),
            lat_e7: COORD_UNKNOWN,
            lon_e7: COORD_UNKNOWN,
            ..fall_packet()
        };
        assert_ne!(at(125).encode(), at(126).encode());
        assert!(!at(125).has_time());
    }

    #[test]
    fn time_before_2026_is_unknown() {
        let at = |timestamp_s| Packet {
            timestamp_s,
            ..fall_packet()
        };
        assert!(!at(0).has_time());
        assert!(!at(1_072_915_200).has_time()); // 2004-01-01: a clock nobody set
        assert!(!at(1_767_225_599).has_time());
        assert!(at(1_767_225_600).has_time()); // 2026-01-01T00:00:00Z
        assert!(at(1_800_000_000).has_time());
    }

    #[test]
    fn fall_cancel_wire_values() {
        // 0 and 1 keep their meaning from before decision 31
        assert_eq!(FallCancel::NotCancelled as u16, 0);
        assert_eq!(FallCancel::InTime as u16, 1);
        assert_eq!(FallCancel::AfterAlarm as u16, 2);
        assert_eq!(FallCancel::Unknown as u16, 3);
    }

    #[test]
    fn golden_crc_bytes_are_little_endian() {
        // FALL vector ends with "1eda": CRC value is 0xDA1E, low byte first.
        let b = hex_to_bytes(FALL_HEX);
        assert_eq!(crc16_ccitt_false(&b[..PAYLOAD_LEN]), 0xDA1E);
        assert_eq!((b[20], b[21]), (0x1E, 0xDA));
        // STATUS vector ends with "0c77": CRC value is 0x770C.
        let b = hex_to_bytes(STATUS_HEX);
        assert_eq!(crc16_ccitt_false(&b[..PAYLOAD_LEN]), 0x770C);
    }

    #[test]
    fn fall_packet_has_position() {
        assert!(fall_packet().has_position());
    }

    #[test]
    fn round_trip_all_types_and_extremes() {
        let types = [
            PacketType::FallEvent,
            PacketType::FogEvent,
            PacketType::Status,
        ];
        for ptype in types {
            for p in [
                Packet {
                    ptype,
                    timestamp_s: 0,
                    value_a: 0,
                    lat_e7: 0,
                    lon_e7: 0,
                    value_b: 0,
                },
                Packet {
                    ptype,
                    timestamp_s: u32::MAX,
                    value_a: u32::MAX,
                    lat_e7: i32::MIN,
                    lon_e7: i32::MAX,
                    value_b: u16::MAX,
                },
                Packet {
                    ptype,
                    timestamp_s: 1_700_000_000,
                    value_a: 12_345,
                    lat_e7: -900_000_000,
                    lon_e7: -1_800_000_000,
                    value_b: 1,
                },
            ] {
                assert_eq!(Packet::decode(&p.encode()), Ok(p));
            }
        }
    }

    #[test]
    fn rejects_wrong_length() {
        let good = hex_to_bytes(FALL_HEX);
        assert_eq!(Packet::decode(&[]), Err(DecodeError::WrongLength));
        assert_eq!(Packet::decode(&good[..21]), Err(DecodeError::WrongLength));
        let mut long = [0u8; PACKET_LEN + 1];
        long[..PACKET_LEN].copy_from_slice(&good);
        assert_eq!(Packet::decode(&long), Err(DecodeError::WrongLength));
    }

    /// Re-seal a mutated buffer with a correct CRC so only the field under
    /// test is invalid.
    fn reseal(buf: &mut [u8; PACKET_LEN]) {
        let crc = crc16_ccitt_false(&buf[..PAYLOAD_LEN]);
        buf[20..22].copy_from_slice(&crc.to_le_bytes());
    }

    #[test]
    fn rejects_wrong_version_even_with_valid_crc() {
        for v in [0u8, 2, 255] {
            let mut b = hex_to_bytes(FALL_HEX);
            b[0] = v;
            reseal(&mut b);
            assert_eq!(Packet::decode(&b), Err(DecodeError::WrongVersion));
        }
    }

    #[test]
    fn rejects_unknown_type_with_valid_crc() {
        for t in [0u8, 3, 4, 6, 7, 128, 255] {
            let mut b = hex_to_bytes(FALL_HEX);
            b[1] = t;
            reseal(&mut b);
            assert_eq!(Packet::decode(&b), Err(DecodeError::UnknownType));
        }
    }

    #[test]
    fn corrupted_type_without_reseal_is_bad_crc() {
        let mut b = hex_to_bytes(FALL_HEX);
        b[1] = 99;
        assert_eq!(Packet::decode(&b), Err(DecodeError::BadCrc));
    }

    #[test]
    fn flipping_any_byte_is_rejected() {
        for hex in [FALL_HEX, STATUS_HEX] {
            let good = hex_to_bytes(hex);
            for i in 0..PACKET_LEN {
                for mask in [0x01u8, 0x80, 0xFF] {
                    let mut b = good;
                    b[i] ^= mask;
                    assert!(
                        Packet::decode(&b).is_err(),
                        "byte {i} mask {mask:#04x} was accepted"
                    );
                }
            }
        }
    }

    #[test]
    fn flipping_payload_byte_gives_expected_error_class() {
        let good = hex_to_bytes(FALL_HEX);
        // byte 0 -> version, bytes 1..22 -> CRC mismatch
        let mut b = good;
        b[0] ^= 0xFF;
        assert_eq!(Packet::decode(&b), Err(DecodeError::WrongVersion));
        for i in 1..PACKET_LEN {
            let mut b = good;
            b[i] ^= 0xFF;
            assert_eq!(Packet::decode(&b), Err(DecodeError::BadCrc), "byte {i}");
        }
    }

    #[test]
    fn packet_type_from_u8() {
        assert_eq!(PacketType::from_u8(1), Some(PacketType::FallEvent));
        assert_eq!(PacketType::from_u8(5), Some(PacketType::Status));
        assert_eq!(PacketType::from_u8(0), None);
        assert_eq!(PacketType::from_u8(3), None);
        assert_eq!(PacketType::from_u8(4), None);
        assert_eq!(PacketType::from_u8(6), None);
    }
}
