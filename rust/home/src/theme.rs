//! Colours and sizes of every page. The goggles' web page is made from this file, too (os/plugins/airdrop): both change together.
//!
//! Every colour of the family is here and nowhere else. The programs in C have them from forks/tinkerglass/device/sdk/tg_theme.h, DJI's
//! screen has the skies as pictures: `rust/flock/theme.sh` makes both anew after a change, tests fail until then.

/// Colours, as 0xAARRGGBB
pub const BACK: u32 = 0xff17_1716;
pub const TILE: u32 = 0xff1f_1f1e;
pub const LIT: u32 = 0xff2a_3832;
pub const EDGE: u32 = 0xff48_4b48;
pub const TEXT: u32 = 0xffee_ede8;
pub const DIM: u32 = 0xffc2_c1b9;
pub const ACCENT: u32 = 0xff4c_c497;
/// Small headings that lie on the background itself: ACCENT has too little contrast there
pub const HEADING: u32 = 0xff7d_dab8;
pub const WARN: u32 = 0xffff_c020;
pub const BAD: u32 = 0xffff_7a55;
/// A good value, not merely on: OK, video, a signal
pub const GOOD: u32 = 0xff98_bffe;
/// The ground of the channel that a receiver listens to at this moment: nothing else has this colour. Letters on it are BACK
pub const SCANNED: u32 = 0xffff_ffff;
/// Off, or not known
pub const GREY: u32 = 0xff7d_7c75;
/// A drone without a photo
pub const DRONE: u32 = 0xffd2_d1ca;
/// Darker than BACK: below what is small, on Home's background
pub const DARK: u32 = 0xff10_100f;

/// Over a picture. The ground of a panel: the settings for darkness and transparency start from it (behind.rs), so it stays the same
/// whatever the other colours are
pub const PANEL: u32 = 0x9910_111a;
/// Of what lies over a picture and is no panel: strips and warnings, each as solid as it needs
pub const NIGHT: u32 = 0xff16_1615;
/// The tile in focus
pub const LIT_OVER: u32 = 0xba2c_3f3a;
/// DIM would be lost on a bright sky
pub const DIM_OVER: u32 = 0xffe4_e3dc;
/// GREY has too little against LETTER_EDGE
pub const OFF_OVER: u32 = 0xffaa_a9a1;
/// Round every letter, and round a tile's thin line: the ground may be all see-through, over a white sky or a white wall
pub const LETTER_EDGE: u32 = 0xe012_1211;

/// The skies: from the top how far down, of 100, and its colour; then the light at the horizon (home_flock::sky)
pub type Evening<const STOPS: usize> = ([(u8, [u8; 3]); STOPS], [u8; 3]);
pub const DUSK: Evening<4> = ([(0, [9, 11, 10]), (45, [19, 22, 20]), (78, [33, 38, 35]), (100, [45, 52, 48])], [112, 141, 126]);
pub const LAST_LIGHT: Evening<4> = ([(0, [46, 53, 48]), (45, [74, 84, 79]), (80, [88, 100, 94]), (100, [96, 112, 103])], [145, 185, 165]);
pub const LONG_EXPOSURE: Evening<3> = ([(0, [9, 10, 10]), (60, [15, 20, 17]), (100, [22, 27, 25])], [49, 59, 53]);

/// tinkerglass's own pages: the roles of its palette (tg_palette.h) that are not above
pub const TOOL_BOTTOM: u32 = 0xff0a_0909;
pub const TOOL_MUTED: u32 = 0xffb3_b2a9;
/// Letters on ACCENT
pub const TOOL_INK: u32 = 0xff00_2508;
pub const TOOL_MARK_END: u32 = 0xff5a_b4f0;
pub const TOOL_OFF: u32 = 0xff4a_4941;
pub const TOOL_CARD: u32 = 0xff12_1210;
pub const TOOL_CARD_EDGE: u32 = 0xff30_3d39;
pub const TOOL_RAIL: u32 = 0xff10_100e;
pub const TOOL_RAIL_ROW: u32 = 0xff1b_1c1b;
pub const TOOL_TILE: u32 = 0xff20_1f1e;
pub const TOOL_SELECTION: u32 = 0xff21_2f29;
pub const TOOL_CHIP: u32 = 0xff22_2c27;
pub const TOOL_DEEP: u32 = 0xff25_3833;
/// And its shades between those
pub const TOOL_TOP: u32 = 0xff13_1311;
pub const TOOL_DIM_BG: u32 = 0xff20_2120;
pub const TOOL_DIM_ACCENT: u32 = 0xff74_b699;
pub const TOOL_DIM_TEXT: u32 = 0xff71_706b;
pub const TOOL_FAINT_TEXT: u32 = 0xff91_8f87;
pub const TOOL_LOG_BG: u32 = 0xff60_5e57;
pub const TOOL_LOG_TEXT: u32 = 0xffd4_d3cd;
pub const TOOL_DIRTY_TEXT: u32 = 0xff99_d4bc;
/// Its small signs over DJI's picture
pub const BADGE_OFF: u32 = 0xa01b_1c1b;
pub const BADGE_WAIT: u32 = 0xff2c_3f3a;
pub const BADGE_INK: u32 = 0xff0f_0f0e;
pub const BADGE_MUTED: u32 = 0xff96_958d;
pub const BADGE_EDGE: u32 = 0xff57_5751;
/// The page that is left when nothing else starts
pub const RESCUE_BG: u32 = 0xff11_110f;
pub const RESCUE_ROW: u32 = 0xff1e_1f1e;
pub const RESCUE_ROW_ON: u32 = 0xff26_342e;
pub const RESCUE_TEXT: u32 = 0xfff2_f1eb;
pub const RESCUE_MUTED: u32 = 0xffb1_b0a7;
/// Analog's list of channels
pub const ANALOG_ROW: u32 = 0xff1d_1e1d;
pub const ANALOG_ROW_ON: u32 = 0xff23_2d28;
pub const ANALOG_CHIP: u32 = 0xff25_2625;
pub const ANALOG_ROW_OFF: u32 = 0xff16_1614;
pub const ANALOG_DIM: u32 = 0xff6f_6e66;
pub const ANALOG_BAR: u32 = 0xff3e_403e;
pub const ANALOG_OFF: u32 = 0xff48_4741;
pub const ANALOG_TAG: u32 = 0xd815_1413;

/// `color`, but so much of 255 of it
pub const fn over(alpha: u32, color: u32) -> u32 {
    alpha << 24 | color & 0xff_ffff
}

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
/// A drone's tile, and the user's photo on it
pub const CRAFT: (i32, i32) = (417, 286);
/// Of the letters: plain and strong, small, titles
pub const LETTERS: i32 = 34;
pub const SMALL: i32 = 26;
pub const TITLE: i32 = 52;
