//! How a panel over a picture looks, whatever is in it: where it lies, its ground, a tile, its text. Only drawing: no keys, and
//! nothing about a receiver. bar.rs has the receivers' panels, dji_panel.rs the one over DJI's picture.

use std::rc::Rc;

use home_ui::{Canvas, Edge, Font, Pixels, HEIGHT, WIDTH};

use crate::behind::{Tint, RADIUS};
use crate::blur::Soft;
use crate::grain;
use crate::kit::{self, area, Area, ACCENT, BACK, BAD, BUSY, DIM, EDGE, GREY, LIT, TEXT, TILE, WARN};
use crate::levels::TRAIL_LONG;
use crate::osd_signs::lost;
use crate::spots::Spot;
pub(crate) use crate::theme::LETTER_EDGE;
use crate::theme::{over, OFF_OVER};
pub use crate::theme::{DIM_OVER, LIT_OVER, PANEL as GROUND, SCANNED};

// Over a picture, which stays visible through it. Straight alpha, as the toolkit takes them
pub const TILE_OVER: u32 = over(0x8c, TILE);
/// The foot below SCANNED. Both are solid, the settings change nothing about them. The one is much brighter than the other, so whatever is
/// seen through the tiles beside it, one of the two is far from that also for an eye that sees no colours
pub const SCANNED_FOOT: u32 = 0xff00_0000;
/// As high as the line of its level needs
const FOOT_H: i32 = 28;
const PASSED_GAP: i32 = 4;
/// It has just listened there, the last one first: less of both, whatever the settings are. Over a dark picture the head is seen to fade,
/// over snow the foot
pub const TRAIL: [[u32; 2]; TRAIL_LONG] = [trail(0x54, 0xb0), trail(0x34, 0x70), trail(0x18, 0x38)];

const fn trail(head: u32, foot: u32) -> [u32; 2] {
    [over(head, SCANNED), over(foot, SCANNED_FOOT)]
}
pub const OUTLINE: u32 = 0x80ff_ffff;
/// Below a value: opaque, so the filled part can be told from it on any ground
pub const TRACK: u32 = EDGE;

/// Over the front camera the letters are as bright as can be
const ROOM_LETTER: u32 = 0xffff_ffff;

/// From the edges of the screen
pub const MARGIN: i32 = 34;
/// Where a panel ends below, unless its caller has less room
pub const FOOT: i32 = HEIGHT - MARGIN;
/// Of a panel that is a row of tiles
pub const ROW_H: i32 = 228;
pub const PAD: i32 = 20;
pub const TILE_H: i32 = 122;
const LINE_H: i32 = 36;

/// Where it comes from
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Foot,
    Left,
    Right,
}

/// In the middle of that side. `foot`: where the screen ends for it, FOOT or higher
pub const fn place(side: Side, w: i32, h: i32, foot: i32) -> Area {
    let (across, down) = ((WIDTH - w) / 2, MARGIN + (foot - MARGIN - h) / 2);
    match side {
        Side::Top => area(across, MARGIN, w, h),
        Side::Foot => area(across, foot - h, w, h),
        Side::Left => area(MARGIN, down, w, h),
        Side::Right => area(WIDTH - MARGIN - w, down, w, h),
    }
}

/// `alone`: the screen is only as large as the panel, and what is not drawn is the picture. All of it anew then: half-transparent
/// colours laid over the last frame would add up
pub fn ground(c: &mut impl Canvas, b: Area, alone: bool, color: u32) {
    if alone {
        c.wipe([b.x, b.y, b.w, b.h]);
    }
    c.rect(b.x, b.y, b.w, b.h, RADIUS, color);
}

/// A tile. `id`: what it is; each panel has its own numbers
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tile {
    pub id: i32,
    pub label: String,
    pub value: String,
    /// Of the value; `None`: the usual one
    pub color: Option<u32>,
    /// Percent of a line below, and its colour
    pub part: Option<i32>,
    pub line: Option<u32>,
    /// Up and Down change it
    pub steps: bool,
    /// Not now: grey, with a short reason as its value
    pub locked: bool,
}

