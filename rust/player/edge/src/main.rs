//! home_player on the goggles.

use home_player_edge::goggles::Goggles;
use home_player_edge::here::{start, System};

fn main() {
    start(Goggles::default(), System)
}
