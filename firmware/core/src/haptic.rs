// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review it.
//! DRV2605L haptic driver: the register writes, without the bus. The firmware sends each
//! `(register, value)` pair over I2C to [`ADDRESS`].
//!
//! Source: TI datasheet SLOS854D, read by an AI subagent on 2026-12-19 from text extracted out of
//! the PDF (no human has opened it yet). Section numbers are the datasheet's.
//!
//! Setup for the bought motor (BOM item 12, 3 V ERM, open loop): ROM library B (3 V rated,
//! 3 V overdrive), internal trigger. ERM and open loop are the power-on defaults (register map:
//! FEEDBACK_CONTROL 0x36 has N_ERM_LRA = 0, CONTROL3 0xA0 has ERM_OPEN_LOOP = 1), so they are
//! not written. The overdrive clamp (`OD_CLAMP`) keeps its default too (0x8C, about 3 V by the
//! reviewer's reading of a garbled formula). NOT VERIFIED on the board, including whether
//! library B suits the motor.
//!
//! The EN pin must be high for the chip to take I2C reads and writes; with EN low it still
//! ACKs its address, so writes look fine but do nothing (EN pin section). On the bought
//! breakout it may be tied high already: NOT VERIFIED. [`is_drv2605l`] on the STATUS register
//! catches this at boot, and [`play`] leaves standby every time in case the chip reset
//! (a supply dip puts it back to its power-on state, standby included).

/// 7-bit I2C address (SLOS854D, I2C section; the reviewer found it in the extracted text too,
/// no human has checked the PDF).
pub const ADDRESS: u8 = 0x5A;

/// STATUS register (8.6.1): bits 7..5 DEVICE_ID, bits 4 and 2 reserved (read as 0), bit 3
/// DIAG_RESULT, bit 1 OVER_TEMP, bit 0 OC_DETECT.
pub const REG_STATUS: u8 = 0x00;
/// MODE register (8.6.2, Table 5): bits 2..0 mode, bit 6 STANDBY, bit 7 DEV_RESET.
pub const REG_MODE: u8 = 0x01;
/// LIBRARY_SEL (8.6.4): bits 2..0 library.
pub const REG_LIBRARY: u8 = 0x03;
/// First waveform sequencer slot; slots run to 0x0B (8.6.5, Table 8).
pub const REG_WAVESEQ1: u8 = 0x04;
/// GO (8.6.6, Table 9): bit 0 starts the sequence and clears itself when it ends.
pub const REG_GO: u8 = 0x0C;

/// MODE value: internal trigger (start with GO), out of standby.
const MODE_INTERNAL_TRIGGER: u8 = 0x00;
/// MODE bit: standby (set after power-up, 8.6.2).
const MODE_STANDBY: u8 = 1 << 6;
/// LIBRARY_SEL value for ROM library B: ERM, 3 V rated and overdrive (8.3.5.2, Table 1;
/// "2: TS2200 Library B" in the LIBRARY_SEL description of the extracted text).
const LIBRARY_B: u8 = 2;
/// DEVICE_ID of the DRV2605L (8.6.1: 3 = DRV2605, 4 = DRV2604, 6 = DRV2604L, 7 = DRV2605L).
const DEVICE_ID_DRV2605L: u8 = 7;
/// Reserved STATUS bits 4 and 2, which read as 0 (8.6.1, from the extracted text's table).
const STATUS_RESERVED: u8 = (1 << 4) | (1 << 2);
/// GO bit.
const GO: u8 = 0x01;

/// A ROM effect ID (12.1.2, Waveform Library Effects List, read from extracted text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// 1: Strong Click - 100%.
    StrongClick = 1,
    /// 48: Buzz 1 - 100%.
    Buzz = 48,
    /// 64: Transition Hum 1 - 100%.
    Hum = 64,
}

/// One register write.
pub type Write = (u8, u8);

/// Writes to run once after power-up: library B, then leave standby with internal trigger.
/// Write them in this order.
pub const INIT: [Write; 2] = [(REG_LIBRARY, LIBRARY_B), (REG_MODE, MODE_INTERNAL_TRIGGER)];

/// Whether a STATUS byte read from [`REG_STATUS`] comes from a DRV2605L: the device ID and
/// the reserved bits at 0. The reserved bits matter: with EN low the chip does not drive SDA
/// and the read most likely gives 0xFF, whose top three bits look like ID 7.
pub const fn is_drv2605l(status: u8) -> bool {
    status >> 5 == DEVICE_ID_DRV2605L && status & STATUS_RESERVED == 0
}

/// Writes that play `effect` once: leave standby (the chip may have reset since [`INIT`]),
/// fill slot 1, end the sequence in slot 2, then GO.
pub const fn play(effect: Effect) -> [Write; 4] {
    [
        (REG_MODE, MODE_INTERNAL_TRIGGER),
        (REG_WAVESEQ1, effect as u8),
        (REG_WAVESEQ1 + 1, 0),
        (REG_GO, GO),
    ]
}

/// Write that puts the chip back in standby (lowest current with EN high). Setting it stops a
/// playing effect at once, so do not send it right after [`play`]. Not used yet.
pub const STANDBY: Write = (REG_MODE, MODE_STANDBY);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_selects_library_b_and_leaves_standby_last() {
        // MODE goes last: the chip starts in standby and is configured before it wakes.
        assert_eq!(INIT, [(0x03, 2), (0x01, 0x00)]);
    }

    #[test]
    fn play_leaves_standby_fills_one_slot_ends_the_sequence_and_goes() {
        assert_eq!(
            play(Effect::Buzz),
            [(0x01, 0x00), (0x04, 48), (0x05, 0), (0x0C, 1)]
        );
        assert_eq!(play(Effect::StrongClick)[1], (0x04, 1));
        assert_eq!(play(Effect::Hum)[1], (0x04, 64));
    }

    #[test]
    fn status_identifies_only_the_drv2605l() {
        assert!(is_drv2605l(0xE0), "power-on STATUS of a DRV2605L");
        assert!(is_drv2605l(0xE1), "OC_DETECT flag set");
        assert!(
            is_drv2605l(0xEB),
            "DIAG_RESULT, OVER_TEMP and OC_DETECT set"
        );
        assert!(!is_drv2605l(0xF0), "reserved bit 4 set");
        assert!(!is_drv2605l(0xE4), "reserved bit 2 set");
        assert!(!is_drv2605l(0x60), "DRV2605");
        assert!(!is_drv2605l(0xC0), "DRV2604L");
        assert!(!is_drv2605l(0x00), "nothing read");
        assert!(!is_drv2605l(0xFF), "bus floating high");
    }

    #[test]
    fn standby_sets_only_the_standby_bit() {
        assert_eq!(STANDBY, (0x01, 0x40));
    }
}
