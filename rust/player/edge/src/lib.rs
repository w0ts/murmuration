//! The player's hardware edge: DJI's decoder, display and 2D engine, DJI's libavcodec for the small pictures, and what only the
//! system offers. All of the player's unsafe code is here, each block with its reason.

pub mod engine;
pub mod goggles;
pub mod hal;
pub mod here;
pub mod lease;
pub mod library;
pub mod shapes;
pub mod signals;
pub mod soft;
