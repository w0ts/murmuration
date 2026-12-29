//! What is seen behind a panel over a receiver's picture: how dark its ground is, and whether the receiver softens the picture
//! there. The softening is the receiver's (its view/panel_blur.h); Home only says where its panel is, and says so again and again:
//! without such a word, or with an old one, the picture stays as it is.

use std::path::Path;
use std::{fs, io};

use crate::kit::Area;
use crate::panel::LEFT_TILE as BUTTON;

/// Three numbers from 0 to 100, in steps of 10, for all that Home lies over: a receiver's picture, DJI's, the front camera.
/// How dark the ground of panels and buttons is
pub const DARKNESS: &str = "panel_shade";
/// How much of the picture comes through it
pub const THROUGH: &str = "panel_through";
/// How soft the picture is there: a receiver's behind a panel, and the front camera behind the buttons. DJI's stays sharp
pub const BLUR: &str = "blur_amount";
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

/// White letters over a white wall: never less than this to 1. With less they vanish; the small ones have a dark edge, too
const LEAST: f64 = 3.0;
/// The darkness at which the grounds have the colours that they were drawn in. Below it they are lighter, above it nearer to black
const AS_DRAWN: i32 = 80;
/// So much lighter are they with no darkness at all
const LIGHTER: [i32; 3] = [36, 49, 58];

/// One of the settings. `None`: there is none, or it is no number
fn percent(setting: &str) -> Option<i32> {
    setting.trim().parse::<i32>().ok().map(|n| n.clamp(0, 100))
}

/// The ground of panels and buttons over a picture
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tint {
    darkness: i32,
    through: i32,
}

impl Default for Tint {
    fn default() -> Self {
        Self { darkness: AS_DRAWN, through: 50 }
    }
}

fn channels(color: u32) -> [i32; 3] {
    [16, 8, 0].map(|shift| (color >> shift) as i32 & 255)
}

/// Of white letters on `ground`, with so much of 255 of a white wall through it
fn contrast(ground: u32, through: i32) -> f64 {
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

/// Of 255: so much may come through that the letters are still read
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

    /// A panel's ground. All of the setting's steps do something at each darkness: 100 is the most with which letters are read
    pub fn of(self, ground: u32) -> u32 {
        let color = self.shade(ground) & 0xff_ffff;
        let through = most_through(color) * self.through / 100;
        ((255 - through) as u32) << 24 | color
    }

    /// A button of a page that has no ground of its own, over the room. The one that the joystick is on lets less through, as it was drawn
    pub fn button(self, color: u32) -> u32 {
        let ground = self.of(color);
        let through = (255 - (ground >> 24)) * (255 - (color >> 24)) / (255 - (BUTTON >> 24));
        (255 - through.min(255)) << 24 | (ground & 0xff_ffff)
    }
}

/// One step of the blur, 10 to 100
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blur {
    /// For whoever knows only light, medium and strong: 1 to 3
    level: i32,
    /// Behind the buttons: how far the tiny picture of the room is spread, in pixels (one standard deviation). Its cells alone make it
    /// about 15 soft, and less than that there is not
    pub room: i32,
    /// So the first steps let the sharp picture through: percent of the soft one
    pub mix: i32,
    /// A receiver's picture behind a panel
    pub panel: i32,
}

/// Five was Light before, seven Medium, and ten is Strong
const STEPS: [(i32, i32, i32); 10] =
    [(10, 30, 12), (10, 55, 25), (10, 80, 50), (14, 100, 100), (25, 100, 180), (32, 100, 250), (40, 100, 320), (47, 100, 410), (53, 100, 500), (60, 100, 600)];

impl Blur {
    /// `None`: off
    pub fn from_setting(setting: &str) -> Option<Self> {
        let n = percent(setting).filter(|n| *n > 0)?;
        let at = ((n + 5) / 10).max(1);
        let (room, mix, panel) = STEPS[at as usize - 1];
        Some(Self {
            level: if at <= 5 {
                1
            } else if at <= 7 {
                2
            } else {
                3
            },
            room,
            mix,
            panel,
        })
    }

    /// `run/display/room`, for what makes the room soft (mods/realview_wide, soft.c): the line that it always had, and the one of now
    pub fn room_lines(self) -> [String; 2] {
        [format!("buttons={}\n", self.level), format!("px={}\n", self.room)]
    }
}

/// The number for a word of before
pub fn blur_before(word: &str) -> Option<i32> {
    Some(match word {
        "Off" => 0,
        "Light" => 50,
        "Medium" => 70,
        "Strong" => 100,
        _ => return None,
    })
}

/// The same for the panels' ground, which had one word for both of its settings: how much of a receiver's picture came through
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
/// For what shows the room (mods/realview_wide)
pub const BUTTONS_FILE: &str = "run/display/buttons";
/// So many are read there
const BUTTONS_MOST: usize = 32;

/// The one panel that is on the screen, over a receiver's picture
pub fn panel(b: Area, blur: Blur) -> String {
    format!("level={}\npx={}\nx={}\ny={}\nw={}\nh={}\nr={RADIUS}\n", blur.level, blur.panel, b.x, b.y, b.w, b.h)
}

