//! home_player, without what only C offers: a recording from its file to the pictures that are shown, forwards, backwards
//! and at any speed; when it must not have the screen; and the small pictures for the list. The goggles' decoder and
//! display are behind `out::Screen`, the system behind `play::World`: both are in edge/.

mod back;
pub mod boxes;
pub mod enlarge;
pub mod first;
pub mod guard;
pub mod known;
pub mod mov;
mod movie;
pub mod out;
pub mod play;
pub mod pool;
pub mod preview;
pub mod show;
mod small;
pub mod source;
pub mod sps;
#[cfg(test)]
mod testing;
pub mod text;
pub mod track;
pub mod wishes;