/// How the joystick is on it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    No,
    Yes,
    /// It has to be pressed once more, or has a new value that waits
    Asks,
    /// The joystick is elsewhere; a receiver listens there at this moment. Only its ground, no border: that is the joystick's alone
    Listens,
    /// It has just moved on from there, so many channels ago: a place in `TRAIL`
    Passed(usize),
}

/// The ground of a tile, of whatever is in it
pub fn plate(c: &mut impl Canvas, b: Area, radius: i32, focus: Focus) {
    let (ground, edge) = match focus {
        Focus::Listens => return scanned(c, b, radius),
        Focus::Passed(ago) => return passed(c, b, radius, ago),
        Focus::Asks => (LIT_OVER, (4, WARN)),
        Focus::Yes => (LIT_OVER, (4, ACCENT)),
        Focus::No => (TILE_OVER, (1, OUTLINE)),
    };
    c.rect(b.x, b.y, b.w, b.h, radius, ground);
    c.outline(b.x, b.y, b.w, b.h, Edge { radius, width: edge.0 }, edge.1);
}

/// The tile that a receiver listens to, on a panel or a page. No border: that is the joystick's
pub fn scanned(c: &mut impl Canvas, b: Area, radius: i32) {
    c.rect(b.x, b.y, b.w, b.h, radius, SCANNED_FOOT);
    c.rect(b.x, b.y, b.w, b.h - FOOT_H, radius, SCANNED);
}

/// A tile that it has just left, `ago` channels before: the two parts of `scanned`, seen through. Neither covers the other, and with the
/// gap both take no longer to paint than one ground over all of it
pub fn passed(c: &mut impl Canvas, b: Area, radius: i32, ago: usize) {
    let [head, foot] = TRAIL[ago.min(TRAIL_LONG - 1)];
    c.rect(b.x, b.y, b.w, b.h - FOOT_H, radius, head);
    let h = FOOT_H - PASSED_GAP;
    c.rect(b.x, b.y + b.h - h, b.w, h, h / 2, foot);
}

/// The head of a tile that is `passed`
#[cfg(test)]
pub fn head(b: Area) -> Area {
    area(b.x, b.y, b.w, b.h - FOOT_H)
}

/// The colour of letters on `plate`
pub fn on_scanned(focus: Focus, color: u32) -> u32 {
    if focus == Focus::Listens {
        BACK
    } else {
        color
    }
}

/// `large`: the font of its value where there is room
pub fn tile(c: &mut impl Canvas, b: Area, t: &Tile, focus: Focus, large: Font) {
    let tall = if large == Font::Title { 58 } else { 42 };
    let (upper, lower) = (area(b.x + 8, b.y + 10, b.w - 16, 40), area(b.x + 8, b.y + 52, b.w - 16, tall));
    plate(c, b, 18, focus);
    kit::center(c, Font::Small, upper, &t.label, DIM_OVER);
    let fits = [large, Font::Strong].into_iter().find(|f| !t.locked && c.text_width(*f, &t.value) <= lower.w);
    let color = match focus {
        _ if t.locked => DIM_OVER,
        Focus::Asks => WARN,
        _ => t.color.unwrap_or(TEXT),
    };
    kit::center(c, fits.unwrap_or(Font::Small), lower, &t.value, color);
    tell_cut(c, &t.label, upper.w);
    tell_cut(c, &t.value, lower.w);
    if let Some(part) = t.part.filter(|_| !t.locked) {
        let w = b.w - 48;
        c.rect(b.x + 24, b.y + 102, w, 8, 4, TRACK);
        c.rect(b.x + 24, b.y + 102, (part * w / 100).clamp(8, w), 8, 4, t.line.unwrap_or(ACCENT));
    }
}

/// test/bars.sh looks for it
pub fn tell_cut(c: &mut impl Canvas, text: &str, w: i32) {
    if cfg!(not(target_os = "android")) && c.text_width(Font::Small, text) > w {
        eprintln!("bar: cut off: {text}");
    }
}

