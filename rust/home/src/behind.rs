//! What is seen behind a panel over a receiver's picture: how dark its ground is, and whether the receiver softens the picture
//! there. The softening is the receiver's (its view/panel_blur.h); Home only says where its panel is, and says so again and again:
//! without such a word, or with an old one, the picture stays as it is.

use std::path::Path;
use std::{fs, io};

use crate::kit::{Area, BACK, LIT, TILE};
use crate::panel::{GROUND, LIT_OVER};

/// Three numbers from 0 to 100, in steps of 10, for all that Home lies over: a receiver's picture, DJI's, the front camera, its own
/// background.
/// How dark the ground of panels and buttons is
pub const DARKNESS: &str = "panel_shade";
/// How much of the picture comes through it: 0 nothing, 100 all of it
pub const THROUGH: &str = "panel_clear";
/// It had a limit before, which nobody was told: 100 was about half. What was chosen then looks the same, once (parts::adopt)
pub const THROUGH_BEFORE: &str = "panel_through";
/// How far the picture is blurred there, in pixels of the screen (one standard deviation): a receiver's behind a panel, the front camera
/// and the background behind the buttons. 0: it is sharp. DJI's stays sharp
pub const BLUR: &str = "blur_px";
/// The end of that setting: mods/home/mod.json has the same number, and what blurs behind the buttons (mods/home/over/behind.h)
pub const BLUR_MOST: i32 = 15;
/// It was percent before, of steps that were no blur
pub const BLUR_PERCENT: &str = "blur_amount";
/// They were words before. What was chosen then becomes the nearest number, once (parts::adopt)
pub const BLUR_BEFORE: &str = "blur";
/// And before that there was one for each: the strongest counts
pub const BLURS_BEFORE: [&str; 3] = ["panel_blur", "room_blur", "button_blur"];
pub const DARKNESS_BEFORE: &str = "panel_dark";
/// Home over the goggles' own cameras
pub const ROOM: &str = "see_through";
/// Of the page over the front camera: none, it is as bright as it is. The buttons have a ground of their own, and other letters an edge
/// (panel.rs)
pub const ROOM_GROUND: u32 = 0;

/// Of a panel's ground, in panel.rs
pub const RADIUS: i32 = 28;
/// The receiver lets a word count for 1500
const AGAIN_MS: i64 = 400;

/// The limit of before: as much as left white letters over a white wall so many to 1. Now they have an edge instead (panel.rs)
const LEAST: f64 = 3.0;
/// The darkness at which the grounds have the colours that they were drawn in. Below it they are lighter, above it nearer to black
const AS_DRAWN: i32 = 80;
/// 100 % of the old scale, which let 55 % through. Up to it the tiles are as they were drawn; from there on
/// they go, too
const LIKED: i32 = 60;
/// As delivered, since 2026-12-31 (mods/home/mod.json has the same numbers, and the blur's). The darkness is AS_DRAWN
const USUAL: i32 = 80;
/// Of 255: what the tile in focus keeps at 100: 3 to 1 on a white wall
const LIT_LEAST: i32 = 150;
/// A tile's colour without a panel below it
const TILE_OVER_ROOM: u32 = TILE;
/// So much lighter are they with no darkness at all
const LIGHTER: [i32; 3] = [36, 49, 58];

/// One of the settings. `None`: there is none, or it is no number
fn number(setting: &str, most: i32) -> Option<i32> {
    setting.trim().parse::<i32>().ok().map(|n| n.clamp(0, most))
}

fn percent(setting: &str) -> Option<i32> {
    number(setting, 100)
}

/// The ground of panels and buttons over a picture
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tint {
    darkness: i32,
    through: i32,
}

impl Default for Tint {
    fn default() -> Self {
        Self { darkness: AS_DRAWN, through: USUAL }
    }
}

fn channels(color: u32) -> [i32; 3] {
    [16, 8, 0].map(|shift| (color >> shift) as i32 & 255)
}

/// `color` laid over an opaque one
#[cfg(test)]
pub fn on(below: u32, color: u32) -> u32 {
    let a = (color >> 24) as i32;
    channels(color).into_iter().zip(channels(below)).fold(255, |all, (c, b)| all << 8 | ((c * a + b * (255 - a)) / 255) as u32)
}

