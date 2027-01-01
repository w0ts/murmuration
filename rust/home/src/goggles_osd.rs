//! What the goggles themselves show over a receiver's picture, the same for every receiver: one strip, and the
//! warnings. Only drawing: what is not known is None.
//!
//! Every sign has a place of its own, counted from the antennas, whichever receiver runs and whatever it knows:
//!
//! ```text
//! aircraft  loss  heat  28ms  24Mbps | 1 2 3 4  channel  battery  dB | picture  card  clock  recording
//! ```
//!
//! What only a digital receiver tells is at the left end and the recording at the right one: where they are missing nothing moves.
//! All in one line, also with everything on: a second one would lie over the aircraft's own.

use home_ui::{Canvas, Edge as Line, Font, HEIGHT, WIDTH};

use crate::kit::{self, area, Area, BAD, BUSY, GOOD, TEXT, WARN};
use crate::osd_set::{Edge, Set, Side, Sign, Size, When, SIGNS};
use crate::osd_signs::{Space, HOT};
use crate::panel::clock;
use crate::theme::{over, NIGHT};

/// From the edge of the screen. The strip lies in the first row of a 53x20 OSD (54 high)
const MARGIN: i32 = 6;
const TALL: i32 = 44;
/// Between two warnings
const GAP: i32 = 6;
const WARN_TALL: i32 = 54;
/// From the strip's edge: below the second row of that OSD, where DISARMED often is
const WARN_FROM: i32 = 106;
const PAD: i32 = 14;
/// Between two steps of the place, in the settings
const STEP: i32 = 12;
const ACROSS: i32 = 40;
/// So wide that every warning has room
const FRAME: i32 = 1100;
/// More for a recording of an hour
const HOURS: i32 = 36;
/// A bar that is not lit, seen on a dark ground and on a bright sky
const UNLIT: u32 = 0x70ff_ffff;
/// Darker than a panel's: small letters, and nobody reads them long
const STRIP: u32 = over(0xd0, NIGHT);
const INK: u32 = 0xff10_1010;
const UNUSED: u32 = 0xa0ff_ffff;
pub const LOW_BATTERY: i32 = 15;
/// Of a recording: from here on the time left is amber
const SHORT_S: i64 = 600;

/// Their widths, in the size Normal
const ROW: [(Sign, i32); SIGNS] = [
    (Sign::Aircraft, 122),
    (Sign::Loss, 118),
    (Sign::Heat, 150),
    (Sign::Latency, 100),
    (Sign::BitRate, 124),
    (Sign::Antennas, 284),
    (Sign::Channel, 104),
    (Sign::Battery, 134),
    (Sign::Level, 100),
    (Sign::Picture, 138),
    (Sign::Card, 134),
    (Sign::Clock, 96),
    (Sign::Recording, 124),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Antenna {
    pub used: bool,
    /// 0 to 4. None: the receiver does not tell it of each one
    pub bars: Option<i32>,
}

/// `None`: not known, or not to be shown now
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Osd {
    pub latency: Option<i32>,
    /// A thousand bits a second
    pub kbps: Option<i32>,
    pub antennas: Option<[Antenna; 4]>,
    /// Of all antennas together, 0 to 4, where not each has its own
    pub link: Option<i32>,
    pub channel: Option<String>,
    /// Percent, and whether it charges
    pub battery: Option<(i32, bool)>,
    pub db: Option<i32>,
    /// Since how many seconds the goggles record
    pub recording: Option<i64>,
    pub clock: Option<String>,
    pub card: Option<Space>,
    pub picture: Option<String>,
    pub heat: Option<i32>,
    /// It is so hot that it is shown also with its sign off
    pub warm: bool,
    /// Of a thousand
    pub loss: Option<i32>,
    /// Percent of its battery
    pub aircraft: Option<i32>,
    /// No picture comes: what is measured of it is an old value, and is not shown
    pub lost: bool,
    pub warnings: Vec<Warning>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    pub text: String,
    /// Red: now. Amber: soon, or it may come back by itself
    pub red: bool,
}

impl Warning {
    pub fn red(text: impl Into<String>) -> Self {
        Self { text: text.into(), red: true }
    }
    pub fn amber(text: impl Into<String>) -> Self {
        Self { text: text.into(), red: false }
    }
}

/// Where everything lies, by the settings alone
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub frame: Area,
    /// In the frame: the left end of the antennas
    x: i32,
    /// And the middle of what every receiver has
    middle: i32,
    strip: i32,
    warn: i32,
    large: bool,
}

