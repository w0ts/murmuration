//! The panels over a receiver's picture, the same for all of them (BARS.md). Up: the recorder and the goggles' display. Down: the receiver's settings.
//! Right: the channels. Each lies at the edge that was pushed to. Left is Settings, a page of Home that is seen through. What
//! is in them: bar_recorder.rs, bar_settings.rs, bar_channels.rs; how they look: panel.rs.

use std::io;
use std::path::Path;

use home_ui::{Canvas, Font, Key, WIDTH};

use crate::afresh::{File, Is};
use crate::auto_record::Backpack;
use crate::behind::Tint;
use crate::channels::Source;
use crate::dji_set::DjiSet;
use crate::fleet::{Craft, Fleet};
use crate::fpvos::held::Choice;
use crate::home::{Place, Wish};
use crate::kit::{self, area, Area, ACCENT, TEXT, WARN};
use crate::levels::Levels;
use crate::look::Look;
use crate::on_now::On;
use crate::panel::{self, Focus, Side, Signs, Tile, FOOT, MARGIN, PAD, TILE_H};
pub use crate::panel::{DIM_OVER as DIM, GROUND as BAR, TRACK};
use crate::parts::Part;
use crate::recorder::Recorder;
use crate::slot;
use crate::tones::Tones;
use crate::{bar_channels, bar_recorder, bar_settings, display_tiles, top_panel};

pub const W: i32 = 1736;
pub const H: i32 = panel::ROW_H;
pub const X: i32 = (WIDTH - W) / 2;
pub const Y: i32 = FOOT - H;

/// The recorder's two tiles, or HDZero's three, and the goggles' own
const RECORDER_W: i32 = top_panel::width(5);
const RECORDER_WIDE: i32 = top_panel::width(6);
/// Settings: nearer to the left edge than to the right one, which is how core.display knows from where it comes (slide.h)
pub const LEFT: Area = panel::place(Side::Left, 1800, FOOT - MARGIN, FOOT);

/// Tiles of the settings at once
const WIDE: usize = 7;
const GAP: i32 = 12;
const IDLE_MS: i64 = 15_000;
/// Up, as the bar counts the keys: 0 is none
const PUSHED_UP: i32 = Key::Up as i32 + 1;
const SURE_MS: i64 = 4000;
const TICK_MS: i64 = 250;
/// The toolkit's, after it opens
const DEAF_MS: i64 = 450;
/// Longer than between two repeats of a held key
const AGAIN_MS: i64 = 300;

pub const NOT_SAVED: &str = "Not saved: storage error";
pub const ARMED: &str = "Not available: drone armed";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Recorder,
    Settings,
    Channels,
}

#[derive(Debug, Default)]
pub struct Row {
    pub tiles: Vec<Tile>,
    pub keys: &'static str,
}

/// What a bar knows of Home and of the receiver that runs
#[derive(Default)]
pub struct Flight<'a> {
    pub now: i64,
    /// What is on, or on its way
    pub craft: Craft,
    /// It changes its channel, or is brought back
    pub changes: bool,
    /// `None`: it does not say
    pub picture: Option<bool>,
    pub armed: bool,
    /// The name in run/radio/want, and the part with its settings
    pub engine: &'a str,
    pub part: Option<Part>,
    pub levels: Levels,
    /// When the last scan was heard
    pub heard_at: i64,
    /// Percent of the goggles' battery, only when it is low
    pub battery: Option<i32>,
    /// Seconds without a signal
    pub lost: Option<i64>,
    /// The folder with the recordings
    pub card: Option<&'a Path>,
    pub slot: slot::State,
    /// What Home has to say
    pub notice: String,
    /// Its ground
    pub tint: Tint,
    /// With "Auto-record"
    pub fleet: Option<&'a Fleet>,
    pub backpack: Backpack,
    /// The goggles' own tiles
    pub display: Option<&'a DjiSet>,
    /// The drone of the list that is on
    pub on: Option<On>,
}

