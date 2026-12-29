//! How phones and computers in the network find the goggles: a service, for every plugin that offers one (AirPlay, the web page,
//! Recordings share), and the addresses `goggles.local` and `<name>.local`, for the plugin that makes the network.

pub mod announce;
mod direct;
pub mod hosts;
pub mod mdns;
pub mod names;
mod pace;
pub mod subnet;
#[cfg(test)]
mod testing;
