//! A page that is a title and rows, as every page but the first one is.

use std::borrow::Cow;

use home_ui::{Canvas, Font};

use crate::field::{Field, Slide};
use crate::kit::{self, area, Area};
use crate::theme;

#[derive(Clone, Debug, Default)]
pub struct Row<'a> {
    /// `None`: none, as in a log's line of its page
    pub label: Option<Cow<'a, str>>,
    /// At the foot while the row is in focus: what it does or costs. Empty when the name says it
    pub help: Cow<'a, str>,
    /// In the row: how it is now, or why it cannot be changed
    pub state: Cow<'a, str>,
    pub value: Cow<'a, str>,
    /// What it is, whatever its place
    pub id: i32,
    /// Of the value, or of a log line
    pub color: Option<u32>,
    /// The signal's bars
    pub bars: Option<i32>,
    /// Left and Right change it
    pub turns: bool,
    /// It is a number, with a slider: held, they go on
    pub slide: Option<Slide>,
    /// Percent of a bar below
    pub part: Option<i32>,
    /// A line of a log: small, the time and who first
    pub is_log: bool,
    /// It cannot be pressed now: grey
    pub is_off: bool,
}

impl<'a> Row<'a> {
    pub fn new(id: i32, label: impl Into<Cow<'a, str>>) -> Self {
        Self { id, label: Some(label.into()), ..Self::default() }
    }
    pub fn help(self, help: impl Into<Cow<'a, str>>) -> Self {
        Self { help: help.into(), ..self }
    }
    pub fn state(self, state: impl Into<Cow<'a, str>>) -> Self {
        Self { state: state.into(), ..self }
    }
    pub fn value(self, value: impl Into<Cow<'a, str>>) -> Self {
        Self { value: value.into(), ..self }
    }
    pub fn color(self, color: u32) -> Self {
        Self { color: Some(color), ..self }
    }
    pub fn off(self, why: impl Into<Cow<'a, str>>) -> Self {
        Self { is_off: true, ..self.state(why) }
    }
    pub fn turns(self, turns: bool) -> Self {
        Self { turns, ..self }
    }
    /// What this setting is changed with
    pub fn of(self, f: &Field) -> Self {
        Self { turns: f.turns(), slide: f.slide(), ..self }
    }
}

#[derive(Clone, Debug)]
pub struct Page<'a> {
    pub title: Cow<'a, str>,
    pub note: Cow<'a, str>,
    /// What the buttons do: at the foot, right of the help while there is room
    pub hint: Cow<'a, str>,
    pub x: i32,
    pub w: i32,
    pub top: i32,
    pub rows: Vec<Row<'a>>,
    /// More of them will be there when another setting or the core is as they need it
    pub waits: bool,
}

impl<'a> Page<'a> {
    pub(crate) const HINT: &'static str = "Back: return.";

    pub fn new(title: impl Into<Cow<'a, str>>, note: impl Into<Cow<'a, str>>) -> Self {
        Self { title: title.into(), note: note.into(), hint: Self::HINT.into(), x: 330, w: 1260, top: 228, rows: Vec::new(), waits: false }
    }

    /// It is a question, or waits for an answer: the next press on it may not be led to another row by somebody else
    pub fn asks(&self) -> bool {
        self.rows.iter().any(|r| r.label.as_deref() == Some("Cancel"))
    }
}

const BOTTOM: i32 = 970;
const FOOT: i32 = 980;
/// Between the help and the buttons
const APART: i32 = 48;
const PAD: i32 = theme::PAD;

/// Between two rows
const GAP: i32 = theme::GAP;
/// How tall every row is, one whose state needs a line of its own, and a log's line
const LOW: i32 = theme::ROW;
const TWO_LINES: i32 = 100;
const LOG: i32 = 52;
/// Where the state begins behind the name: the same for a whole page, by its longest name
const STATE: (i32, i32) = (370, 560);

/// The first line of a text that needs two, and what follows
fn lines<'t>(c: &mut impl Canvas, text: &'t str, w: i32) -> (&'t str, &'t str) {
    if c.text_width(Font::Small, text) <= w {
        return (text, "");
    }
    let fits = text.match_indices(' ').map(|(i, _)| i).take_while(|i| c.text_width(Font::Small, &text[..*i]) <= w).last();
    fits.map_or((text, ""), |i| (&text[..i], &text[i + 1..]))
}