/// The bar that is open
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bar {
    pub kind: Kind,
    /// It was opened with a push up: it lies at the top
    pub top: bool,
    /// The tile in focus, and the first one shown
    pub at: usize,
    pub first: usize,
    /// The band of the channels above Pair
    pub band: usize,
    /// It closes then
    pub idle_at: i64,
    /// The key that opened it, as it was pressed: while it is held it means nothing in the bar. 0: it was let go
    pub opened_by: i32,
    pub held_until: i64,
    /// The tile that is to be pressed once more, and until when
    pub sure: Option<i32>,
    pub sure_until: i64,
    /// The setting whose new value waits for OK
    pub waits: Option<i32>,
    pub value: String,
    /// Of the air unit's power and bandwidth: over what it was chosen
    pub over: Option<Choice>,
    pub recorder: Recorder,
    /// Bytes free; `None`: no card. And the next look at it
    pub card: Option<i64>,
    pub card_at: i64,
    pub tick_at: i64,
    /// Of the recording, as shown
    pub seconds: i64,
    /// HDZero's Custom, and whether its file could not be read
    pub own: Look,
    pub own_unread: bool,
    /// Analog's picture
    pub tones: Tones,
    /// The settings: the tiles behind "Advanced" are shown
    pub advanced: bool,
    pub note: String,
}

impl Flight<'_> {
    /// There is a picture that could be lost. One that does not say may have one
    pub fn live(&self) -> bool {
        self.picture != Some(false)
    }
}

impl Bar {
    /// It stays open for as long as after a key
    pub fn touch(&mut self, now: i64) {
        self.idle_at = now + IDLE_MS;
    }

    /// The two pictures' own numbers from their files
    pub fn look_again(&mut self) {
        let own = Look::load(&self.recorder.root);
        (self.own_unread, self.own) = (own.is_none(), own.unwrap_or_default());
        self.tones = self.tones.look_again(&self.recorder.root);
    }

    /// That file can be read again
    pub fn store_own(&self) -> io::Result<()> {
        if self.own_unread {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.own.store(&self.recorder.root)
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.note = text.into();
    }

    /// It was pressed twice. The first time it says this
    pub fn is_sure(&mut self, now: i64, id: i32, text: String) -> bool {
        if self.asks(now, id) {
            self.sure = None;
            return true;
        }
        (self.sure, self.sure_until) = (Some(id), now + SURE_MS);
        self.say(text);
        false
    }

    /// It is to be pressed once more
    pub fn asks(&self, now: i64, id: i32) -> bool {
        self.sure == Some(id) && now < self.sure_until
    }

    /// What it has to say, or Home
    pub fn says<'s>(&'s self, f: &'s Flight) -> Option<(&'s str, u32)> {
        match (&*self.note, &*f.notice) {
            ("", "") => None,
            ("", notice) => Some((notice, TEXT)),
            (note, _) => Some((note, WARN)),
        }
    }

    pub fn signs(&self, f: &Flight) -> Signs {
        let r = &self.recorder;
        Signs { recording: r.on.then_some((f.now - r.since) / 1000), battery: f.battery, lost: f.lost }
    }

    /// The tile in focus is on the screen
    fn follow(&mut self, n: usize) {
        self.at = self.at.min(n.saturating_sub(1));
        self.first = self.first.min(self.at).max((self.at + 1).saturating_sub(WIDE));
    }
}

fn make(f: &Flight, b: &Bar) -> Row {
    match b.kind {
        Kind::Recorder => bar_recorder::row(f, b),
        Kind::Settings => bar_settings::row(f, b),
        Kind::Channels => Row::default(), // bar_channels.rs has them all at once
    }
}

/// Where it lies. `source`: what is received
pub fn frame(b: &Bar, source: Source) -> Area {
    let side = if b.top { Side::Top } else { Side::Foot };
    match b.kind {
        Kind::Channels => bar_channels::frame(source),
        Kind::Settings => panel::place(side, W, H, FOOT),
        Kind::Recorder if source == Source::Hdzero => panel::place(side, RECORDER_WIDE, H, FOOT),
        Kind::Recorder => panel::place(side, RECORDER_W, H, FOOT),
    }
}