/// The buttons of the page that is on the screen, over the room
pub fn buttons(all: &[(Area, i32)], blur: Blur) -> String {
    let lines = all.iter().take(BUTTONS_MOST).map(|(b, r)| format!("rect={},{},{},{},{r}\n", b.x, b.y, b.w, b.h));
    lines.chain([format!("level={}\nmix={}\n", blur.level, blur.mix)]).collect()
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
    use crate::panel::{GROUND, LEFT_GROUND};

    const LIT: u32 = 0x941d_4a4c;

    fn tint(darkness: i32, through: i32) -> Tint {
        Tint::from_settings(&darkness.to_string(), &through.to_string())
    }

    fn through(color: u32) -> u32 {
        255 - (color >> 24)
    }

    #[test]
    fn as_it_was_drawn() {
        assert_eq!(tint(80, 50), Tint::default());
        assert_eq!((Tint::from_settings("", "Strong"), tint(-5, 900)), (Tint::default(), tint(0, 100)));
        assert_eq!([GROUND, BUTTON, LIT].map(|c| Tint::default().shade(c)), [GROUND, BUTTON, LIT]);
        assert_eq!((tint(100, 0).of(GROUND), tint(0, 0).of(GROUND)), (0xff00_0000, 0xff32_4450));
    }

    /// Each step of each slider is to be seen, whatever the others are
    #[test]
    fn no_step_does_nothing() {
        for other in (0..=100).step_by(10) {
            for n in (0..100).step_by(10) {
                for color in [GROUND, BUTTON] {
                    assert!(through(tint(other, n + 10).of(color)) >= through(tint(other, n).of(color)) + 7, "{other} {n}");
                    let sum = |c: u32| channels(c).iter().sum::<i32>();
                    assert!(sum(tint(n + 10, other).shade(color)) < sum(tint(n, other).shade(color)), "{other} {n}");
                }
            }
        }
        let steps: Vec<_> = (0..=10).map(|n| Blur::from_setting(&(n * 10).to_string())).collect();
        assert_eq!((steps[0], Blur::from_setting(""), Blur::from_setting("1").is_some()), (None, None, true));
        for pair in steps[1..].windows(2) {
            let (a, b) = (pair[0].unwrap(), pair[1].unwrap());
            assert!((a.room, a.mix) < (b.room, b.mix) && a.panel < b.panel && a.mix <= b.mix && a.level <= b.level);
        }
    }

    /// White letters over a white wall: the usual ones by far, and with the sliders wherever they can be
    #[test]
    fn letters_never_vanish() {
        let read = |c: u32| contrast(c, through(c) as i32);
        for darkness in 0..=100 {
            for much in 0..=100 {
                let t = tint(darkness, much);
                for c in [t.of(GROUND), t.of(LEFT_GROUND), t.of(ROOM_GROUND), t.button(BUTTON), t.button(LIT)] {
                    assert!(read(c) >= LEAST, "{darkness} {much}: {c:x}");
                }
            }
        }
        let usual = Tint::default();
        assert!([usual.of(GROUND), usual.button(BUTTON), usual.button(LIT)].iter().all(|c| read(*c) >= 4.5));
        assert!(through(usual.button(LIT)) < through(usual.button(BUTTON)));
        assert!(through(usual.button(BUTTON)) > 40, "blur is to be seen through it");
    }

    #[test]
    fn words_of_before() {
        assert_eq!(["Off", "Light", "Medium", "Strong", "50"].map(blur_before), [Some(0), Some(50), Some(70), Some(100), None]);
        // as they were: 102, 68 and 34 of 255
        for (word, was) in [("Light", 102), ("Medium", 68), ("Strong", 34)] {
            let now = through(tint(80, through_before(word).unwrap()).of(GROUND)) as i32;
            assert!((now - was).abs() <= 7, "{word}: {now}");
        }
    }

    #[test]
    fn it_is_said_again_and_taken_back() {
        let root = std::env::temp_dir().join(format!("home-behind-{}", std::process::id()));
        fs::create_dir_all(root.join("run/radio")).unwrap();
        let file = root.join(PANEL_FILE);
        let read = || fs::read_to_string(&file).ok();
        let (mut word, large) = (Word::default(), area(34, 34, 1800, 1012));
        let medium = Blur::from_setting("70").unwrap();
        word.say(&file, None, 0).unwrap();
        assert_eq!(read(), None);
        word.say(&file, Some(panel(large, medium)), 1000).unwrap();
        let first = "level=2\npx=320\nx=34\ny=34\nw=1800\nh=1012\nr=28\nat=1000\n";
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
        assert_eq!(buttons(&two, blur("20")), "rect=90,196,416,284,24\nrect=1026,38,76,76,38\nlevel=1\nmix=55\n");
        assert_eq!(buttons(&[two[0]; 40], blur("100")).lines().count(), BUTTONS_MOST + 2);
    }
}