/// While every row is a low one
pub fn seen_at_once(p: &Page) -> usize {
    usize::try_from((BOTTOM - p.top + GAP) / (LOW + GAP)).unwrap_or(1)
}

fn label_of<'r>(row: &'r Row) -> &'r str {
    row.label.as_deref().unwrap_or_default()
}

/// Where the state of this page's rows begins, from the left of a row
fn column(c: &mut impl Canvas, p: &Page) -> i32 {
    let with_state = p.rows.iter().filter(|r| !r.is_log && !r.state.is_empty());
    let widest = with_state.map(|r| PAD + c.text_width(Font::Body, label_of(r)) + PAD).filter(|w| *w <= STATE.1).max();
    widest.unwrap_or(0).max(STATE.0)
}

/// Where the state of this row begins, when it fits behind the name
fn state_at(c: &mut impl Canvas, row: &Row, w: i32, column: i32, focus: bool) -> Option<i32> {
    let at = column.max(PAD + c.text_width(Font::Body, label_of(row)) + PAD);
    // as while it is in focus: a row does not grow when the joystick comes to it
    let room = w - at - value_width(c, row, focus || row.turns);
    (c.text_width(Font::Small, &row.state) <= room).then_some(at)
}

fn height(c: &mut impl Canvas, row: &Row, w: i32, column: i32) -> i32 {
    match () {
        _ if row.is_log => LOG,
        _ if row.state.is_empty() || state_at(c, row, w, column, true).is_some() => LOW,
        _ => TWO_LINES,
    }
}

/// The first row that is shown, so that this one is, and how many
fn window(tall: &[i32], room: i32, sel: usize) -> (usize, usize) {
    let fits = |rows: &mut dyn Iterator<Item = &i32>| {
        let mut used = -GAP;
        rows.take_while(|h| {
            used += *h + GAP;
            used <= room
        })
        .count()
    };
    let first = (sel + 1).saturating_sub(fits(&mut tall.iter().take(sel + 1).rev()).max(1));
    (first, fits(&mut tall.iter().skip(first)).max(1))
}

/// `foot`: what Home has to say, instead of the help; empty: nothing. `sel` `None`: no row is in focus
pub fn draw(c: &mut impl Canvas, p: &Page, sel: Option<usize>, foot: &str) {
    let column = column(c, p);
    let tall: Vec<i32> = p.rows.iter().map(|r| height(c, r, p.w, column)).collect();
    let (first, shown) = window(&tall, BOTTOM - p.top, sel.unwrap_or(0));
    kit::text(c, Font::Title, p.x, 76, p.w, &p.title, kit::TEXT);
    let ((note, rest), below) = (lines(c, &p.note, p.w), 144 + c.line_height(Font::Small));
    kit::text(c, Font::Small, p.x, if rest.is_empty() { 156 } else { 144 }, p.w, note, kit::DIM);
    kit::text(c, Font::Small, p.x, below, p.w, rest, kit::DIM);
    let mut y = p.top;
    for (i, (row, tall)) in p.rows.iter().zip(&tall).enumerate().skip(first).take(shown) {
        let b = area(p.x, y, p.w, *tall);
        draw_row(c, b, row, column, sel == Some(i));
        kit::spot(c, b, 0, i, &format!("{} {}", row.id, label_of(row)));
        y += tall + GAP;
    }
    let track = area(p.x + p.w + 26, p.top, 12, y - GAP - p.top);
    kit::scroll(c, track, first as i32, shown as i32, p.rows.len() as i32);
    let help = sel.and_then(|i| p.rows.get(i)).map_or("", |r| &*r.help);
    draw_foot(c, p, if foot.is_empty() { help } else { foot });
}

/// The help has the line. The buttons are told right of it: all, or without Back, the last one, or not at all
fn draw_foot(c: &mut impl Canvas, p: &Page, say: &str) {
    kit::text(c, Font::Small, p.x, FOOT, p.w, say, kit::TEXT);
    let room = p.w - c.text_width(Font::Small, say) - APART;
    let short = p.hint.rfind(". ").map_or("", |i| &p.hint[..=i]);
    if let Some(hint) = [&*p.hint, short].into_iter().find(|hint| c.text_width(Font::Small, hint) <= room) {
        let line = c.line_height(Font::Small);
        kit::right(c, Font::Small, area(p.x, FOOT, p.w, line), 0, hint, kit::DIM);
    }
}