const fn sized(v: i32, large: bool) -> i32 {
    if large {
        v * 4 / 3
    } else {
        v
    }
}

fn has(set: &Set, sign: Sign) -> bool {
    set.when[sign as usize] != When::Off
}

/// From the antennas to a sign's left end, and its width. A sign that is off has no place
fn places(set: &Set, large: bool) -> [(Sign, i32, i32); SIGNS] {
    let on = |(s, w): (Sign, i32)| if has(set, s) { sized(w, large) } else { 0 };
    let mut x = -ROW.into_iter().take_while(|(s, _)| *s != Sign::Antennas).map(on).sum::<i32>();
    ROW.map(|one| {
        let (at, w) = (x, on(one));
        x += w;
        (one.0, at, w)
    })
}

/// Both ends, from the antennas
fn ends(set: &Set, large: bool) -> (i32, i32) {
    let all = places(set, large);
    (all[0].1, all[SIGNS - 1].1 + all[SIGNS - 1].2)
}

impl Layout {
    pub fn of(set: &Set) -> Self {
        let fits = |large| ends(set, large).1 - ends(set, large).0 + sized(HOURS, large) <= WIDTH - 2 * MARGIN;
        let large = set.size == Size::Large && fits(true);
        let one = |v| sized(v, large);
        let (left, right) = ends(set, large);
        let common = places(set, large).iter().take_while(|(s, ..)| *s != Sign::Picture).last().map_or(0, |(_, x, w)| x + w);
        let h = WARN_FROM + one(WARN_TALL);
        let x = match set.side {
            Side::Left => MARGIN - left,
            Side::Middle => (WIDTH - common) / 2,
            Side::Right => WIDTH - MARGIN - right,
        };
        let x = (x + set.across * ACROSS).min(WIDTH - MARGIN - right).max(MARGIN - left);
        let y = if set.place == Edge::Top { MARGIN } else { HEIGHT - MARGIN - h } + set.down * STEP;
        let middle = x + common / 2;
        // the warnings are on the side of the picture's middle
        let from = (x + left).min(middle - FRAME / 2).max(0);
        let to = (x + right + one(HOURS)).max(middle + FRAME / 2).min(WIDTH);
        let frame = area(from, y.clamp(0, HEIGHT - h), to - from, h);
        let (strip, warn) = if set.place == Edge::Top { (0, WARN_FROM) } else { (h - one(TALL), 0) };
        Self { frame, x: x - from, middle: middle - from, strip, warn, large }
    }
}

/// Draws with the frame's corner at `at` of the canvas
struct Pen<'c, C: Canvas> {
    c: &'c mut C,
    large: bool,
    font: Font,
}