/// Of white letters on `ground`, with so much of 255 of a white wall through it
pub fn contrast(ground: u32, through: i32) -> f64 {
    let light = |c: i32| {
        let c = f64::from((c * (255 - through) + 255 * through) / 255) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let [r, g, b] = channels(ground).map(light);
    1.05 / (0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05)
}

/// Of 255: so much came through at 100 before
fn most_through(ground: u32) -> i32 {
    let (mut fits, mut not) = (0, 256);
    while not - fits > 1 {
        let half = (fits + not) / 2;
        if contrast(ground, half) >= LEAST {
            fits = half;
        } else {
            not = half;
        }
    }
    fits
}

impl Tint {
    pub fn from_settings(darkness: &str, through: &str) -> Self {
        let usual = Self::default();
        Self { darkness: percent(darkness).unwrap_or(usual.darkness), through: percent(through).unwrap_or(usual.through) }
    }

    /// The colour of something drawn over a picture, with this darkness. How much comes through it stays
    pub fn shade(self, color: u32) -> u32 {
        let d = self.darkness;
        let mut parts = channels(color).into_iter().zip(LIGHTER).map(|(c, lighter)| match d {
            AS_DRAWN.. => c * (100 - d) / (100 - AS_DRAWN),
            _ => (c + lighter * (AS_DRAWN - d) / AS_DRAWN).min(255),
        });
        parts.by_ref().fold(color >> 24, |all, c| (all << 8) | c as u32)
    }

    /// Of 255: how much of the ground is left
    fn left(self) -> i32 {
        (255 * (100 - self.through) + 50) / 100
    }

    fn with(self, color: u32, alpha: i32) -> u32 {
        (alpha as u32) << 24 | (self.shade(color) & 0xff_ffff)
    }

    /// A panel's ground: as much of the picture comes through as the setting says
    pub fn of(self, ground: u32) -> u32 {
        self.with(ground, self.left())
    }

    /// On that ground: as it was drawn up to LIKED, and gone at 100. The one that the joystick is on keeps a part, to be found there, too
    pub fn tile(self, color: u32) -> u32 {
        let drawn = (color >> 24) as i32;
        let least = if color == LIT_OVER { LIT_LEAST } else { 0 };
        self.with(color, least + (drawn - least) * (100 - self.through.max(LIKED)) / (100 - LIKED))
    }

    /// A button of a page that has no ground of its own, over the room: it is its own panel, and the one that the joystick is on a tile on it
    pub fn button(self, is_lit: bool) -> u32 {
        let left = if is_lit { 255 - (255 - self.left()) * (255 - (self.tile(LIT_OVER) >> 24) as i32) / 255 } else { self.left() };
        self.with(if is_lit { LIT_OVER } else { TILE_OVER_ROOM }, left)
    }
}

/// Of 255: what lies below a caption on the background covers it so far. The settings are for the tiles
pub const CAPTION: u32 = 0xb4;

impl Tint {
    /// A tile on Home's background, as a button over the room; or what lies below a caption there. `color`: as on a page without one
    pub fn on_background(self, color: u32) -> u32 {
        match color {
            BACK => CAPTION << 24 | (BACK & 0xff_ffff),
            _ => self.button(color == LIT),
        }
    }
}

/// All of the ground of a panel or a button is the blurred picture, and its colour lies on that. So darkness and transparency change
/// nothing about the blur, and nothing sharp is seen through it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blur {
    /// The radius
    pub px: i32,
}

/// For a receiver that knows no pixels, but light, medium and strong: 1 to 3
const LEVEL: i32 = 2;

impl Blur {
    /// `None`: off
    pub fn from_setting(setting: &str) -> Option<Self> {
        number(setting, BLUR_MOST).filter(|px| *px > 0).map(|px| Self { px })
    }

    /// `run/display/room`, for what gives the small picture of the room (mods/realview_wide, soft.c)
    pub fn room_lines(self) -> [String; 2] {
        [format!("buttons={LEVEL}\n"), format!("px={}\n", self.px)]
    }
}

/// The number for a word of before
pub fn blur_before(word: &str) -> Option<i32> {
    Some(match word {
        "Off" => 0,
        "Light" => 10,
        "Medium" | "Strong" => BLUR_MOST,
        _ => return None,
    })
}

/// The radius for a percentage of before. Any but 0 stays a blur
pub fn blur_of_percent(setting: &str) -> Option<i32> {
    percent(setting).map(|n| if n == 0 { 0 } else { ((n * 6 / 10 + 2) / 5 * 5).clamp(5, BLUR_MOST) })
}