/// What this push over the picture opens; `None`: no bar. `pressed`: the number of the key
pub fn open(b: &Bar, key: Key, pressed: i32, now: i64) -> Option<Bar> {
    let kind = match key {
        Key::Up => Kind::Recorder,
        Key::Down => Kind::Settings,
        Key::Right => Kind::Channels,
        _ => return None,
    };
    let top = pressed == PUSHED_UP;
    let fresh = Bar { kind, top, idle_at: now + IDLE_MS, opened_by: pressed, held_until: now + DEAF_MS + AGAIN_MS, ..Bar::default() };
    Some(Bar { band: b.band, recorder: b.recorder.clone(), card: b.card, seconds: b.seconds, own: b.own, own_unread: b.own_unread, tones: b.tones, ..fresh })
}

/// What it shows is read
pub fn begin(f: &Flight, b: &mut Bar) -> Vec<Wish> {
    match b.kind {
        // the drone's own are not in that file
        Kind::Settings => {
            b.look_again();
            let is_unread = [(Source::Analog, b.tones.is_unread), (Source::Hdzero, b.own_unread)].contains(&(f.craft.source, true));
            if is_unread {
                b.say(File::Picture.said(Is::Unread));
            }
        }
        Kind::Channels => b.at = bar_channels::now(f),
        Kind::Recorder => {}
    }
    bar_recorder::tick(f, b).1
}

fn draw_tile(c: &mut impl Canvas, f: &Flight, bar: &Bar, b: Area, (i, t): (usize, &Tile)) {
    let waits = bar.kind == Kind::Settings && bar.waits == Some(t.id);
    let focus = match i == bar.at {
        _ if waits || bar.asks(f.now, t.id) => Focus::Asks,
        true => Focus::Yes,
        false => Focus::No,
    };
    panel::tile(c, b, t, focus, Font::Strong);
    kit::spot(c, b, 0, i, &t.label);
}

fn draw_recorder(c: &mut impl Canvas, f: &Flight, b: &Bar, r: &Row, all: Area) {
    let n = r.tiles.len().max(1) as i32;
    let w = (all.w - 2 * PAD + GAP) / n - GAP;
    for (place, t) in (0..).zip(r.tiles.iter().enumerate()) {
        draw_tile(c, f, b, area(all.x + PAD + place * (w + GAP), all.y + PAD, w, TILE_H), t);
    }
    let foot = area(all.x + PAD, all.y + PAD + TILE_H + 5, all.w - 2 * PAD, panel::foot_h(2));
    let trouble = bar_recorder::trouble(&f.slot, b.card);
    let say = match b.says(f) {
        None if !trouble.is_empty() => (&*trouble, WARN),
        said => said.unwrap_or(("", TEXT)),
    };
    panel::foot(c, foot, 2, say, r.keys, b.signs(f));
}

fn draw_settings(c: &mut impl Canvas, f: &Flight, b: &Bar, r: &Row, all: Area) {
    let (n, wide) = (r.tiles.len(), WIDE as i32);
    let (w, foot) = ((all.w - 2 * PAD - (wide - 1) * GAP) / wide, all.y + PAD + TILE_H);
    for (place, t) in (0..).zip(r.tiles.iter().enumerate().skip(b.first).take(WIDE)) {
        draw_tile(c, f, b, area(all.x + PAD + place * (w + GAP), all.y + PAD, w, TILE_H), t);
    }
    // there is more on that side
    if b.first > 0 {
        kit::center(c, Font::Strong, area(all.x, all.y + PAD, PAD, TILE_H), "‹", ACCENT);
    }
    if b.first + WIDE < n {
        kit::center(c, Font::Strong, area(all.x + all.w - PAD, all.y + PAD, PAD, TILE_H), "›", ACCENT);
    }
    kit::scroll(c, area(all.x + PAD, foot + 9, all.w - 2 * PAD, 8), b.first as i32, wide, n as i32);
    kit::left(c, Font::Small, area(all.x, foot, 900, H - PAD - TILE_H), PAD + 4, r.keys, DIM);
    let room = b.signs(f).draw(c, area(all.x, foot, all.w - PAD - 4, H - PAD - TILE_H));
    if let Some((say, color)) = b.says(f) {
        kit::right(c, Font::Small, room, 0, say, color);
    } else if let Some(whose) = r.tiles.get(b.at).and_then(|t| bar_settings::whose(f, t.id)) {
        kit::right(c, Font::Small, room, 0, whose, TEXT);
    }
}