impl<C: Canvas> Pen<'_, C> {
    fn one(&self, v: i32) -> i32 {
        sized(v, self.large)
    }

    fn left(&mut self, b: Area, text: &str, color: u32) {
        kit::left(self.c, self.font, b, self.one(PAD), text, color);
    }

    /// Four bars, `x` from the left end. `lit` None: grey and empty
    fn bars(&mut self, x: i32, y: i32, (wide, step, more): (i32, i32, i32), lit: Option<i32>, color: u32) {
        for bar in 0..4 {
            let tall = self.one(8 + bar * more);
            let color = if lit.is_some_and(|n| bar < n) { color } else { UNLIT };
            self.c.rect(x + bar * self.one(step), y + self.one(34) - tall, self.one(wide), tall, 2, color);
        }
    }

    fn antennas(&mut self, b: Area, o: &Osd) {
        let (pad, step) = (self.one(PAD), self.one(62));
        let color = |n: i32| if n <= 1 { WARN } else { GOOD };
        for (i, a) in (0..).zip(o.antennas.iter().flatten()) {
            let one = area(b.x + pad + i * step, b.y, step, b.h);
            let used = a.used && !o.lost;
            kit::left(self.c, self.font, one, 0, &(i + 1).to_string(), if used { TEXT } else { UNUSED });
            if let Some(n) = a.bars {
                let lit = (!o.lost).then_some(n);
                self.bars(one.x + self.one(19), b.y, (6, 9, 5), lit, if used { color(n) } else { UNUSED });
            }
        }
        if let Some(n) = o.link {
            self.bars(b.x + self.one(230), b.y, (8, 12, 6), (!o.lost).then_some(n), color(n));
        }
    }

    fn battery(&mut self, b: Area, (percent, charging): (i32, bool)) {
        let color = match percent {
            _ if charging => GOOD,
            ..=LOW_BATTERY => BAD,
            _ => TEXT,
        };
        let (x, y) = (b.x + self.one(PAD), b.y + self.one(13));
        let (w, h) = (self.one(34), self.one(19));
        self.c.outline(x, y, w, h, Line { radius: 5, width: 2 }, color);
        self.c.rect(x + w + 1, y + self.one(6), self.one(4), self.one(7), 2, color);
        self.c.rect(x + 5, y + 5, ((w - 10) * percent / 100).max(2), h - 10, 2, color);
        let text = area(x + w + self.one(10) - self.one(PAD), b.y, b.w, b.h);
        self.left(text, &format!("{percent}%"), color);
    }

    fn recording(&mut self, b: Area, seconds: i64) {
        let dot = self.one(16);
        self.c.rect(b.x + self.one(PAD), b.y + (b.h - dot) / 2, dot, dot, dot / 2, BUSY);
        self.left(area(b.x + dot + 8, b.y, b.w + self.one(40), b.h), &clock(seconds), TEXT);
    }

    fn card(&mut self, b: Area, space: Space) {
        let (text, color) = match space {
            Space::Left(s) => (time_left(s), if s < SHORT_S { WARN } else { TEXT }),
            Space::Full => ("Full".into(), BAD),
            Space::Missing => ("No card".into(), WARN),
            // beside the drawing of a card. More does not fit into its place
            Space::Away => ("On PC".into(), WARN),
        };
        let (x, y, w, h) = (b.x + self.one(PAD), b.y + self.one(11), self.one(18), self.one(23));
        self.c.outline(x, y, w, h, Line { radius: 4, width: 2 }, color);
        for i in 0..3 {
            self.c.rect(x + self.one(4) + i * self.one(4), y + self.one(4), 2, self.one(6), 0, color);
        }
        self.left(area(b.x + self.one(26), b.y, b.w, b.h), &text, color);
    }

    /// A small one seen from above
    fn aircraft(&mut self, b: Area, text: &str) {
        let (x, y, ring) = (b.x + self.one(PAD), b.y + self.one(11), self.one(10));
        let far = self.one(14);
        for i in 0..=8 {
            let d = ring / 2 + far * i / 8 - 1;
            self.c.rect(x + d, y + d, 3, 3, 1, TEXT);
            self.c.rect(x + ring / 2 + far - far * i / 8 - 1, y + d, 3, 3, 1, TEXT);
        }
        for (dx, dy) in [(0, 0), (far, 0), (0, far), (far, far)] {
            self.c.rect(x + dx, y + dy, ring, ring, ring / 2, TEXT);
        }
        self.left(area(b.x + self.one(32), b.y, b.w, b.h), text, TEXT);
    }

    /// Four blocks, and one of them is missing
    fn loss(&mut self, b: Area, text: &str) {
        let (x, y, step, size) = (b.x + self.one(PAD), b.y + self.one(13), self.one(11), self.one(9));
        for (i, j) in [(0, 0), (1, 0), (0, 1)] {
            self.c.rect(x + i * step, y + j * step, size, size, 2, TEXT);
        }
        self.c.outline(x + step, y + step, size, size, Line { radius: 2, width: 2 }, WARN);
        self.left(area(b.x + self.one(28), b.y, b.w, b.h), text, TEXT);
    }

    fn sign(&mut self, o: &Osd, sign: Sign, b: Area) {
        let old = o.lost && matches!(sign, Sign::Level | Sign::BitRate | Sign::Latency | Sign::Picture | Sign::Heat | Sign::Loss | Sign::Aircraft);
        let text = match sign {
            _ if old => Some("--".into()),
            Sign::Antennas => return self.antennas(b, o),
            Sign::Battery => return o.battery.into_iter().for_each(|is| self.battery(b, is)),
            Sign::Recording => return o.recording.into_iter().for_each(|s| self.recording(b, s)),
            Sign::Card => return o.card.into_iter().for_each(|n| self.card(b, n)),
            Sign::Channel => o.channel.clone(),
            Sign::Level => o.db.map(|db| format!("{db}dB")),
            Sign::BitRate => o.kbps.map(bit_rate),
            Sign::Latency => o.latency.map(|ms| format!("{ms}ms")),
            Sign::Clock => o.clock.clone(),
            Sign::Picture => o.picture.clone(),
            // the goggles have a temperature, too
            Sign::Heat => o.heat.map(|c| format!("VTX {c}°C")),
            Sign::Loss => o.loss.map(|n| format!("{}.{}%", n / 10, n % 10)),
            Sign::Aircraft => o.aircraft.map(|n| format!("{n}%")),
        };
        if let Some(text) = text {
            match sign {
                Sign::Loss => self.loss(b, &text),
                Sign::Aircraft => self.aircraft(b, &text),
                // up to the next one, that begins with a margin of its own
                _ => self.left(area(b.x, b.y, b.w + self.one(PAD), b.h), &text, if sign == Sign::Heat && !old { o.heat_color() } else { TEXT }),
            }
        }
    }

    /// One ground from the first sign that is there to the last
    fn row(&mut self, o: &Osd, set: &Set, (x, y): (i32, i32)) {
        let tall = self.one(TALL);
        let there: Vec<_> = places(set, self.large).into_iter().filter(|(s, _, w)| *w > 0 && o.has(*s)).collect();
        let (Some(first), Some(last)) = (there.first(), there.last()) else { return };
        let longer = if o.recording.is_some_and(|s| s >= 3600) && last.0 == Sign::Recording { self.one(HOURS) } else { 0 };
        self.c.rect(x + first.1, y, last.1 + last.2 - first.1 + longer, tall, self.one(12), STRIP);
        for (sign, at, w) in there {
            self.sign(o, sign, area(x + at, y, w, tall));
        }
    }

    fn warnings(&mut self, all: &[Warning], (middle, width): (i32, i32), x0: i32, y: i32) {
        let side = self.one(24);
        let widths: Vec<i32> = all.iter().map(|w| self.c.text_width(Font::Strong, &w.text) + 2 * side).collect();
        let whole = widths.iter().sum::<i32>() + GAP * (widths.len() as i32 - 1);
        let mut x = x0 + (middle - whole / 2).clamp(0, (width - whole).max(0));
        for (w, wide) in all.iter().zip(widths) {
            let b = area(x, y, wide, self.one(WARN_TALL));
            let (ground, ink) = if w.red { (0xf0d8_1e1e, 0xffff_ffff) } else { (over(0xf0, WARN), INK) };
            self.c.rect(b.x, b.y, b.w, b.h, 14, ground);
            kit::center(self.c, Font::Strong, b, &w.text, ink);
            x += wide + GAP;
        }
    }
}

