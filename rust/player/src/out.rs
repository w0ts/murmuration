//! The decoder and the screen, as the player sees them. Nothing here waits, but opening and closing; when something has
//! happened, `play::World` stops waiting. The goggles' own is in edge/, the tests have others.

use crate::source::About;

/// What it takes of the video memory. A 1920 x 1080 picture is 3.3 MB. When the decoder comes to a stop with so few pictures
/// (mods/home/player/TRY.md, row 4), raise it: 8, then 12, which PC Display and fpvOS use. PLAYER_PICTURES in the
/// environment: for trying
pub const PICTURES: usize = 6;
pub const PICTURES_MIN: usize = 4;
pub const PICTURES_MAX: usize = 16;
/// PC Display and fpvOS give the decoder as many
pub const PICTURES_BACK: usize = 12;
/// Of them for the decoder and the screen, when it goes backwards
pub const PICTURES_ITS: usize = 6;
/// Encoded pictures on their way: 4 MB, and none may be larger than 1 MB
pub const INPUTS: usize = 4;
pub const INPUT_BYTES: usize = 1 << 20;

/// So many the player may keep to itself, the decoder goes on with the others
pub fn keeps(pictures: usize) -> usize {
    if pictures > PICTURES_ITS {
        pictures - PICTURES_ITS
    } else {
        1
    }
}

/// How many were asked for: PLAYER_PICTURES, or `own`
pub fn asked_for(own: usize) -> usize {
    let tried = std::env::var("PLAYER_PICTURES").ok().map(|n| crate::text::number(n.as_bytes()));
    let n = tried.map_or(own, |n| usize::try_from(n).unwrap_or(0));
    if (PICTURES_MIN..=PICTURES_MAX).contains(&n) {
        n
    } else {
        PICTURES
    }
}

pub trait Screen {
    /// Before `needs_kb` and `open`: another number than PICTURES
    fn take_pictures(&mut self, n: usize);
    /// After `open`: so many it has got. Never fewer than PICTURES when more were asked for
    fn pictures(&self) -> usize;
    /// Video memory
    fn needs_kb(&self, about: &About) -> i64;
    /// Else why not, for the screen. `close` either way
    fn open(&mut self, about: &About) -> Result<(), &'static str>;
    /// It takes an encoded picture now
    fn has_room(&mut self) -> bool;
    fn give(&mut self, data: &[u8], number: u32) -> bool;
    /// The next decoded picture, and the number it was given with
    fn ready(&mut self) -> Option<(usize, u32)>;
    fn show(&mut self, picture: usize);
    /// It is not shown
    fn leave_out(&mut self, picture: usize);
    /// The screen is free. The decoder is when the process ends
    fn close(&mut self);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_has_how_many() {
        assert_eq!([4, 6, 7, 12, 16].map(keeps), [1, 1, 1, 6, 10]);
        assert_eq!([3, 4, 12, 16, 17].map(asked_for), [6, 4, 12, 16, 6]);
    }
}
