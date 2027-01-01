//! All recordings, the newest first: pictures in a grid, under the day they are of. This month and the last days have a heading for
//! each day; what is older is under its month first. Short days share a line.

use std::ops::Range;

use home_ui::{Canvas, Edge, Font, Key, HEIGHT, WIDTH};

use crate::clips::Clip;
use crate::days::{moment, Day, Moment};
use crate::home::{Home, Wish};
use crate::icons::{self, Icon};
use crate::kit::{self, area, Area, ACCENT, BACK, DIM, HEADING, LIT, TEXT, TILE, WARN};
use crate::movie::{self, State};
use crate::previews::{self, Small};
use crate::receiver_pages;
use crate::recordings;
use crate::rows::Row;
use crate::slot::Is;
use crate::spots;
use crate::theme;

const LEFT: i32 = 90;
const COLUMNS: usize = 5;
const GAP: i32 = theme::APART;
/// A picture is shown as large as it is made
pub const W: i32 = previews::W as i32;
/// 16:9 in that width
pub const PICTURE: i32 = theme::PICTURE.1;
/// With who and when below it
pub const H: i32 = PICTURE + 50;
const STEP: i32 = W + GAP;
/// The corners of the one in focus
const LIT_ROUND: i32 = 14;
/// From a cell to the frame of the one in focus, with it
const FRAME: i32 = 7;
/// The page between its title and its foot
const TOP: i32 = 176;
const FOOT: i32 = 968;
pub const VIEW: i32 = FOOT - TOP;
const DAY: i32 = 52;
const MONTH: i32 = 66;
/// Between two lines, and what is more before a heading
const BETWEEN: i32 = 20;
const APART: i32 = 8;

