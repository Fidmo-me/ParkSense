// AI-DRAFT: written by an AI assistant; the team must review and understand it before use.
//! BLE packet format shared by the devices and the app.
//!
//! Fixed 22 bytes, little-endian. The same layout is implemented in
//! TypeScript in the PWA; see `firmware/core/PROTOCOL.md` for the table and
//! the golden vectors that both implementations must reproduce byte for byte.
//!
//! ```text
//! off  size  field
//!   0  u8    version (= 1)
//!   1  u8    type (1 FALL, 2 FOG, 3 BALANCE, 4 STEPS, 5 STATUS)
//!   2  u32   timestamp_s (unix seconds)
//!   6  u32   value_a
//!  10  i32   lat_e7  (0x7FFFFFFF = unknown)
//!  14  i32   lon_e7  (0x7FFFFFFF = unknown)
//!  18  u16   value_b
//!  20  u16   crc16 of bytes 0..20, CRC-16/CCITT-FALSE
//! ```

/// Total packet length in bytes.
pub const PACKET_LEN: usize = 22;
/// Number of bytes covered by the CRC (everything before the CRC field).
pub const PAYLOAD_LEN: usize = PACKET_LEN - 2;
/// Protocol version written by `encode` and required by `decode`.
pub const VERSION: u8 = 1;
/// Marker for "coordinate unknown" in `lat_e7` / `lon_e7`.
pub const COORD_UNKNOWN: i32 = 0x7FFF_FFFF;

/// Packet type (byte 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PacketType {
    /// `value_a` = duration_ms, `value_b` = 1 if the user cancelled, else 0.
    FallEvent = 1,
    /// `value_a` = duration_ms, `value_b` = 1 if the user cancelled, else 0.
    FogEvent = 2,
    /// `value_a` = sway_rms_um, `value_b` = score 0..100.
    BalanceResult = 3,
    /// `value_a` = mean_reaction_ms, `value_b` = score 0..100.
    StepsResult = 4,
    /// `value_a` = battery_mv, `value_b` = flags.
    Status = 5,
}

impl PacketType {
    /// Parse the wire value; `None` for unknown types.
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::FallEvent),
            2 => Some(Self::FogEvent),
            3 => Some(Self::BalanceResult),
            4 => Some(Self::StepsResult),
            5 => Some(Self::Status),
            _ => None,
        }
    }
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
    /// Version and CRC are fine, but the type byte is not 1..=5.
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
    const BALANCE_HEX: &str = "010364d2496b66080000ffffff7fffffff7f5700c055";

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

    fn balance_packet() -> Packet {
        Packet {
            ptype: PacketType::BalanceResult,
            timestamp_s: 1_800_000_100,
            value_a: 2150,
            lat_e7: COORD_UNKNOWN,
            lon_e7: COORD_UNKNOWN,
            value_b: 87,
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
    fn golden_balance_encode() {
        assert_eq!(balance_packet().encode(), hex_to_bytes(BALANCE_HEX));
    }

    #[test]
    fn golden_balance_decode() {
        let p = Packet::decode(&hex_to_bytes(BALANCE_HEX)).unwrap();
        assert_eq!(p, balance_packet());
        assert!(!p.has_position());
    }

    #[test]
    fn golden_crc_bytes_are_little_endian() {
        // FALL vector ends with "1eda": CRC value is 0xDA1E, low byte first.
        let b = hex_to_bytes(FALL_HEX);
        assert_eq!(crc16_ccitt_false(&b[..PAYLOAD_LEN]), 0xDA1E);
        assert_eq!((b[20], b[21]), (0x1E, 0xDA));
        // BALANCE vector ends with "c055": CRC value is 0x55C0.
        let b = hex_to_bytes(BALANCE_HEX);
        assert_eq!(crc16_ccitt_false(&b[..PAYLOAD_LEN]), 0x55C0);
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
            PacketType::BalanceResult,
            PacketType::StepsResult,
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
        for t in [0u8, 6, 7, 128, 255] {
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
        for hex in [FALL_HEX, BALANCE_HEX] {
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
        assert_eq!(PacketType::from_u8(6), None);
    }
}
