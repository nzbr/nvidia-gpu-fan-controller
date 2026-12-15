use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64};

pub type Temperature = u32;
pub type AtomicTemperature = AtomicU32;

pub type Speed = u8;
pub type AtomicSpeed = AtomicU8;

pub type Tach = u64;
pub type AtomicTach = AtomicU64;