/// The radius for one of before that was larger than there are now
pub fn blur_too_large(setting: &str) -> Option<i32> {
    setting.trim().parse::<i32>().ok().filter(|px| *px > BLUR_MOST).map(|_| BLUR_MOST)
}

/// What the number of before let through at this darkness, in one of today's steps. Little does not become nothing
pub fn through_now(before: i32, darkness: &str) -> i32 {
    let tint = Tint::from_settings(darkness, "");
    let of_255 = most_through(tint.shade(GROUND) & 0xff_ffff) * before.clamp(0, 100) / 100;
    match (of_255 * 10 + 127) / 255 {
        0 if before > 0 => 10,
        n => n * 10,
    }
}

/// The same for the panels' ground, which had one word for both of its settings, as a number of before
pub fn through_before(word: &str) -> Option<i32> {
    Some(match word {
        "Light" => 70,
        "Medium" => 50,
        "Strong" => 20,
        _ => return None,
    })
}

/// For a receiver (its view/panel_blur.h)
pub const PANEL_FILE: &str = "run/radio/behind";
/// For what blurs the room there (mods/home/over/behind.h)
pub const BUTTONS_FILE: &str = "run/display/buttons";
/// So many are read there
const BUTTONS_MOST: usize = 32;

/// The one panel that is on the screen, over a receiver's picture
pub fn panel(b: Area, blur: Blur) -> String {
    format!("level={LEVEL}\npx={}\nx={}\ny={}\nw={}\nh={}\nr={RADIUS}\n", blur.px, b.x, b.y, b.w, b.h)
}

/// From this page on (tg_popup.h, seq) the buttons lie there. Said before it is shown
pub fn from_page(buttons: &str, page: u32) -> String {
    format!("{buttons}page={page}\n")
}

/// The buttons of the page that is on the screen, over the room
pub fn buttons(all: &[(Area, i32)], blur: Blur) -> String {
    let lines = all.iter().take(BUTTONS_MOST).map(|(b, r)| format!("rect={},{},{},{},{r}\n", b.x, b.y, b.w, b.h));
    lines.chain([format!("px={}\n", blur.px)]).collect()
}

/// One of these files
#[derive(Debug, Default)]
pub struct Word {
    said: Option<(String, i64)>,
}

