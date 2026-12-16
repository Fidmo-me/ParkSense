//! Hardware-independent logic of the wearable belt module.
//! Everything here must build with `no_std` and be testable on a laptop.

#![cfg_attr(not(test), no_std)]

pub mod alarm;
pub mod flashlog;
pub mod imu;
pub mod incident;
pub mod journal;
pub mod modem;
pub mod power;
pub mod proto;
pub mod psml;
pub mod timewait;
pub mod window;
