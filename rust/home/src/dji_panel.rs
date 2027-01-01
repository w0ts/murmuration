//! Our left panel over a DJI drone's picture (core.display, edge.h, off unless its setting says so): DJI legacy, which takes all that is
//! ours away, and Settings. Up, Down and Right are DJI's own there.
//!
//! core.display asks for it and takes it back; it shows only what answers its wish and is small enough. While the drone is
//! armed, or linked, everything that needs a whole page or the radio is locked and says why. Where nobody knows, OK asks the user.

use std::borrow::Cow;

use home_ui::{Canvas, Font, Key};

use crate::behind::Tint;
use crate::home::{Ground, Place, Wish};
use crate::kit::{self, area, Area, TEXT, WARN};
use crate::link::{DjiLink, LOST_ARMED, NO_ANSWER};
use crate::notes::field;
use crate::panel::{self, Over, Signs, DIM_OVER, PAD};
use crate::recorder::Recorder;
use crate::scan::number;

/// How the recorder calls DJI's own link
pub const SOURCE: &str = "dji";
pub const ARMED: &str = "Not available: drone armed";
pub const UNKNOWN: &str = "Arm state unknown";
/// Until it is proved on the bench that DJI says "disarmed" reliably: as long as one is linked
pub const ON_GROUND: &str = "Locked while the drone is connected";

/// DJI's battery, signal and distance are below (EDGE_FOOT in edge.h, not measured yet)
const FOOT: i32 = 920;
const LIST_H: i32 = FOOT - panel::MARGIN;
const GAP: i32 = 12;
/// All the sections fit
const ROW: i32 = 72;
/// At the bottom of a list: what the buttons do, and why something is locked
const LINES: i32 = 84;
const FOOT_LINES: i32 = 2;
const IDLE_MS: i64 = 15_000;
const TICK_MS: i64 = 250;

/// What core.display wants
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked {
    pub seq: u32,
    /// Else it was taken back
    pub is_wanted: bool,
    /// It has to be there by then, on the clock of tg::now()
    pub until: i64,
}

impl Asked {
    /// `None`: nothing that can be read
    pub fn parse(text: &str) -> Option<Self> {
        let n = |key: &str| Some(number(field(text, key)?)?.0);
        let is_wanted = match field(text, "side")? {
            "left" => true,
            "none" => false,
            _ => return None,
        };
        let seq = u32::try_from(n("seq")?).ok().filter(|s| *s != 0)?;
        Some(Self { seq, is_wanted, until: n("until")? })
    }
}

/// What it knows of Home
#[derive(Default)]
pub struct Sees {
    pub now: i64,
    pub link: DjiLink,
    /// The loss that the user has answered for; 0: none
    pub answered: i32,
    /// Or the answer to a link that nobody tells of: the time of its last word
    pub unsure: Option<i64>,
    /// Seconds, where they are told
    pub lost_for: Option<i64>,
    /// Percent, of the goggles, only when it is low: the strip, which says so otherwise, is away while the panel is open
    pub low: Option<i32>,
    /// Of Settings: the name, and the page
    pub sections: Vec<(Cow<'static, str>, Place, usize)>,
    /// The ground of a panel, as over the receivers
    pub tint: Tint,
}

impl Sees {
    /// "Signal lost", also where nobody tells for how long. One that was never there is not lost
    fn lost(&self) -> Option<i64> {
        let is = self.link.linked == Some(false) && self.link.lost.is_some_and(|n| n != 0);
        is.then(|| self.lost_for.unwrap_or(0))
    }

    /// Why nothing may open that is larger than a panel, or needs the radio
    fn locked(&self) -> Option<&'static str> {
        match (self.link.linked, self.link.armed) {
            (_, Some(true)) => Some(ARMED),
            _ if self.link.lost_armed(0) => Some(LOST_ARMED),
            (Some(true), _) if self.link.is_fresh => Some(ON_GROUND),
            _ => match self.link.screen(self.answered, self.unsure) {
                Ground::Free => None,
                Ground::Unknown => Some(NO_ANSWER),
                _ => Some(UNKNOWN),
            },
        }
    }
}

