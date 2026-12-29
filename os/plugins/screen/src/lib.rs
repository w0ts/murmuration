//! For plugins that take the goggles' whole screen, so far AirPlay and PC display. They have the same rules about aircraft
//! ([`Guard`], [`Blocked`]) and share one program that has the decoder and the screen ([`Bridge`]). It runs once: who comes
//! second is told who has it.

mod blocked;
mod bridge;
mod guard;
#[cfg(feature = "testing")]
pub mod testing;

pub use blocked::Blocked;
pub use bridge::{Bridge, Program};
pub use guard::{Guard, Question};
