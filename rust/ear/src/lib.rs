//! What is on the air? A few milliseconds of samples in, a list of transmitters out.
//!
//! Nothing here decodes, identifies or transmits. A digital signal is told by the length of its symbols (each begins with a copy of
//! its own end), analog video by its line sync pulses, Wi-Fi of either kind by its packets. See `listen::listen`; `round` is what
//! Home uses of it.
//! SPDX-License-Identifier: AGPL-3.0-or-later
pub mod analog;
pub mod fold;
pub mod hear;
pub mod listen;
pub mod num;
pub mod profile;
pub mod rhythm;
pub mod round;
#[cfg(feature = "sim")]
pub mod sim;
pub mod spectrum;
