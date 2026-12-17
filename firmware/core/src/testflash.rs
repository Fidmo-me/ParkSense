// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-17); the team must review it.
//! Test-only flash in RAM, shared by the `flashlog` and `delivery` tests.

use crate::flashlog::Flash;
use crate::journal::RECORD_LEN;

/// Small sectors keep the tests short: 3 records per sector, 32 bytes left over.
pub(crate) const SECTOR: usize = 3 * RECORD_LEN + 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PowerCut;

/// RAM flash that behaves like NOR: writes AND the bits, erase sets 0xFF. `budget` counts
/// bytes that may still be written or erased before a simulated power loss.
pub(crate) struct RamFlash {
    pub(crate) mem: Vec<u8>,
    sectors: usize,
    pub(crate) budget: Option<usize>,
}

impl RamFlash {
    pub(crate) fn new(sectors: usize) -> Self {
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