/// `alone`: the screen is only as large as the panel
pub fn draw(c: &mut impl Canvas, f: &Flight, b: &mut Bar, alone: bool) {
    let all = frame(b, f.craft.source);
    panel::ground(c, all, alone, f.tint.of(BAR));
    if b.kind == Kind::Channels {
        bar_channels::follow(f, b);
        return bar_channels::draw(c, f, b, all);
    }
    let r = make(f, b);
    b.follow(r.tiles.len());
    match b.kind {
        Kind::Recorder => draw_recorder(c, f, b, &r, all),
        _ => draw_settings(c, f, b, &r, all),
    }
}

/// All of it anew: half-transparent colours laid over the last frame would add up
pub fn clear(c: &mut impl Canvas) {
    c.wipe([X, Y, W, H]);
}

/// The push that opened the bar, held on, repeats itself
fn still_held(b: &mut Bar, pressed: i32, now: i64) -> bool {
    if b.opened_by == 0 {
        return false;
    }
    if pressed != b.opened_by || now >= b.held_until {
        b.opened_by = 0;
        return false;
    }
    b.held_until = now + AGAIN_MS;
    true
}

/// The joystick goes to what was pointed at: what was asked of another one is over
pub fn point(b: &mut Bar, at: usize) {
    if b.at != at {
        (b.at, b.waits, b.sure) = (at, None, None);
        b.note.clear();
    }
}

/// Whether this direction goes on by itself while it is held
pub fn goes_on(f: &Flight, b: &Bar, key: Key) -> bool {
    let along = matches!(key, Key::Left | Key::Right);
    let steps = |goes_on: &dyn Fn(&Tile) -> bool| make(f, b).tiles.get(b.at).is_some_and(|t| t.steps && goes_on(t));
    along
        || match b.kind {
            Kind::Channels => true,
            Kind::Settings => steps(&|t| bar_settings::goes_on(f, t)),
            Kind::Recorder => steps(&display_tiles::goes_on),
        }
}

/// `pressed`: the number of the key
pub fn key(f: &Flight, b: &mut Bar, pressed: i32, key: Key) -> Vec<Wish> {
    if still_held(b, pressed, f.now) {
        return vec![];
    }
    b.idle_at = f.now + IDLE_MS;
    let mut wishes = vec![Wish::Quiet];
    if key == Key::Back && b.advanced {
        bar_settings::leave_advanced(f, b);
        return wishes;
    }
    if key == Key::Back {
        wishes.push(Wish::Go(Place::Live, 0));
        return wishes;
    }
    b.note.clear();
    if b.kind == Kind::Channels {
        bar_channels::follow(f, b);
        if key == Key::Ok {
            wishes.extend(bar_channels::ok(f, b));
        } else {
            bar_channels::step(f, b, key);
        }
        return wishes;
    }
    wishes.extend(row_key(f, b, key));
    wishes
}

fn row_key(f: &Flight, b: &mut Bar, key: Key) -> Vec<Wish> {
    let r = make(f, b);
    b.follow(r.tiles.len());
    let Some(t) = r.tiles.get(b.at) else { return vec![] };
    if key != Key::Ok {
        b.sure = None;
    }
    let up = key == Key::Up;
    match (key, b.kind) {
        (Key::Left | Key::Right, _) => {
            b.waits = None;
            b.at = if key == Key::Left { b.at.saturating_sub(1) } else { (b.at + 1).min(r.tiles.len() - 1) };
            vec![]
        }
        (Key::Up | Key::Down, _) if !t.steps => vec![],
        (Key::Up | Key::Down, Kind::Recorder) => bar_recorder::step(f, t, up),
        (Key::Up | Key::Down, Kind::Settings) => bar_settings::step(f, b, t, up),
        (Key::Ok, Kind::Recorder) => bar_recorder::ok(f, b, t),
        (Key::Ok, Kind::Settings) => bar_settings::ok(f, b, t),
        _ => vec![],
    }
}