fn draw_row(c: &mut impl Canvas, b: Area, row: &Row, column: i32, focus: bool) {
    kit::tile(c, b, if row.is_log { 12 } else { theme::RADIUS }, focus);
    if row.is_log {
        draw_log(c, b, row);
    } else {
        draw_plain(c, b, row, column, focus);
    }
    if let Some(percent) = row.part {
        let (w, y) = (b.w - 2 * PAD, b.y + b.h - 11);
        let on = w * percent / 100;
        c.rect(b.x + PAD, y, w, 5, 2, kit::EDGE);
        if on > 4 {
            c.rect(b.x + PAD, y, on, 5, 2, row.color.unwrap_or(kit::ACCENT));
        }
    }
}

fn turning<'t>(row: &Row, focus: bool, text: &'t str) -> Cow<'t, str> {
    if focus && row.turns && row.slide.is_none() {
        format!("‹ {text} ›").into()
    } else {
        text.into()
    }
}

/// The slider as in tinkerglass's own settings (its lib/ui/draw.c): the bar, and the knob on it
const BAR: (i32, i32) = (280, 12);
const KNOB: i32 = 32;
/// Between the value and the bar
const BESIDE: i32 = 32;

fn draw_slide(c: &mut impl Canvas, b: Area, slide: Slide, focus: bool) {
    let ((w, h), x) = (BAR, b.x + b.w - PAD - BAR.0);
    let (y, on) = (b.y + (b.h - h) / 2, slide.at(w));
    c.rect(x, y, w, h, h / 2, kit::EDGE);
    if on > 0 {
        c.rect(x, y, on, h, h / 2, kit::ACCENT);
    }
    c.rect(x + on - KNOB / 2, b.y + (b.h - KNOB) / 2, KNOB, KNOB, KNOB / 2, if focus { kit::ACCENT } else { kit::DIM });
}

/// How much room the value, the slider and the signal left of it take
fn value_width(c: &mut impl Canvas, row: &Row, focus: bool) -> i32 {
    let value = if row.value.is_empty() { 0 } else { c.text_width(Font::Body, &turning(row, focus, &row.value)) + 24 };
    PAD + value + if row.slide.is_some() { BAR.0 + BESIDE } else { 0 } + if row.bars.is_some() { 54 + 24 } else { 0 }
}

fn draw_value(c: &mut impl Canvas, b: Area, row: &Row, focus: bool) {
    if let Some(slide) = row.slide {
        draw_slide(c, b, slide, focus);
    }
    if !row.value.is_empty() {
        let right = PAD + if row.slide.is_some() { BAR.0 + BESIDE } else { 0 };
        kit::right(c, Font::Body, b, right, &turning(row, focus, &row.value), row.color.unwrap_or(kit::ACCENT));
    }
    if let Some(bars) = row.bars {
        let used = value_width(c, row, focus);
        kit::bars(c, b.x + b.w - used + 24, b.y + b.h / 2 + 18, bars);
    }
}

fn draw_plain(c: &mut impl Canvas, b: Area, row: &Row, column: i32, focus: bool) {
    draw_value(c, b, row, focus);
    let b = area(b.x, b.y, b.w, b.h - if row.part.is_some() { 8 } else { 0 });
    let room = b.w - value_width(c, row, focus);
    let color = row.color.filter(|_| row.value.is_empty()).unwrap_or(kit::DIM);
    let at = state_at(c, row, b.w, column, focus).filter(|_| b.h < TWO_LINES - 8);
    let name = if row.is_off { kit::GREY } else { kit::TEXT };
    match at {
        _ if row.state.is_empty() => kit::left(c, Font::Body, area(b.x, b.y, room + PAD, b.h), PAD, label_of(row), name),
        Some(at) => {
            kit::left(c, Font::Body, area(b.x, b.y, at, b.h), PAD, label_of(row), name);
            kit::left(c, Font::Small, area(b.x + at, b.y, room - at, b.h), 0, &row.state, color);
        }
        None => {
            kit::text(c, Font::Body, b.x + PAD, b.y + 9, room - PAD, label_of(row), name);
            kit::text(c, Font::Small, b.x + PAD, b.y + 54, room - PAD, &row.state, color);
        }
    }
}