/// As narrow as can be: "2h18m", "12h", "45min"
pub fn time_left(seconds: i64) -> String {
    match (seconds / 3600, seconds / 60 % 60) {
        (0, min) => format!("{min}min"),
        (h @ 1..10, min) => format!("{h}h{min:02}m"),
        (h, _) => format!("{h}h"),
    }
}

fn bit_rate(kbps: i32) -> String {
    match (kbps + 50) / 100 {
        tenths @ 0..100 => format!("{}.{}Mbps", tenths / 10, tenths % 10),
        _ => format!("{}Mbps", (kbps + 500) / 1000),
    }
}

impl Osd {
    pub fn has(&self, sign: Sign) -> bool {
        match sign {
            Sign::Antennas => self.antennas.is_some() || self.link.is_some(),
            Sign::Channel => self.channel.is_some(),
            Sign::Battery => self.battery.is_some(),
            Sign::Level => self.db.is_some(),
            Sign::Recording => self.recording.is_some(),
            Sign::BitRate => self.kbps.is_some(),
            Sign::Latency => self.latency.is_some(),
            Sign::Clock => self.clock.is_some(),
            Sign::Card => self.card.is_some(),
            Sign::Picture => self.picture.is_some(),
            Sign::Heat => self.heat.is_some(),
            Sign::Loss => self.loss.is_some(),
            Sign::Aircraft => self.aircraft.is_some(),
        }
    }

