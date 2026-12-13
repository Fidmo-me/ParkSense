//! Hardware-independent logic shared by the wearable and the station.
//! Everything here must build with `no_std` and be testable on a laptop.

#![cfg_attr(not(test), no_std)]

pub mod alarm;
pub mod balance;
pub mod modem;
pub mod proto;
pub mod steps;