impl Word {
    /// Every round. `what`: where it is to be soft now
    pub fn say(&mut self, file: &Path, what: Option<String>, now: i64) -> io::Result<()> {
        let Some(what) = what else {
            return match self.said.take() {
                Some(_) => fs::remove_file(file),
                None => Ok(()),
            };
        };
        if self.said.as_ref().is_some_and(|(was, at)| *was == what && (0..AGAIN_MS).contains(&(now - at))) {
            return Ok(());
        }
        let (new, all) = (file.with_extension("new"), format!("{what}at={now}\n"));
        // noted before: one that cannot be written is not tried again every round
        self.said = Some((what, now));
        fs::write(&new, all).and_then(|()| fs::rename(&new, file))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::area;
    use crate::panel::TILE_OVER;

    fn tint(darkness: i32, through: i32) -> Tint {
        Tint::from_settings(&darkness.to_string(), &through.to_string())
    }

    fn through(color: u32) -> u32 {
        255 - (color >> 24)
    }

    #[test]
    fn as_it_was_drawn() {
        assert_eq!(tint(80, 80), Tint::default());
        assert_eq!((Tint::from_settings("", "Strong"), tint(-5, 900)), (Tint::default(), tint(0, 100)));
        assert_eq!([GROUND, TILE_OVER, LIT_OVER].map(|c| Tint::default().shade(c)), [GROUND, TILE_OVER, LIT_OVER]);
        assert_eq!((tint(100, 0).of(GROUND), tint(0, 0).of(GROUND)), (0xff00_0000, 0xff34_4254));
    }

    /// Front camera on, 80 %, 80 %, 10 px. The manifest and this module say the same
    #[test]
    fn as_delivered() {
        let manifest = include_str!("../../../mods/home/mod.json");
        let usual = |key: &str| {
            let own = manifest.split_once(&format!("\"{key}\": {{")).and_then(|(_, rest)| rest.split_once('}')).unwrap().0;
            own.split_once("\"default\": ").and_then(|(_, rest)| rest.split_once([',', '\n'])).unwrap().0
        };
        assert_eq!([ROOM, DARKNESS, THROUGH, BLUR].map(usual), ["true", "80", "80", "10"]);
        assert_eq!(Tint::from_settings(usual(DARKNESS), usual(THROUGH)), Tint::default());
    }

    /// Each step of each slider is to be seen, whatever the others are
    #[test]
    fn no_step_does_nothing() {
        for other in (0..=100).step_by(10) {
            for n in (0..100).step_by(10) {
                for color in [GROUND, TILE_OVER] {
                    // of() of a tile is a panel in its colour
                    let step = through(tint(other, n + 10).of(color)) - through(tint(other, n).of(color));
                    assert!((25..=26).contains(&step), "{other} {n}: {step}");
                    let sum = |c: u32| channels(c).iter().sum::<i32>();
                    assert!(sum(tint(n + 10, other).shade(color)) < sum(tint(n, other).shade(color)), "{other} {n}");
                }
            }
        }
    }

    /// The setting is the radius, from none to the end that the manifest names, too
    #[test]
    fn the_blur_is_a_radius() {
        let px = |n: &str| Blur::from_setting(n).map(|b| b.px);
        assert_eq!(["", "x", "0", "-5", "1", "14", "15", "100"].map(px), [None, None, None, None, Some(1), Some(14), Some(15), Some(BLUR_MOST)]);
        let manifest = include_str!("../../../mods/home/mod.json");
        let own = manifest.split_once("\"blur_px\": {").and_then(|(_, rest)| rest.split_once('}')).unwrap().0;
        assert!(
            own.contains(&format!("\"min\": 0,\n      \"max\": {BLUR_MOST},\n      \"step\": 1,"))
                && own.contains("\"unit\": \"px\"")
                && own.contains("\"label\": \"Blur\""),
            "{own}"
        );
        // no other word than the radius says how soft: nothing of the sharp picture, and nothing of darkness or transparency
        let (all, place) = (Blur::from_setting("14").unwrap(), area(34, 34, 1800, 1012));
        assert_eq!(panel(place, all), "level=2\npx=14\nx=34\ny=34\nw=1800\nh=1012\nr=28\n");
        assert_eq!(buttons(&[(place, 24)], all), "rect=34,34,1800,1012,24\npx=14\n");
        assert_eq!(all.room_lines(), ["buttons=2\n", "px=14\n"]);
    }

    /// Nothing at 0, all at 100, at each darkness; a button of the room is a panel, and in focus a tile on one
    #[test]
    fn it_does_what_it_says() {
        for darkness in 0..=100 {
            let of = |n: i32| [tint(darkness, n).of(GROUND), tint(darkness, n).button(false)].map(through);
            assert_eq!((of(0), of(50), of(100)), ([0; 2], [127; 2], [255; 2]), "{darkness}");
        }
        for n in (0..=100).step_by(10) {
            let t = tint(80, n);
            let both = |c: u32| through(t.of(GROUND)) * through(t.tile(c)) / 255;
            assert!(through(t.button(true)).abs_diff(both(LIT_OVER)) <= 1, "{n}");
            assert_eq!(through(t.button(false)), through(t.of(GROUND)), "{n}");
        }
        for darkness in [0, 80, 100] {
            let all: Vec<u32> = (0..=100).map(|n| tint(darkness, n)).map(|t| through(t.of(GROUND)) * through(t.tile(TILE_OVER)) / 255).collect();
            assert!((all[0], all[100]) == (0, 255) && all.windows(2).all(|s| s[0] <= s[1]) && (0..10).all(|i| all[i * 10] + 10 < all[i * 10 + 10]), "{all:?}");
        }
        let left = [LIT_OVER, TILE_OVER].map(|c| 255 - through(tint(80, 100).tile(c)));
        assert_eq!(left, [150, 0], "only the one in focus is to be found");
        // on a white wall, the least for what is no text (WCAG 2.2, 1.4.11)
        let lit = tint(80, 100).tile(LIT_OVER);
        assert!(contrast(lit, through(lit) as i32) >= 3.0);
    }

    /// Each number of before lets through what it did, to half a step; none and little stay two things
    #[test]
    fn what_was_chosen_looks_the_same() {
        for darkness in (0..=100).step_by(10) {
            for before in (0..=100).step_by(10) {
                let was = most_through(tint(darkness, 0).shade(GROUND) & 0xff_ffff) * before / 100;
                let now = through(tint(darkness, through_now(before, &darkness.to_string())).of(GROUND)) as i32;
                assert!((was - now).abs() <= if before == 10 { 16 } else { 13 } && (now == 0) == (before == 0), "{darkness} {before}: {was}, {now}");
            }
        }
        assert_eq!([0, 10, 50, 100].map(|n| through_now(n, "80")), [0, 10, 30, 60]);
        assert_eq!((through_now(50, ""), through_now(100, "")), (30, LIKED), "from the usual darkness");
    }

    /// Transparency 100 %, darkness 80 % of the old scale. The numbers of before: a panel let 55 % through, a tile on it 28 %, the
    /// one in focus 17 %. The tiles are not to become harder to read
    #[test]
    fn what_the_user_likes() {
        let t = tint(80, through_now(100, "80"));
        assert_eq!(t, tint(AS_DRAWN, LIKED));
        let percent = |n: u32| (n * 100 + 127) / 255;
        let on_it = |c: u32| through(t.of(GROUND)) * through(t.tile(c)) / 255;
        assert_eq!((percent(through(t.of(GROUND))), percent(on_it(TILE_OVER)), percent(on_it(LIT_OVER))), (60, 27, 16));
        // white letters on a tile over a white wall, without their edge: as it was, 0x801b1e34 on 0x7210111a, and as it is
        let wall = |ground: u32, tile: u32| contrast(on(on(0xffff_ffff, ground), tile), 0);
        for (before, now) in [(0x801b_1e34, TILE_OVER), (0xb033_3c85, LIT_OVER)] {
            let (was, is) = (wall(0x7210_111a, before), wall(t.of(GROUND), t.tile(now)));
            assert!(is >= was && was > 4.5, "{was} {is}");
        }
    }

    #[test]
    fn words_of_before() {
        assert_eq!(["Off", "Light", "Medium", "Strong", "50"].map(blur_before), [Some(0), Some(10), Some(15), Some(15), None]);
        assert_eq!(["0", "10", "50", "70", "100", "x"].map(blur_of_percent), [Some(0), Some(5), Some(15), Some(15), Some(15), None]);
        assert_eq!(["0", "15", "16", "25", "100", "", "x"].map(blur_too_large), [None, None, Some(15), Some(15), Some(15), None, None]);
        // as they were: 102, 68 and 34 of 255
        for (word, was) in [("Light", 102), ("Medium", 68), ("Strong", 34)] {
            let now = through(tint(80, through_now(through_before(word).unwrap(), "")).of(GROUND)) as i32;
            assert!((now - was).abs() <= 13, "{word}: {now}");
        }
    }

    #[test]
    fn it_is_said_again_and_taken_back() {
        let root = std::env::temp_dir().join(format!("home-behind-{}", std::process::id()));
        fs::create_dir_all(root.join("run/radio")).unwrap();
        let file = root.join(PANEL_FILE);
        let read = || fs::read_to_string(&file).ok();
        let (mut word, large) = (Word::default(), area(34, 34, 1800, 1012));
        let medium = Blur::from_setting("12").unwrap();
        word.say(&file, None, 0).unwrap();
        assert_eq!(read(), None);
        word.say(&file, Some(panel(large, medium)), 1000).unwrap();
        let first = "level=2\npx=12\nx=34\ny=34\nw=1800\nh=1012\nr=28\nat=1000\n";
        assert_eq!(read().as_deref(), Some(first));
        word.say(&file, Some(panel(large, medium)), 1000 + AGAIN_MS - 1).unwrap();
        assert_eq!(read().as_deref(), Some(first));
        word.say(&file, Some(panel(large, medium)), 1000 + AGAIN_MS).unwrap();
        assert!(read().unwrap().ends_with("at=1400\n"));
        word.say(&file, Some(panel(area(0, 0, 100, 100), medium)), 1401).unwrap();
        assert!(read().unwrap().contains("w=100\n"));
        word.say(&file, None, 1402).unwrap();
        assert_eq!(read(), None);
        word.say(&file, None, 1403).unwrap();
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_buttons() {
        let two = [(area(90, 196, 416, 284), 24), (area(1026, 38, 76, 76), 38)];
        let blur = |n: &str| Blur::from_setting(n).unwrap();
        assert_eq!(buttons(&two, blur("12")), "rect=90,196,416,284,24\nrect=1026,38,76,76,38\npx=12\n");
        assert_eq!(from_page(&buttons(&two[..1], blur("1")), 14), "rect=90,196,416,284,24\npx=1\npage=14\n");
        assert_eq!(buttons(&[two[0]; 40], blur("100")).lines().count(), BUTTONS_MOST + 1);
    }
}