fn draw_log(c: &mut impl Canvas, b: Area, row: &Row) {
    const SAID: i32 = 300;
    let label = row.label.as_deref().unwrap_or_default();
    kit::left(c, Font::Small, area(b.x, b.y, SAID + 12, b.h), PAD - 12, label, kit::DIM);
    let color = row.color.unwrap_or(kit::TEXT);
    kit::left(c, Font::Small, area(b.x + SAID, b.y, b.w - SAID, b.h), PAD - 12, &row.state, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_many_rows_as_there_is_room() {
        let low = [LOW; 12];
        assert_eq!((window(&low, 742, 0), window(&low, 742, 8), window(&low, 742, 9), window(&low, 742, 11)), ((0, 9), (0, 9), (1, 9), (3, 9)));
        // a tall one takes the place of a part of the next
        let mixed = [LOW, TWO_LINES, LOW, LOW];
        assert_eq!((window(&mixed, 264, 0), window(&mixed, 264, 3), window(&mixed, 20, 2)), ((0, 3), (1, 3), (2, 1)));
        assert_eq!(window(&[], 742, 0), (0, 1));
    }

    /// Ten pixels a letter: what is written, and where
    #[derive(Default)]
    struct Seen(Vec<(i32, i32, String)>);

    impl Canvas for Seen {
        fn rect(&mut self, _: i32, _: i32, _: i32, _: i32, _: i32, _: u32) {}
        fn outline(&mut self, _: i32, _: i32, _: i32, _: i32, _: home_ui::Edge, _: u32) {}
        fn text(&mut self, _: Font, x: i32, y: i32, text: &str, _: u32) {
            self.0.push((x, y, text.into()));
        }
        fn text_width(&mut self, _: Font, text: &str) -> i32 {
            10 * i32::try_from(text.len()).unwrap()
        }
        fn line_height(&mut self, _: Font) -> i32 {
            30
        }
        fn wipe(&mut self, _: [i32; 4]) {}
        fn paint(&mut self, _: u64, _: [i32; 4], _: home_ui::Pixels) {}
    }

    fn at_the_foot(p: &Page, sel: Option<usize>, say: &str) -> Vec<String> {
        let mut c = Seen::default();
        draw(&mut c, p, sel, say);
        c.0.into_iter().filter(|(_, y, text)| *y >= FOOT && !text.is_empty()).map(|(.., text)| text).collect()
    }

    #[test]
    fn the_foot_has_the_help_of_the_row_in_focus() {
        let rows = vec![Row::new(1, "Bandwidth").help("Less range"), Row::new(2, "Volume"), Row::new(3, "Radio").help("x".repeat(110)).state("List full")];
        let p = Page { rows, ..Page::new("", "") };
        assert_eq!(at_the_foot(&p, Some(0), ""), ["Less range", "Back: return."]);
        assert_eq!(at_the_foot(&p, Some(1), ""), ["Back: return."], "the name says it");
        assert_eq!(at_the_foot(&p, None, ""), ["Back: return."]);
        assert_eq!(at_the_foot(&p, Some(0), "Saved"), ["Saved", "Back: return."], "news first");
        assert_eq!(at_the_foot(&p, Some(2), "").len(), 1, "the help goes before the buttons");
        // the press is told longer than the way back
        let long = Page { rows: vec![Row::new(1, "Phrase").help("x".repeat(90))], hint: "Press: edit. Left or Back: sections.".into(), ..Page::new("", "") };
        assert_eq!(at_the_foot(&long, Some(0), "").last().map(String::as_str), Some("Press: edit."));
        // never twice, and the state stays in its row
        let mut c = Seen::default();
        draw(&mut c, &p, Some(0), "");
        assert_eq!(c.0.iter().filter(|(.., text)| text == "Less range").count(), 1);
        assert!(c.0.iter().any(|(_, y, text)| text == "List full" && *y < FOOT));
    }

    #[test]
    fn only_a_state_makes_a_row_high() {
        let mut c = Seen::default();
        let long = "x".repeat(110);
        assert_eq!(height(&mut c, &Row::new(1, "A").help(&*long), 1260, STATE.0), LOW);
        assert_eq!(height(&mut c, &Row::new(1, "A").state(&*long), 1260, STATE.0), TWO_LINES);
    }
}