/// Whether it looks different now, and what follows
pub fn tick(f: &Flight, b: &mut Bar) -> (bool, Vec<Wish>) {
    if f.now >= b.idle_at {
        return (true, vec![Wish::Go(Place::Live, 0)]);
    }
    if f.now < b.tick_at {
        return (false, vec![]);
    }
    b.tick_at = f.now + TICK_MS;
    let over = b.sure.is_some() && f.now >= b.sure_until;
    if over {
        b.sure = None;
        b.note.clear();
    }
    let (changed, wishes) = bar_recorder::tick(f, b); // each of them says that it records
    (over || changed, wishes)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::channels::Source;

    pub fn on(source: Source, channel: &str) -> Flight<'static> {
        let craft = Craft { source, channel: channel.into(), ..Craft::default() };
        Flight { craft, engine: source.about().id, picture: Some(true), ..Flight::default() }
    }

    const PUSH: i32 = 4;

    #[test]
    fn the_push_that_opened_it_means_nothing_while_it_is_held() {
        let mut f = on(Source::Analog, "R5");
        let mut b = open(&Bar::default(), Key::Right, PUSH, 0).unwrap();
        begin(&f, &mut b);
        assert_eq!((b.kind, b.at), (Kind::Channels, 36));
        for now in [500, 700, 900, 1100] {
            f.now = now;
            assert_eq!(key(&f, &mut b, PUSH, Key::Left), []);
        }
        assert_eq!(b.at, 36);
        f.now = 1500;
        assert_eq!((key(&f, &mut b, PUSH, Key::Left), b.at), (vec![Wish::Quiet], 28));
        assert_eq!(open(&b, Key::Left, 3, 0), None);
    }

    #[test]
    fn it_lies_where_it_was_pushed_to() {
        let at = |key, pressed: Key| frame(&open(&Bar::default(), key, pressed as i32 + 1, 0).unwrap(), Source::Analog).y;
        assert_eq!((at(Key::Up, Key::Up), at(Key::Down, Key::Down)), (MARGIN, Y));
        // the side is that of the push, not of what is in it
        assert_eq!((at(Key::Down, Key::Up), at(Key::Up, Key::Down)), (MARGIN, Y));
        assert_eq!(LEFT, area(34, 34, 1800, 1012));
    }

    #[test]
    fn it_closes_by_itself() {
        let mut f = on(Source::Analog, "R5");
        let mut b = open(&Bar::default(), Key::Right, 0, 0).unwrap();
        f.now = IDLE_MS - 1;
        assert_eq!(tick(&f, &mut b), (false, vec![]));
        f.now += 1;
        assert_eq!(tick(&f, &mut b), (true, vec![Wish::Go(Place::Live, 0)]));
    }

    #[test]
    fn once_more_only_for_a_while() {
        let mut b = Bar::default();
        assert!(!b.is_sure(0, 0, "a".into()) && !b.is_sure(10, 1, "b".into()) && b.is_sure(20, 1, "c".into()));
        assert_eq!((&*b.note, b.sure), ("b", None));
        assert!(!b.is_sure(0, 1, "d".into()) && !b.is_sure(SURE_MS, 1, "e".into()));
        let mut f = on(Source::Analog, "R5");
        (f.now, b.idle_at) = (2 * SURE_MS, 1_000_000);
        b.kind = Kind::Channels;
        assert_eq!((tick(&f, &mut b).0, &*b.note, b.sure), (true, "", None));
    }

    #[test]
    fn the_tile_in_focus_is_on_the_screen() {
        let mut b = Bar { at: 11, ..Bar::default() };
        b.follow(12);
        assert_eq!((b.at, b.first), (11, 5));
        b.at = 3;
        b.follow(12);
        assert_eq!(b.first, 3);
        b.follow(0);
        assert_eq!((b.at, b.first), (0, 0));
    }
}
