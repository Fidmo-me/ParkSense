//! Hardware-independent logic of the wearable belt module.
//! Everything here must build with `no_std` and be testable on a laptop.

#![cfg_attr(not(test), no_std)]

pub mod alarm;
pub mod atlink;
pub mod blelink;
pub mod delivery;
pub mod falljournal;
pub mod fallrecord;
pub mod flashlog;
pub mod haptic;
pub mod icm42688;
pub mod imu;
pub mod incident;
pub mod journal;
pub mod modem;
pub mod modemsupply;
pub mod netcheck;
pub mod power;
pub mod proto;
pub mod psml;
pub mod signal;
pub mod status;
#[cfg(test)]
mod testflash;
pub mod timewait;
pub mod window;
