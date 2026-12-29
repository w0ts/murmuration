//! Colours and sizes of every page. The goggles' web page is made from this file, too (os/plugins/airdrop): both change together.

/// Colours, as 0xAARRGGBB
pub const BACK: u32 = 0xff0a_1113;
pub const TILE: u32 = 0xff13_2125;
pub const LIT: u32 = 0xff1d_3438;
pub const EDGE: u32 = 0xff29_444a;
pub const TEXT: u32 = 0xffe8_f1f0;
pub const DIM: u32 = 0xffa5_b8b8;
pub const ACCENT: u32 = 0xff5f_d4c4;
pub const WARN: u32 = 0xffff_b020;
pub const BAD: u32 = 0xffff_8a80;

/// Pixels of the goggles' picture, 1920 wide: a row, the space below it, its round corners, and the text's distance from its side
pub const ROW: i32 = 70;
pub const GAP: i32 = 12;
pub const RADIUS: i32 = 20;
pub const PAD: i32 = 31;
/// The list of sections
pub const SECTIONS: i32 = 340;
/// A recording's picture, and the space around it
pub const PICTURE: (i32, i32) = (328, 184);
pub const APART: i32 = 24;
/// Of the letters: plain and strong, small, titles
pub const LETTERS: i32 = 34;
pub const SMALL: i32 = 26;
pub const TITLE: i32 = 52;