/// In two lines where one is too narrow
pub fn fold<'t>(c: &mut impl Canvas, text: &'t str, w: i32) -> [&'t str; 2] {
    let mut end = text.len();
    while c.text_width(Font::Small, &text[..end]) > w {
        let Some(cut) = text[..end].rfind(' ') else { return [text, ""] };
        end = cut;
    }
    [&text[..end], text[end..].trim_start()]
}

/// What core.display says over a picture at other times: its own signs are gone while a panel is open
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Signs {
    /// Since how many seconds it records
    pub recording: Option<i64>,
    /// Percent of the battery, only when it is low
    pub battery: Option<i32>,
    /// Since how many seconds the signal is lost: a panel hides the strip, which says so otherwise
    pub lost: Option<i64>,
}

pub fn clock(s: i64) -> String {
    match s {
        ..3600 => format!("{:02}:{:02}", s / 60, s % 60),
        _ => format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60),
    }
}

impl Signs {
    /// At the right end of `b`. The room that is left
    pub fn draw(self, c: &mut impl Canvas, b: Area) -> Area {
        const DOT: i32 = 18;
        let mut left = b;
        if let Some(s) = self.lost {
            let said = lost(s);
            kit::right(c, Font::Small, left, 0, &said, BAD);
            left.w -= c.text_width(Font::Small, &said) + 24;
        }
        if let Some(s) = self.recording {
            let said = clock(s);
            let w = c.text_width(Font::Small, &said) + DOT + 8;
            c.rect(left.x + left.w - w, left.y + (left.h - DOT) / 2, DOT, DOT, DOT / 2, BUSY);
            kit::right(c, Font::Small, left, 0, &said, TEXT);
            left.w -= w + 24;
        }
        if let Some(percent) = self.battery {
            let said = format!("Battery {percent}%");
            kit::right(c, Font::Small, left, 0, &said, BAD);
            left.w -= c.text_width(Font::Small, &said) + 24;
        }
        left
    }
}

/// The lines at a panel's foot, `lines` of them: what it has to say, folded, and what the buttons do in the last one if there is
/// room. The signs are at its right end
pub fn foot(c: &mut impl Canvas, b: Area, lines: i32, (say, color): (&str, u32), keys: &str, signs: Signs) {
    let said = fold(c, say, b.w - 8);
    let row = |i: i32| area(b.x, b.y + i * LINE_H, b.w, LINE_H);
    let last = signs.draw(c, row(lines - 1));
    for (i, text) in (0..lines).zip(said).filter(|(_, text)| !text.is_empty()) {
        let line = if i == lines - 1 { last } else { row(i) };
        kit::left(c, Font::Small, line, 4, text, color);
        tell_cut(c, text, line.w - 8);
    }
    if lines > 2 || said[1].is_empty() {
        kit::left(c, Font::Small, last, 4, keys, DIM_OVER);
        tell_cut(c, keys, last.w - 8);
    }
}

pub const fn foot_h(lines: i32) -> i32 {
    lines * LINE_H
}

/// A panel, or a page of Home, over a picture that is to be seen through it: the same, drawn in the colours for that. `on` false: as it is
pub struct Over<'c, C: Canvas> {
    pub c: &'c mut C,
    pub on: bool,
    /// How dark all of it is
    pub tint: Tint,
    /// No panel's ground is below the buttons, over the room: they have their own
    pub bare: bool,
    /// It is on a background, which is seen a little through its tiles
    pub sky: bool,
    /// That background, blurred: the ground of what lies on it. `None`: it is as sharp there
    pub soft: Option<Rc<Soft>>,
    /// What lies on it already: x, y, width, height
    pub lies: Vec<[i32; 4]>,
    /// Where these buttons lie, and the radius of their corners
    pub buttons: Vec<(Area, i32)>,
    pub spots: Vec<Spot>,
}

impl<'c, C: Canvas> Over<'c, C> {
    pub fn new(c: &'c mut C, on: bool) -> Self {
        Self { c, on, tint: Tint::default(), bare: false, sky: false, soft: None, lies: vec![], buttons: vec![], spots: vec![] }
    }
}

fn holds([x, y, w, h]: [i32; 4], [a, b, c, d]: [i32; 4]) -> bool {
    a >= x && b >= y && a + c <= x + w && b + d <= y + h
}