    fn heat_color(&self) -> u32 {
        match self.heat {
            Some(HOT..) => BAD,
            _ if self.warm => WARN,
            _ => TEXT,
        }
    }

    /// The settings with a place for what is shown whatever they say. It is left of the antennas: the others stay where they are
    pub fn seen(&self, set: &Set) -> Set {
        let mut set = *set;
        if self.warm && !has(&set, Sign::Heat) {
            set.when[Sign::Heat as usize] = When::Always;
        }
        set
    }

    pub fn is_empty(&self) -> bool {
        self.warnings.is_empty() && !Sign::ALL.iter().any(|s| self.has(*s))
    }
}

/// With the frame's corner at `(x, y)` of the canvas
pub fn draw(c: &mut impl Canvas, o: &Osd, set: &Set, (x, y): (i32, i32)) {
    let l = Layout::of(set);
    let mut pen = Pen { c, large: l.large, font: if l.large { Font::Body } else { Font::Small } };
    pen.row(o, set, (x + l.x, y + l.strip));
    pen.warnings(&o.warnings, (l.middle, l.frame.w), x, y + l.warn);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osd_set::STEPS;

    #[test]
    fn it_stays_on_the_screen() {
        for place in [Edge::Top, Edge::Bottom] {
            for side in [Side::Left, Side::Middle, Side::Right] {
                for (down, across) in [(-STEPS, -STEPS), (0, 0), (STEPS, STEPS)] {
                    for size in [Size::Normal, Size::Large] {
                        let set = Set { when: [When::Always; SIGNS], place, side, down, across, size };
                        let l = Layout::of(&set);
                        let (left, right) = ends(&set, l.large);
                        assert!(l.frame.y >= 0 && l.frame.y + l.frame.h <= HEIGHT, "{set:?}");
                        assert!(l.x + left >= 0 && l.x + right <= l.frame.w && l.frame.x >= 0 && l.frame.x + l.frame.w <= WIDTH, "{set:?} {l:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_hot_vtx_moves_no_other_sign() {
        for (side, size) in [(Side::Middle, Size::Normal), (Side::Middle, Size::Large), (Side::Right, Size::Normal)] {
            let set = Set { side, size, ..Set::default() };
            let (cool, hot) = (Layout::of(&set), Layout::of(&Osd { warm: true, ..Osd::default() }.seen(&set)));
            assert_eq!((cool.frame.x + cool.x, cool.frame.x + cool.middle, cool.large), (hot.frame.x + hot.x, hot.frame.x + hot.middle, hot.large), "{side:?}");
        }
    }

    #[test]
    fn numbers_with_their_units() {
        assert_eq!((bit_rate(24_310), bit_rate(8_440), bit_rate(0)), ("24Mbps".into(), "8.4Mbps".into(), "0.0Mbps".into()));
        assert_eq!([8327, 3599, 45_000, 59].map(time_left), ["2h18m", "59min", "12h", "0min"]);
    }
}