#[derive(Debug)]
struct Item {
    label: String,
    value: &'static str,
    locked: Option<&'static str>,
    wish: Wish,
}

/// What follows from a button, or from the time
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Then {
    Stay,
    Close,
    /// It closes, and then this is done
    CloseAnd(Wish),
}

/// The panel that is open
#[derive(Clone, Debug)]
pub struct Panel {
    pub at: usize,
    first: usize,
    /// Only for the sign that DJI's recorder runs
    pub recorder: Recorder,
    note: &'static str,
    idle_at: i64,
    tick_at: i64,
}

/// Where it is on the screen: never over DJI's line at the foot
pub fn place() -> Area {
    panel::place(panel::Side::Left, 620, LIST_H, FOOT)
}

fn shown() -> usize {
    ((place().h - 2 * PAD - LINES + GAP) / (ROW + GAP)) as usize
}

fn items(s: &Sees) -> Vec<Item> {
    let locked = s.locked();
    // never locked: it opens nothing, and touches neither the link nor the picture
    let legacy = Item { label: "DJI legacy".into(), value: "Original DJI screen", locked: None, wish: Wish::DjiLegacy };
    let section = |(name, place, at): &(Cow<'static, str>, Place, usize)| Item { label: name.to_string(), value: "", locked, wish: Wish::Section(*place, *at) };
    std::iter::once(legacy).chain(s.sections.iter().map(section)).collect()
}

/// Nobody softens DJI's picture behind it: only the receivers do that with their own
fn ground(tint: Tint) -> u32 {
    tint.of(panel::GROUND)
}

/// Only the user's word is missing: OK opens the question, and its Yes leads on
fn asks(locked: Option<&str>) -> bool {
    locked == Some(NO_ANSWER)
}

impl Panel {
    pub fn open(recorder: Recorder, now: i64) -> Self {
        Self { at: 0, first: 0, recorder, note: "", idle_at: now + IDLE_MS, tick_at: now }
    }

    pub fn key(&mut self, s: &Sees, key: Key) -> Then {
        self.idle_at = s.now + IDLE_MS;
        self.note = "";
        let mut items = items(s);
        match key {
            Key::Back | Key::Exit => return Then::Close,
            Key::Up => self.go(self.at.saturating_sub(1)),
            Key::Down => self.go((self.at + 1).min(items.len() - 1)),
            Key::Ok if self.at < items.len() => {
                let item = items.swap_remove(self.at);
                match item.locked {
                    Some(why) if !asks(item.locked) => self.note = why,
                    _ => return Then::CloseAnd(item.wish),
                }
            }
            _ => {}
        }
        Then::Stay
    }

    fn go(&mut self, at: usize) {
        self.at = at;
        self.first = self.first.min(at).max((at + 1).saturating_sub(shown()));
    }

    /// Whether a key that is held goes on by itself
    pub fn goes_on(&self, key: Key) -> bool {
        matches!(key, Key::Up | Key::Down)
    }

    /// Every round. Whether it is to be drawn anew
    pub fn tick(&mut self, s: &Sees) -> (bool, Then) {
        if s.now >= self.idle_at {
            return (false, Then::Close);
        }
        if s.now < self.tick_at {
            return (false, Then::Stay);
        }
        self.tick_at = s.now + TICK_MS;
        self.recorder.look(SOURCE, s.now);
        // the drone may have been armed since
        (true, Then::Stay)
    }

    pub fn draw(&self, c: &mut impl Canvas, s: &Sees) {
        let b = place();
        panel::ground(c, b, true, ground(s.tint));
        let c = &mut Over { tint: s.tint, ..Over::new(c, true) };
        let items = items(s);
        for (row, (i, item)) in (0..).zip(items.iter().enumerate().skip(self.first).take(shown())) {
            draw_row(c, area(b.x + PAD, b.y + PAD + row * (ROW + GAP), b.w - 2 * PAD, ROW), item, i == self.at);
        }
        let track = area(b.x + b.w - 14, b.y + PAD, 8, b.h - 2 * PAD - LINES);
        kit::scroll(c, track, self.first as i32, shown() as i32, items.len() as i32);
        let why = items.get(self.at).and_then(|i| i.locked);
        let keys = match why {
            None => "OK: open. Back: close",
            _ if asks(why) => "OK: answer. Back: close",
            _ => "Back: close",
        };
        let say = if self.note.is_empty() { (why.unwrap_or_default(), DIM_OVER) } else { (self.note, WARN) };
        let h = panel::foot_h(FOOT_LINES);
        panel::foot(c, area(b.x + PAD, b.y + b.h - h - 2, b.w - 2 * PAD, h), FOOT_LINES, say, keys, self.signs(s));
    }

    fn signs(&self, s: &Sees) -> Signs {
        let recording = self.recorder.on.then_some((s.now - self.recorder.since) / 1000);
        Signs { recording, battery: s.low, lost: s.lost() }
    }
}

fn draw_row(c: &mut impl Canvas, b: Area, item: &Item, focus: bool) {
    kit::tile(c, b, 18, focus);
    let locked = item.locked.is_some();
    let half = b.w / 2;
    let font = if focus { Font::Strong } else { Font::Body };
    kit::left(c, font, area(b.x, b.y, half + 60, b.h), 24, &item.label, if locked { DIM_OVER } else { TEXT });
    let value = if locked { "Locked" } else { item.value };
    kit::right(c, Font::Small, area(b.x + half, b.y, half, b.h), 24, value, DIM_OVER);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::Place;
    use crate::link::Last;
    use home_ui::WIDTH;

    /// `Some(false)`: nobody is there. A linked one is armed, or nobody knows
    fn sees(armed: Option<bool>) -> Sees {
        Sees {
            link: DjiLink { linked: Some(armed != Some(false)), armed, lost: Some(0), is_fresh: true, ..DjiLink::default() },
            sections: crate::sections::of(&crate::home::Home::default()),
            ..Sees::default()
        }
    }

    fn panel() -> Panel {
        Panel::open(Recorder { root: "/nowhere".into(), ..Recorder::default() }, 0)
    }

    /// Up, Down and Right are DJI's own over its picture: nobody can ask for one of ours there
    #[test]
    fn only_the_left_one_is_ours() {
        assert_eq!(Asked::parse("seq=7\nside=left\nuntil=5000\n"), Some(Asked { seq: 7, is_wanted: true, until: 5000 }));
        assert_eq!(Asked::parse("seq=8\nside=none\nuntil=0\n").map(|a| a.is_wanted), Some(false));
        for side in ["up", "down", "right", "over"] {
            assert_eq!(Asked::parse(&format!("seq=7\nside={side}\nuntil=5000\n")), None, "{side}");
        }
        for text in ["", "seq=0\nside=left\nuntil=1\n", "seq=1\nside=left\n"] {
            assert_eq!(Asked::parse(text), None, "{text}");
        }
    }

    /// edge_fits() in core.display
    #[test]
    fn core_display_shows_it() {
        let b = place();
        assert!(b.x >= 0 && b.y >= 0 && b.x + b.w <= WIDTH && b.y + b.h <= FOOT);
        assert!(b.w * b.h * 100 <= WIDTH * home_ui::HEIGHT * 40);
    }

    #[test]
    fn as_dark_as_over_a_receiver() {
        for tint in [Tint::default(), Tint::from_settings("0", "100"), Tint::from_settings("100", "0")] {
            assert_eq!(ground(tint), tint.of(crate::bar::BAR), "{tint:?}");
        }
    }

    /// Its rows, too
    #[test]
    fn nothing_hides_the_picture() {
        #[derive(Default)]
        struct Grounds(Vec<u32>);
        impl Canvas for Grounds {
            fn rect(&mut self, _: i32, _: i32, w: i32, h: i32, _: i32, color: u32) {
                // no lines and knobs
                self.0.extend((w > 100 && h > 40).then_some(color >> 24));
            }
            fn outline(&mut self, _: i32, _: i32, _: i32, _: i32, _: home_ui::Edge, _: u32) {}
            fn text(&mut self, _: Font, _: i32, _: i32, _: &str, _: u32) {}
            fn text_width(&mut self, _: Font, _: &str) -> i32 {
                0
            }
            fn line_height(&mut self, _: Font) -> i32 {
                0
            }
            fn wipe(&mut self, _: [i32; 4]) {}
            fn paint(&mut self, _: u64, _: [i32; 4], _: home_ui::Pixels) {}
        }
        let mut p = panel();
        let sees = Sees { tint: Tint::from_settings("80", "100"), ..sees(Some(false)) };
        p.tick(&sees);
        let mut seen = Grounds::default();
        p.draw(&mut seen, &sees);
        let lit = seen.0.iter().filter(|a| **a > 0).count();
        assert!(!seen.0.is_empty() && lit <= 1, "{:?}", seen.0);
    }

    #[test]
    fn what_it_says_at_the_foot() {
        let said = |low| panel().signs(&Sees { low, ..Sees::default() });
        assert_eq!((said(Some(12)).battery, said(None).battery, said(None).recording), (Some(12), None, None));
        let mut p = panel();
        (p.recorder.on, p.recorder.since) = (true, 1000);
        assert_eq!(p.signs(&Sees { now: 66_000, ..Sees::default() }).recording, Some(65));
    }

    #[test]
    fn locked_unless_nobody_is_there() {
        for armed in [Some(true), None, Some(false)] {
            assert_eq!(panel().key(&sees(armed), Key::Ok), Then::CloseAnd(Wish::DjiLegacy), "one press, always");
            assert_eq!(panel().key(&sees(armed), Key::Back), Then::Close);
        }
        assert_eq!(panel().key(&Sees::default(), Key::Ok), Then::CloseAnd(Wish::DjiLegacy));
        let mut p = panel();
        p.key(&sees(Some(true)), Key::Down);
        assert_eq!((p.key(&sees(Some(true)), Key::Ok), p.note), (Then::Stay, ARMED));
        assert_eq!((p.key(&sees(None), Key::Ok), p.note), (Then::Stay, ON_GROUND));
        assert_eq!(p.key(&sees(Some(false)), Key::Ok), Then::CloseAnd(Wish::Section(Place::Status, 0)));
        let linked = Sees { link: DjiLink { linked: Some(true), armed: Some(false), lost: Some(0), is_fresh: true, ..DjiLink::default() }, ..Sees::default() };
        assert_eq!(linked.locked(), Some(ON_GROUND), "linked, and not said to be armed");
        let lost = |linked, lost| Sees { link: DjiLink { linked, lost, ..DjiLink::default() }, ..Sees::default() }.lost();
        assert_eq!((lost(Some(false), Some(1)), lost(Some(false), Some(0)), lost(Some(false), None), lost(Some(true), Some(1))), (Some(0), None, None, None));
        let gone = |lost, aloft| Sees { link: DjiLink { linked: Some(false), lost, aloft, ..DjiLink::default() }, ..Sees::default() }.locked();
        assert_eq!(
            (gone(Some(0), None), gone(Some(1), None), gone(None, None), gone(Some(1), Some(1))),
            (None, None, None, Some(LOST_ARMED)),
            "only one that was surely armed when it was lost locks anything"
        );
        let silent = |last| Sees { link: DjiLink { last, ..DjiLink::default() }, ..Sees::default() }.locked();
        assert_eq!((silent(Last::Nobody), silent(Last::Linked), silent(Last::Armed)), (None, Some(NO_ANSWER), Some(UNKNOWN)), "no answer: the last sure word");
        let old = |unsure| Sees { link: DjiLink { last: Last::Linked, at: Some(5), ..DjiLink::default() }, unsure, ..Sees::default() }.locked();
        assert_eq!((old(None), old(Some(4)), old(Some(5))), (Some(NO_ANSWER), Some(NO_ANSWER), None), "the user said that it is off");
    }

    /// Linked, and then no answer: the user's Yes is kept with the number of the loss, or with the time of the word
    #[test]
    fn an_answer_for_a_loss_counts() {
        let link = |lost, aloft| DjiLink { last: Last::Linked, lost: Some(lost), aloft: Some(aloft), at: Some(5), is_fresh: true, ..DjiLink::default() };
        let locked = |link, answered| Sees { link, answered, ..Sees::default() }.locked();
        assert_eq!((locked(link(1, 0), 0), locked(link(1, 0), 1), locked(link(2, 0), 1)), (Some(NO_ANSWER), None, Some(NO_ANSWER)));
        assert_eq!((locked(link(1, 1), 0), locked(link(1, 1), 1)), (Some(LOST_ARMED), Some(LOST_ARMED)), "armed when it was lost: no answer opens it here");
        let gone = DjiLink { linked: Some(false), ..link(1, 1) };
        assert_eq!(locked(gone, 1), Some(LOST_ARMED));
        let linked = DjiLink { linked: Some(true), ..link(1, 0) };
        assert_eq!(locked(linked.clone(), 1), Some(ON_GROUND));
        let old = DjiLink { is_fresh: false, ..linked };
        assert_eq!((locked(old.clone(), 0), locked(old, 1)), (Some(NO_ANSWER), None), "an old word: nobody knows of now");
    }

    /// Not known never blocks: OK leads to the question, which Home asks before the section opens
    #[test]
    fn only_not_known_asks() {
        let ok = |link: DjiLink| {
            let s = Sees { link, sections: crate::sections::of(&crate::home::Home::default()), ..Sees::default() };
            let mut p = panel();
            p.key(&s, Key::Down);
            (p.key(&s, Key::Ok), p.note)
        };
        let unknown = DjiLink { last: Last::Linked, lost: Some(1), at: Some(5), is_fresh: true, ..DjiLink::default() };
        assert_eq!(ok(unknown.clone()), (Then::CloseAnd(Wish::Section(Place::Status, 0)), ""));
        assert_eq!(ok(DjiLink { is_silent: true, ..DjiLink::default() }).0, Then::CloseAnd(Wish::Section(Place::Status, 0)), "no word at all");
        assert_eq!(ok(DjiLink { armed: Some(true), ..unknown.clone() }), (Then::Stay, ARMED));
        assert_eq!(ok(DjiLink { aloft: Some(1), ..unknown.clone() }), (Then::Stay, LOST_ARMED));
        assert_eq!(ok(DjiLink { last: Last::Armed, ..unknown }), (Then::Stay, UNKNOWN));
    }

    #[test]
    fn the_cursor_stays_in_the_list() {
        let (s, mut p) = (sees(None), panel());
        let last = items(&s).len() - 1;
        (0..40).for_each(|_| _ = p.key(&s, Key::Down));
        assert_eq!((p.at, p.first), (last, (last + 1).saturating_sub(shown())));
        assert_eq!((p.key(&s, Key::Left), p.key(&s, Key::Right), p.at), (Then::Stay, Then::Stay, last));
        (0..40).for_each(|_| _ = p.key(&s, Key::Up));
        assert_eq!((p.at, p.first), (0, 0));
    }

    #[test]
    fn it_closes_by_itself() {
        let mut p = panel();
        assert_eq!(p.tick(&Sees { now: IDLE_MS - 1, ..sees(None) }).1, Then::Stay);
        assert_eq!(p.tick(&Sees { now: IDLE_MS, ..sees(None) }).1, Then::Close);
    }
}
