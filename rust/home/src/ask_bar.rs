//! A question that leaves the picture free: it lies where the bar does.

use home_ui::{Canvas, Font, HEIGHT, WIDTH};

use crate::bar::{H, W, X, Y};
use crate::kit::{area, center, text, tile, DIM, TEXT};
use crate::panel::GROUND;
use crate::run_page::picture;

/// The first answer is the one that changes nothing
pub fn draw(c: &mut impl Canvas, title: &str, color: u32, sub: &str, words: [&str; 2], sel: i32) {
    if cfg!(target_os = "android") {
        c.wipe([0, 0, WIDTH, HEIGHT]);
    } else {
        picture(c); // the simulator has none below
    }
    c.rect(X, Y, W, H, 28, GROUND);
    text(c, Font::Strong, X + 40, Y + 44, 960, title, color);
    text(c, Font::Small, X + 40, Y + 116, 960, sub, DIM);
    for (i, word) in (0..).zip(words) {
        let b = area(X + 1040 + i * 330, Y + 76, 310, 76);
        tile(c, b, 20, sel == i);
        center(c, Font::Small, b, word, TEXT);
    }
}
