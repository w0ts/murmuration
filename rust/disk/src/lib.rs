//! The files of the radio switch, under /data/tinkerglass. The receivers read and write them with radio_want.h and radio_obey.h
//! (mods/home/radio), so every byte is as it is there.

mod look;
mod radio;
mod text;
mod want;

pub use look::{Place, PLACES};
pub use radio::Radio;
pub use want::load as load_want;
