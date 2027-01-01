//! What the system offers in C alone, behind safe functions. No other crate has unsafe code.

/// Who has the SD card, and what to say of it. No unsafe code: here because Home and the services both have this crate
pub mod aside;
pub mod card;
pub mod frame;
mod libraries;
pub mod mdc;
pub mod right;
mod room;
pub mod spare;
pub mod tcp;
mod time;
pub mod udp;
pub mod wifi;

pub use room::left;
pub use time::{local_time, LocalTime};