impl<C: Canvas> Over<'_, C> {
    /// Something is seen through it, be it Home's own background
    fn is_over(&self) -> bool {
        self.on || self.sky
    }

    /// A tile, or what lies below a caption: the background is seen through it, and without steps
    fn on_sky(&mut self, place: [i32; 4], radius: i32, color: u32) {
        let color = self.tint.on_background(color);
        // a caption on a picture, a badge on a tile: what is below them is no background
        let is_on_it = !self.lies.iter().any(|on| holds(*on, place));
        self.lies.push(place);
        match self.soft.clone().filter(|_| is_on_it) {
            Some(soft) => self.c.tile(place, radius, color, Rc::new(move |px, within, place, radius, color| soft.tile(px, within, place, radius, color))),
            None => self.c.tile(place, radius, color, Rc::new(grain::tile)),
        }
    }
}

impl<C: Canvas> Canvas for Over<'_, C> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: u32) {
        if let (TILE | BACK | LIT, true, false) = (color, self.sky, self.on) {
            return self.on_sky([x, y, w, h], radius, color);
        }
        let color = match color {
            TILE if self.on => TILE_OVER,
            LIT if self.on => LIT_OVER,
            _ => color,
        };
        let color = match color {
            TILE_OVER | LIT_OVER if self.bare => {
                self.buttons.push((area(x, y, w, h), radius));
                self.tint.button(color == LIT_OVER)
            }
            TILE_OVER | LIT_OVER => self.tint.tile(color),
            GROUND if self.on => self.tint.of(GROUND),
            _ => color,
        };
        self.c.rect(x, y, w, h, radius, color);
    }
    fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, edge: Edge, color: u32) {
        let color = if self.is_over() && color == EDGE { OUTLINE } else { color };
        if self.is_over() && matches!(color, OUTLINE | ACCENT | WARN) {
            self.c.outline(x - 2, y - 2, w + 4, h + 4, Edge { radius: edge.radius + 2, width: 2 }, LETTER_EDGE);
        }
        self.c.outline(x, y, w, h, edge, color);
    }
    fn text(&mut self, font: Font, x: i32, y: i32, text: &str, color: u32) {
        // dark letters are on a light ground of their own
        let edge = (self.is_over() && color != BACK).then_some((LETTER_EDGE, if font == Font::Title { 2 } else { 1 }));
        let color = match color {
            TEXT | DIM | DIM_OVER if self.sky || self.on && self.bare => ROOM_LETTER,
            GREY if self.is_over() => OFF_OVER,
            DIM if self.on => DIM_OVER,
            _ => color,
        };
        match edge {
            Some(edge) => self.c.edged(font, x, y, text, color, edge),
            None => self.c.text(font, x, y, text, color),
        }
    }
    fn text_width(&mut self, font: Font, text: &str) -> i32 {
        self.c.text_width(font, text)
    }
    fn line_height(&mut self, font: Font) -> i32 {
        self.c.line_height(font)
    }
    fn wipe(&mut self, area: [i32; 4]) {
        self.c.wipe(area);
    }
    fn paint(&mut self, what: u64, area: [i32; 4], f: Pixels) {
        if self.sky {
            self.lies.push(area);
        }
        self.c.paint(what, area, f);
    }
    fn has_edges(&self) -> bool {
        self.is_over()
    }
    fn spot(&mut self, [x, y, w, h]: [i32; 4], line: u8, at: usize, what: &str) {
        self.spots.push(Spot::new(area(x, y, w, h), line, at, what));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_they_lie() {
        assert_eq!(place(Side::Foot, 1736, ROW_H, FOOT), area(92, 818, 1736, 228));
        assert_eq!(place(Side::Top, 760, ROW_H, FOOT), area(580, 34, 760, 228));
        assert_eq!(place(Side::Right, 1108, 1012, FOOT), area(778, 34, 1108, 1012));
        assert_eq!(place(Side::Left, 1800, 1012, FOOT), area(34, 34, 1800, 1012));
        assert_eq!(place(Side::Foot, 1736, ROW_H, 920), area(92, 692, 1736, 228));
    }

    /// Also at 80 % transparency it has to be seen which channels are scanned
    #[test]
    fn where_a_receiver_listens_is_seen_at_each_setting() {
        use crate::behind::{contrast, on};
        use crate::testing::Shapes;
        let ground = |tint: Tint, focus: Focus| {
            let mut c = Shapes::default();
            let mut over = Over { tint, ..Over::new(&mut c, true) };
            plate(&mut over, area(0, 0, 100, 50), 16, focus);
            c.grounds.iter().map(|(_, color)| *color).collect::<Vec<_>>()
        };
        let between = |a: u32, b: u32| {
            let (a, b) = (contrast(a, 0), contrast(b, 0));
            a.max(b) / a.min(b)
        };
        for (darkness, through) in (0..=100).step_by(10).flat_map(|d| (0..=100).step_by(10).map(move |t| (d, t))) {
            let tint = Tint::from_settings(&darkness.to_string(), &through.to_string());
            let how = format!("darkness {darkness}, transparency {through}");
            assert_eq!([0, 1, 2].map(|n| ground(tint, Focus::Passed(n))), TRAIL.map(Vec::from), "{how}");
            for picture in [0xff00_0000, 0xffff_ffff] {
                let below = on(picture, tint.of(GROUND));
                // by its brightness alone, whatever the colours are: the least for what is no text (WCAG 2.2, 1.4.11)
                for beside in [Focus::No, Focus::Yes, Focus::Passed(0)].into_iter().flat_map(|focus| ground(tint, focus)).map(|color| on(below, color)) {
                    let far = between(SCANNED, beside).max(between(SCANNED_FOOT, beside));
                    assert!(far >= 3.0, "{how}, {picture:x}: {far:.2} beside {beside:x}");
                }
                // each step is nearer to the ground of the panel, and the last one is still another: by its head or by its foot, as above
                let far = |c: u32| [16, 8, 0].map(|at| (c >> at & 255).abs_diff(below >> at & 255)).iter().sum::<u32>();
                let steps = [[SCANNED, SCANNED_FOOT], TRAIL[0], TRAIL[1], TRAIL[2], [0, 0]]
                    .map(|two| two.map(|color| far(on(below, color))).into_iter().max().unwrap());
                assert!(steps.windows(2).all(|s| s[0] > s[1] + 20), "{how}, {picture:x}: {steps:?}");
            }
        }
        // and no letter on it is lost on a page, where no edge is round it (WCAG 2.2, 1.4.3)
        for [head, _] in TRAIL {
            assert!(between(TEXT, on(TILE, head)) >= 4.5, "{head:x}: {:.2}", between(TEXT, on(TILE, head)));
        }
        // the two parts are beside each other: less to paint than one ground was. And no border: that is the joystick's
        let (mut c, b) = (Shapes::default(), area(10, 20, 208, 96));
        plate(&mut c, b, 18, Focus::Passed(0));
        let [(head, _), (foot, _)] = c.grounds[..] else { panic!("{:?}", c.grounds) };
        assert_eq!((head.y, foot.y + foot.h, foot.y - head.y - head.h, c.borders.len()), (b.y, b.y + b.h, PASSED_GAP, 0));
        // the settings do not get at it, and the picture neither
        for through in [0, 100] {
            let mut c = Shapes::default();
            let mut over = Over { tint: Tint::from_settings("100", &through.to_string()), ..Over::new(&mut c, true) };
            plate(&mut over, area(0, 0, 100, 90), 16, Focus::Listens);
            assert_eq!((c.grounds, c.borders), (vec![(area(0, 0, 100, 90), SCANNED_FOOT), (area(0, 0, 100, 62), SCANNED)], vec![]));
        }
        assert_eq!(((SCANNED & SCANNED_FOOT) >> 24, on_scanned(Focus::Listens, TEXT), on_scanned(Focus::Passed(0), TEXT)), (255, BACK, TEXT));
    }

    /// Over a picture each text is one call with its edge, narrow round thin letters, which look doubled with a wide one: five calls each cost the channels twice the time
    #[test]
    fn letters_and_edge_are_one() {
        #[derive(Default)]
        struct Texts(Vec<(Font, Option<(u32, i32)>)>);
        impl Canvas for Texts {
            fn rect(&mut self, _: i32, _: i32, _: i32, _: i32, _: i32, _: u32) {}
            fn outline(&mut self, _: i32, _: i32, _: i32, _: i32, _: Edge, _: u32) {}
            fn text(&mut self, font: Font, _: i32, _: i32, _: &str, _: u32) {
                self.0.push((font, None));
            }
            fn edged(&mut self, font: Font, _: i32, _: i32, _: &str, _: u32, edge: (u32, i32)) {
                self.0.push((font, Some(edge)));
            }
            fn text_width(&mut self, _: Font, _: &str) -> i32 {
                0
            }
            fn line_height(&mut self, _: Font) -> i32 {
                0
            }
            fn wipe(&mut self, _: [i32; 4]) {}
            fn paint(&mut self, _: u64, _: [i32; 4], _: Pixels) {}
        }
        let mut seen = Texts::default();
        for (on, font, color) in
            [(true, Font::Small, TEXT), (true, Font::Body, TEXT), (true, Font::Title, DIM), (true, Font::Strong, BACK), (false, Font::Small, TEXT)]
        {
            Over::new(&mut seen, on).text(font, 0, 0, "R5", color);
        }
        let edge = |by| Some((LETTER_EDGE, by));
        assert_eq!(seen.0, [(Font::Small, edge(1)), (Font::Body, edge(1)), (Font::Title, edge(2)), (Font::Strong, None), (Font::Small, None)]);
    }

    #[test]
    fn the_time() {
        assert_eq!((clock(59), clock(3599), clock(3723)), ("00:59".into(), "59:59".into(), "1:02:03".into()));
    }

    /// On the background a tile has it blurred below it, all of it. On a tile or on a picture it lies on that
    #[test]
    fn only_the_background_is_blurred() {
        for (dark, through) in [("80", "60"), ("20", "100"), ("100", "0")] {
            on_a_background(Tint::from_settings(dark, through));
        }
    }

    fn on_a_background(tint: Tint) {
        const ALL: [i32; 4] = [0, 0, WIDTH, HEIGHT];
        let sharp: Vec<u32> = (0..WIDTH * HEIGHT).map(|at| if at % WIDTH / 7 % 2 == 0 { 0xff00_0000 } else { 0xff5c_5c5c }).collect();
        let soft = Rc::new(Soft::of_picture(&sharp, 30));
        std::env::set_var("TG_UI_FONTS", std::path::Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
        let mut screen = home_ui::Screen::unseen(c"blur").unwrap();
        let c = screen.canvas();
        c.pixels(0, 0, WIDTH, HEIGHT).unwrap().copy_from_slice(&sharp);
        let mut o = Over { sky: true, tint, soft: Some(soft.clone()), ..Over::new(c, false) };
        o.rect(100, 100, 600, 400, 24, TILE);
        o.rect(150, 150, 200, 100, 8, LIT);
        o.paint(1, [900, 100, 300, 200], Rc::new(|_, _, _| 0xffff_ffff));
        o.rect(910, 110, 100, 40, 0, BACK);
        let mut want = sharp.clone();
        soft.tile(&mut want, ALL, [100, 100, 600, 400], 24, tint.button(false));
        grain::tile(&mut want, ALL, [150, 150, 200, 100], 8, tint.button(true));
        for y in 100..300 {
            want[(y * WIDTH + 900) as usize..][..300].fill(0xffff_ffff);
        }
        grain::tile(&mut want, ALL, [910, 110, 100, 40], 0, 0xb400_0000 | (BACK & 0xff_ffff));
        assert!(c.pixels(0, 0, WIDTH, HEIGHT).unwrap() == want);
        // no stripe is left in it
        let row = &want[(400 * WIDTH + 200) as usize..][..400];
        let green = row.iter().map(|p| p >> 8 & 255);
        assert!(green.clone().max().unwrap() - green.min().unwrap() <= 2);
    }
}