/// A picture's place, from the top of the first line
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cell {
    x: i32,
    y: i32,
    /// Where its line begins, with its headings
    line: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Head {
    x: i32,
    y: i32,
    w: i32,
    /// The month; or the day, and its short form
    month: bool,
    long: String,
    short: String,
}

/// The recordings of one day
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// Where a month begins that has a heading
    pub month: Option<String>,
    pub day: Option<String>,
    pub clips: Range<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Gallery {
    /// The same without places, for the web page
    pub groups: Vec<Group>,
    when: Vec<Option<Moment>>,
    cells: Vec<Cell>,
    heads: Vec<Head>,
    tall: i32,
}

/// Where the next one goes
#[derive(Default)]
struct Pen {
    y: i32,
    /// Where the line begins that is written to; its pictures are at `y`
    line: i32,
    column: usize,
    began: bool,
}

impl Pen {
    /// A new line, `room` for its headings above
    fn line(&mut self, room: i32) {
        if self.began {
            self.y += H + BETWEEN + if room > 0 { APART } else { 0 };
        }
        (self.began, self.column, self.line) = (true, 0, self.y);
        self.y += room;
    }
}

fn column(n: usize) -> i32 {
    LEFT + n as i32 * STEP
}

/// The same day; those without one are together
fn of_one_day(a: &Option<Moment>, b: &Option<Moment>) -> bool {
    a.map(|m| m.day) == b.map(|m| m.day)
}

impl Gallery {
    /// `now`: seconds of the clock
    pub fn new(clips: &[Clip], now: i64) -> Self {
        let when: Vec<_> = clips.iter().map(|c| moment(c.when)).collect();
        // without a clock of today every day is an old one
        let today = moment(now).map_or(Day { year: 9999, month: 1, day: 1 }, |m| m.day);
        let mut g = Self::default();
        let (mut pen, mut month) = (Pen::default(), None);
        for group in when.chunk_by(of_one_day) {
            g.put(&mut pen, &mut month, group, today);
        }
        g.tall = if pen.began { pen.y + H } else { 0 };
        g.when = when;
        g
    }

    fn put(&mut self, pen: &mut Pen, month: &mut Option<Option<Day>>, group: &[Option<Moment>], today: Day) {
        let day = group[0].map(|m| m.day);
        let old = day.is_none_or(|d| !d.is_recent(today));
        let same = |other: Option<Day>| day == other || day.zip(other).is_some_and(|(a, b)| a.is_month_of(b));
        let new_month = old && !month.is_some_and(same);
        let above = if day.is_some() { DAY } else { 0 };
        let title = new_month.then(|| day.map_or("Unknown date".into(), |d| d.month(today)));
        let first = self.cells.len();
        self.groups.push(Group { month: title.clone(), day: day.map(|d| d.said(today, true)), clips: first..first + group.len() });
        if let Some(long) = title {
            pen.line(MONTH + above);
            self.heads.push(Head { x: LEFT, y: pen.line, w: COLUMNS as i32 * STEP - GAP, month: true, short: long.clone(), long });
            *month = Some(day);
        } else if !pen.began || pen.column + group.len() > COLUMNS || pen.y - pen.line == 0 {
            pen.line(above);
        }
        if let Some(day) = day {
            let w = group.len().min(COLUMNS - pen.column) as i32 * STEP - GAP;
            self.heads.push(Head { x: column(pen.column), y: pen.y - DAY, w, month: false, long: day.said(today, false), short: day.said(today, true) });
        }
        for _ in group {
            if pen.column == COLUMNS {
                pen.line(0);
            }
            self.cells.push(Cell { x: column(pen.column), y: pen.y, line: pen.line });
            pen.column += 1;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// How far the page is moved up so that this one is on it, with the headings of its line. No further than needed, and a line
    /// is never cut above
    pub fn follow(&self, sel: usize, scroll: i32) -> i32 {
        let Some(at) = self.cells.get(sel) else { return 0 };
        let least = at.y + H + 8 - VIEW;
        let first = self.cells.iter().map(|c| c.line).find(|line| *line >= least).unwrap_or(at.line);
        if scroll > at.line {
            at.line
        } else if scroll < least {
            first
        } else {
            scroll.min((self.tall - 1).max(0))
        }
    }

    /// Those that can be seen, also a part of them
    pub fn seen(&self, scroll: i32) -> Range<usize> {
        let first = self.cells.partition_point(|c| c.y + H <= scroll);
        first..self.cells.partition_point(|c| c.y < scroll + VIEW).max(first)
    }

    /// Along the days, or to the line above or below. The same one: there is nothing
    pub fn step(&self, sel: usize, key: Key) -> usize {
        let Some(at) = self.cells.get(sel) else { return 0 };
        let line = match key {
            Key::Left => return sel.saturating_sub(1),
            Key::Right => return (sel + 1).min(self.cells.len() - 1),
            Key::Up => self.cells[..sel].iter().rev().find(|c| c.y < at.y),
            Key::Down => self.cells[sel..].iter().find(|c| c.y > at.y),
            _ => None,
        };
        let Some(line) = line else { return sel };
        let to = self.cells.iter().enumerate().filter(|(_, c)| c.y == line.y).min_by_key(|(_, c)| (c.x - at.x).abs());
        to.map_or(sel, |(i, _)| i)
    }

    /// Whether every day on the page has room for its long name. Else all are short: one form for all of them
    fn says_long(&self, mut width: impl FnMut(&str) -> i32) -> bool {
        self.heads.iter().filter(|h| !h.month).all(|h| width(&h.long) <= h.w)
    }

    /// "14:32"
    pub fn time(&self, i: usize) -> String {
        self.when.get(i).copied().flatten().map_or(String::new(), Moment::time)
    }

    /// The month of this one. Not of what is on top: at the page's end that is an earlier one
    fn month(&self, sel: usize, now: i64) -> Option<String> {
        let day = self.when.get(sel).copied()??.day;
        Some(day.month(moment(now)?.day))
    }
}

/// The joystick on the setting above the pictures: in place of the number of one
pub const SETTING: i32 = -1;
/// What the joystick does on a recording, also on the first page
pub(crate) const HOLD: &str = "Press: play. Hold: options. Back: return.";
/// Between the title and how many there are
const SETTING_AT: Area = area(480, 70, 800, 68);
/// With its state below the name
const TALL_AT: Area = area(480, 58, 800, 100);
/// How many there are, right of it
const NOTE_AT: Area = area(1310, 84, LEFT + COLUMNS as i32 * STEP - GAP - 1310, 40);

/// Auto-record, as in Settings
pub fn setting_key(h: &Home, key: Key) -> Vec<Wish> {
    match key {
        Key::Ok | Key::Left | Key::Right => receiver_pages::press_record_all(h, key),
        _ => vec![],
    }
}

pub fn setting(h: &Home) -> Row<'static> {
    receiver_pages::record_with_card(h, SETTING)
}

fn draw_setting(c: &mut impl Canvas, h: &Home, focus: bool) {
    let row = setting(h);
    let b = if row.state.is_empty() { SETTING_AT } else { TALL_AT };
    kit::tile(c, b, theme::RADIUS, focus);
    let value = if focus { format!("‹ {} ›", row.value) } else { row.value.into_owned() };
    let label = row.label.unwrap_or_default();
    kit::right(c, Font::Body, b, theme::PAD, &value, TEXT);
    if row.state.is_empty() {
        kit::left(c, Font::Body, b, theme::PAD, &label, TEXT);
    } else {
        let room = b.w - 3 * theme::PAD - c.text_width(Font::Body, &value);
        kit::text(c, Font::Body, b.x + theme::PAD, b.y + 9, room, &label, TEXT);
        kit::text(c, Font::Small, b.x + theme::PAD, b.y + 54, room, &row.state, DIM);
    }
    kit::spot(c, b, spots::SETTING, 0, &label);
}

/// What the page says when it is empty. `trouble`: what went wrong with getting the card
pub fn empty(h: &Home, trouble: &str) -> String {
    match h.slot.is {
        _ if !trouble.is_empty() => trouble.into(),
        Is::Ready => "No recordings".into(),
        Is::AtTheComputer => "SD card in use by computer. Eject or unplug".into(),
        _ if h.slot.other_format().is_some() => format!("{}. Formatting erases all data", h.slot.why()),
        Is::Looks | Is::LetGo => "Mounting SD card".into(),
        Is::Missing | Is::Shut => h.slot.why(),
    }
}

pub fn note(h: &Home) -> String {
    match h.card.clips.len() {
        n if h.slot.cannot_write().is_some() => format!("{n} on the card. {}", h.slot.cannot_write().unwrap_or_default()),
        0 => String::new(),
        n if h.card.total > n => format!("Newest {n} of {}", h.card.total),
        n => format!("{n} on the card{}", h.card.waits.map_or(String::new(), |why| format!(". No previews: {why}"))),
    }
}

/// How long the nth is, that it is being recorded, or that it does not play (`false`); `None`: not known yet
pub fn length(h: &Home, i: usize) -> Option<(String, bool)> {
    match h.card.movies.get(i)? {
        m if m.state == State::Good => Some((movie::time(m.ms), true)),
        m if m.state == State::Recording => Some((movie::RECORDING.into(), true)),
        m if m.state != State::Unknown => Some(("Not playable".into(), false)),
        _ => None,
    }
}

/// "Whoop, Analog"
pub fn who(h: &Home, i: usize) -> String {
    let who = h.card.said(i).unwrap_or_default();
    if h.card.clips[i].parts > 0 {
        format!("{who} lossless")
    } else {
        who
    }
}

fn draw_picture(c: &mut impl Canvas, h: &Home, i: usize, b: Area) {
    match h.card.pictures.get(i).map(|p| &**p) {
        Some(small @ Small::There(_)) => small.draw(c, b),
        _ => {
            c.rect(b.x, b.y, b.w, b.h, 8, TILE);
            icons::draw(c, Icon::Play, b.x + b.w / 2, b.y + b.h / 2, DIM);
        }
    }
    if h.card.is_favourite(i) {
        c.rect(b.x + b.w - 54, b.y + 8, 46, 46, 10, BACK);
        icons::draw(c, Icon::Star, b.x + b.w - 31, b.y + 32, WARN);
    }
    let Some((said, plays)) = length(h, i) else { return };
    let color = if plays { TEXT } else { WARN };
    let w = c.text_width(Font::Small, &said);
    c.rect(b.x + b.w - w - 26, b.y + b.h - 46, w + 18, 38, 8, BACK);
    c.text(Font::Small, b.x + b.w - w - 17, b.y + b.h - 44, &said, color);
}

/// The nth recording: its picture, how long it is, who recorded it, and `when`: the day, where no heading says it, and the time. Without the name of its file: that says nothing
pub fn draw_cell(c: &mut impl Canvas, h: &Home, i: usize, (x, y): (i32, i32), when: [&str; 2], focus: bool) {
    if focus {
        // below the picture only as much as its own round corners need
        let hidden = h.card.pictures.get(i).is_some_and(|p| p.hides(W, PICTURE));
        let top = if hidden { PICTURE - LIT_ROUND } else { 0 };
        c.rect(x, y + top, W, H - top, LIT_ROUND, LIT);
    }
    draw_picture(c, h, i, area(x, y, W, PICTURE));
    let [day, when] = when;
    if !day.is_empty() {
        let w = c.text_width(Font::Small, day);
        c.rect(x + 8, y + 8, w + 18, 38, 8, BACK);
        c.text(Font::Small, x + 17, y + 10, day, TEXT);
    }
    let used = c.text_width(Font::Small, when);
    c.text(Font::Small, x + W - used - 12, y + PICTURE + 7, when, DIM);
    kit::text(c, Font::Small, x + 12, y + PICTURE + 7, W - used - 36, &who(h, i), TEXT);
    if focus {
        c.outline(x - FRAME, y - FRAME, W + 2 * FRAME, H + 2 * FRAME, Edge { radius: 20, width: 5 }, ACCENT);
    }
}

/// The joystick is down on the one at this place
pub fn press_cell(c: &mut impl Canvas, (x, y): (i32, i32)) {
    kit::pressed(c, area(x, y, W, H), 20 - FRAME, FRAME);
}

/// Beside the bar, while the page moves: the month that is reached
fn draw_month(c: &mut impl Canvas, g: &Gallery, sel: usize, scroll: i32, now: i64) {
    let Some(month) = g.month(sel, now) else { return };
    let w = c.text_width(Font::Strong, &month) + 48;
    let y = TOP + (i64::from(scroll) * i64::from(VIEW - 76) / i64::from((g.tall - VIEW).max(1))).clamp(0, i64::from(VIEW - 76)) as i32;
    let b = area(1840 - w, y, w, 76);
    kit::tile(c, b, 20, true);
    kit::center(c, Font::Strong, b, &month, TEXT);
}

/// How the page stands
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    pub sel: usize,
    pub scroll: i32,
    /// It is on its way through the months
    pub moves: bool,
    /// Letting go of the joystick is told: it can be held
    pub holds: bool,
    /// The joystick is down on the one in focus: kit::fills
    pub held: Option<i32>,
    pub on_setting: bool,
    /// What Home has to say
    pub notice: &'a str,
    /// Why the card did not come
    pub trouble: &'a str,
}

pub fn draw(c: &mut impl Canvas, h: &Home, g: &Gallery, v: View) {
    let View { sel, scroll, .. } = v;
    let on_setting = v.on_setting;
    let long = g.says_long(|text| c.text_width(Font::Body, text));
    for head in &g.heads {
        let y = TOP + head.y - scroll;
        if !(TOP - MONTH..FOOT).contains(&y) {
            continue;
        }
        if head.month {
            kit::text(c, Font::Strong, head.x, y + 6, head.w, &head.long, TEXT);
        } else {
            kit::text(c, Font::Body, head.x, y + 2, head.w, if long { &head.long } else { &head.short }, HEADING);
        }
    }
    for i in g.seen(scroll) {
        let at = (g.cells[i].x, TOP + g.cells[i].y - scroll);
        draw_cell(c, h, i, at, ["", &g.time(i)], i == sel && !on_setting);
        // the page's title and foot lie over it
        let (from, to) = (at.1.max(TOP - 10), (at.1 + H).min(FOOT));
        kit::spot(c, area(at.0, from, W, to - from), 0, i, &h.card.clips[i].name.to_string_lossy());
        if let Some(fills) = v.held.filter(|_| i == sel && !on_setting) {
            press_cell(c, at);
            kit::fills(c, area(at.0, at.1, W, PICTURE), fills);
        }
    }
    c.rect(0, 0, WIDTH, TOP - 10, 0, BACK);
    c.rect(0, FOOT, WIDTH, HEIGHT - FOOT, 0, BACK);
    c.text(Font::Title, LEFT, 66, "Recordings", TEXT);
    let (said, room) = (note(h), NOTE_AT);
    if c.text_width(Font::Small, &said) <= room.w {
        kit::right(c, Font::Small, room, 0, &said, DIM);
    } else {
        kit::text(c, Font::Small, room.x, room.y, room.w, &said, DIM);
    }
    draw_setting(c, h, on_setting);
    kit::scroll(c, area(1862, TOP, 12, VIEW), scroll, VIEW, g.tall);
    if v.moves {
        draw_month(c, g, sel, scroll, h.wall);
    }
    if g.cells.is_empty() {
        kit::center(c, Font::Body, area(LEFT, TOP, WIDTH - 2 * LEFT, VIEW), &empty(h, v.trouble), TEXT);
    }
    let (said, color) = match (v.notice, g.cells.is_empty()) {
        ("", true) if on_setting => ("Left, Right: change. Back: return.", DIM),
        ("", false) if on_setting => ("Left, Right: change. Down: recordings. Back: return.", DIM),
        ("", true) if !v.trouble.is_empty() && h.slot.is == Is::LetGo => ("Press: try again. Back: return.", TEXT),
        ("", true) => ("Back: return.", DIM),
        ("", false) if !v.holds => ("Press: play. Press twice: options. Back: return.", DIM),
        ("", false) => (HOLD, DIM),
        _ => (v.notice, TEXT),
    };
    kit::text(c, Font::Small, LEFT, 994, WIDTH - 2 * LEFT, said, color);
}

/// A press, or one that was held
pub fn open(n: usize, sel: usize, held: bool) -> Option<Wish> {
    (sel < n).then_some(Wish::Card(if held { recordings::Wish::Open(sel) } else { recordings::Wish::Play(sel) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_page_says_why() {
        let mut h = Home::default();
        let mut said = |is, trouble| {
            h.slot.is = is;
            empty(&h, trouble)
        };
        assert_eq!([said(Is::Looks, ""), said(Is::LetGo, "")], ["Mounting SD card"; 2]);
        assert_eq!(said(Is::AtTheComputer, ""), "SD card in use by computer. Eject or unplug");
        assert_eq!((said(Is::Ready, ""), said(Is::Missing, "")), ("No recordings".into(), "No SD card".into()));
        assert_eq!(said(Is::LetGo, "It did not come"), "It did not come");
    }

    /// Ten pixels a letter: what is written, from where to where, and its line
    #[derive(Default)]
    struct Seen(Vec<(i32, i32, i32, String)>);

    impl Canvas for Seen {
        fn rect(&mut self, _: i32, _: i32, _: i32, _: i32, _: i32, _: u32) {}
        fn outline(&mut self, _: i32, _: i32, _: i32, _: i32, _: home_ui::Edge, _: u32) {}
        fn text(&mut self, font: Font, x: i32, y: i32, text: &str, _: u32) {
            let w = self.text_width(font, text);
            self.0.push((x, x + w, y, text.into()));
        }
        fn text_width(&mut self, _: Font, text: &str) -> i32 {
            10 * i32::try_from(text.chars().count()).unwrap()
        }
        fn line_height(&mut self, _: Font) -> i32 {
            30
        }
        fn wipe(&mut self, _: [i32; 4]) {}
        fn paint(&mut self, _: u64, _: [i32; 4], _: home_ui::Pixels) {}
    }

    /// Below a picture that hides it, the ground of the one in focus is not drawn. Without a picture, or with a narrower one, it is whole
    #[test]
    fn only_the_foot_of_a_lit_cell_is_drawn() {
        let clip = Clip { name: "A.MOV".into(), when: NOW, bytes: 5, parts: 0 };
        let there = |w: usize, h: usize| Small::There(previews::Picture::of(w, h, &vec![0; w * h]).unwrap());
        for (small, is_hidden) in [(there(328, 184), true), (there(246, 185), false), (Small::NotYet, false), (Small::None, false)] {
            let (clips, pictures) = ([clip.clone()], [std::rc::Rc::new(small)]);
            let h = Home { card: recordings::Card { clips: &clips, pictures: &pictures, ..Default::default() }, ..Home::default() };
            let mut c = crate::testing::Shapes::default();
            draw_cell(&mut c, &h, 0, (90, 748), ["", ""], true);
            let lit = c.grounds.iter().find(|(_, color)| *color == LIT).unwrap().0;
            let top = if is_hidden { PICTURE - LIT_ROUND } else { 0 };
            assert_eq!(lit, area(90, 748 + top, W, H - top), "{:?}", pictures[0].hides(W, PICTURE));
        }
    }

    /// Why nothing will be recorded, as in Settings: the row is the only place that says it here
    #[test]
    fn the_setting_says_its_state() {
        let mut h = Home::default();
        h.slot.is = Is::Missing;
        const WHY: &str = "a reason that is far too long for the room between the name of the setting and its value";
        for focus in [false, true] {
            let mut c = Seen::default();
            draw_setting(&mut c, &h, focus);
            assert!(c.0.iter().any(|(.., said)| said == "No SD card"), "{:?}", c.0);
        }
        h.slot = crate::slot::State::shut(WHY);
        let mut c = Seen::default();
        draw_setting(&mut c, &h, true);
        let [value, name, state] = &c.0[..] else { panic!("{:?}", c.0) };
        assert!(name.1 < value.0 && state.1 < value.0 && name.2 + 30 <= state.2 && state.2 + 30 < TOP, "one over the other: {:?}", c.0);
        h.slot.is = Is::Ready;
        let mut c = Seen::default();
        draw_setting(&mut c, &h, false);
        assert_eq!(c.0.len(), 2, "nothing to say: {:?}", c.0);
    }

    /// 12:07 UTC: no time zone has midnight then or in the seconds before, which would share one day's clips between two
    const NOW: i64 = 1_782_043_620;
    const A_DAY: i64 = 86_400;

    /// So many, so many days ago
    fn gallery(days: &[(i64, usize)]) -> Gallery {
        let clips: Vec<_> = days.iter().flat_map(|(ago, n)| (0..*n as i64).map(move |i| Clip { when: NOW - ago * A_DAY - i, ..Clip::default() })).collect();
        Gallery::new(&clips, NOW)
    }

    fn at(g: &Gallery) -> Vec<(i32, i32)> {
        g.cells.iter().map(|c| ((c.x - LEFT) / STEP, c.y)).collect()
    }

    fn heads(g: &Gallery) -> Vec<&str> {
        g.heads.iter().map(|h| &*h.long).collect()
    }

    #[test]
    fn short_days_share_a_line() {
        let g = gallery(&[(0, 3), (1, 2), (2, 1), (3, 5)]);
        let second = DAY + H + BETWEEN + APART + DAY;
        let third = second + H + BETWEEN + APART + DAY;
        assert_eq!(at(&g)[..6], [(0, DAY), (1, DAY), (2, DAY), (3, DAY), (4, DAY), (0, second)]);
        assert_eq!((at(&g)[6], at(&g)[10], g.tall), ((0, third), (4, third), third + H));
        assert_eq!(heads(&g)[..2], ["Today", "Yesterday"]);
    }

    #[test]
    fn all_days_have_one_form() {
        let letters = |text: &str| text.len() as i32 * 12;
        assert!(gallery(&[(0, 5), (1, 5)]).says_long(letters));
        // one that has room for its long name is short, too, as its neighbour has none
        assert!(!gallery(&[(0, 5), (3, 1)]).says_long(|text| if text.len() > 12 { 9999 } else { letters(text) }));
        // the web page always has the short ones
        assert!(gallery(&[(3, 1)]).groups[0].day.as_ref().is_some_and(|d| d.len() <= 10), "{:?}", gallery(&[(3, 1)]).groups[0].day);
    }

    #[test]
    fn a_long_day_goes_on() {
        let g = gallery(&[(0, 7), (1, 1)]);
        let second = DAY + H + BETWEEN;
        assert_eq!(at(&g)[5..7], [(0, second), (1, second)]);
        // a heading in the middle of a day's line would say that the day begins there
        assert_eq!(at(&g)[7].1, second + H + BETWEEN + APART + DAY);
        assert_eq!((g.step(3, Key::Down), g.step(4, Key::Down), g.step(6, Key::Up), g.step(6, Key::Down), g.step(7, Key::Down)), (6, 6, 1, 7, 7));
        assert_eq!((g.step(0, Key::Up), g.step(0, Key::Left), g.step(4, Key::Right), g.step(7, Key::Right)), (0, 0, 5, 7));
    }

    #[test]
    fn older_ones_are_under_their_month() {
        let g = gallery(&[(0, 1), (60, 2), (400, 1)]);
        let months: Vec<_> = g.heads.iter().filter(|h| h.month).map(|h| &*h.long).collect();
        assert_eq!((months.len(), months[1].len() > 5), (2, true));
        assert_eq!(g.heads.len(), 5);
        assert_eq!((g.month(1, NOW), g.month(3, NOW), g.month(9, NOW)), (Some(months[0].into()), Some(months[1].into()), None));
        let unset = Gallery::new(&[Clip { when: NOW, ..Clip::default() }, Clip { when: 5, ..Clip::default() }, Clip { when: 4, ..Clip::default() }], NOW);
        assert_eq!((heads(&unset), at(&unset)[2].0), (vec!["Today", "Unknown date"], 1));
    }

    #[test]
    fn the_page_moves_no_further_than_needed() {
        let g = gallery(&[(0, 5), (1, 5), (2, 5), (3, 5), (4, 33)]);
        assert_eq!((g.follow(0, 0), g.follow(4, 0)), (0, 0));
        let down = g.follow(10, 0);
        assert!(g.cells.iter().any(|c| c.line == down) && down > 0);
        assert_eq!((g.follow(5, down), g.follow(0, down)), (down.min(g.cells[5].line), 0));
        for from in 0..g.cells.len() {
            for to in 0..g.cells.len() {
                let scroll = g.follow(to, g.follow(from, 0));
                let c = g.cells[to];
                // what is seen is all that is in memory: 4 lines, 2.4 MB
                assert!(g.seen(scroll).len() <= 4 * COLUMNS);
                assert!(c.line >= scroll && c.y + H <= scroll + VIEW && g.seen(scroll).contains(&to), "{from} {to}");
            }
        }
        let none = gallery(&[]);
        assert_eq!((none.follow(3, 500), none.seen(0), none.step(2, Key::Down), open(0, 0, false)), (0, 0..0, 0, None));
    }
}
