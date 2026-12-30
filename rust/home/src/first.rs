//! The first page: the user's aircraft and a plus for another one, the receivers, the recordings, and Settings.

use home_ui::{Canvas, Edge, Font, Key};

use crate::behind::ROOM;
use crate::call::Name;
use crate::channels::Source;
use crate::days::moment;
use crate::dji_page;
use crate::fleet::{Craft, Fleet};
use crate::gallery;
use crate::home::{Home, Place, Wish};
use crate::icons::{self, Icon};
use crate::kit::{self, area, Area, ACCENT, BACK, BAD, DIM, EDGE, GOOD, HEADING, ON, TEXT, WARN};
use crate::parts::{Press, HOME};
use crate::recordings;
use crate::services::{Phase, Tone, BROWSER, FOLDER, NETWORK};
use crate::slot::Is;
use crate::storage;
use crate::tile;

/// "Last 15 s"
pub const REPLAY_S: i64 = 15;

const LEFT: i32 = 90;
const WIDE: i32 = 1740;
/// The plus behind the drones, round
const PLUS: i32 = 76;
/// The clock's room, left of the battery
const CLOCK: i32 = 96;
const CRAFT_SHOWN: usize = 4;
/// The newest recordings, as in their own page
pub const CLIPS_SHOWN: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Line {
    Top,
    #[default]
    Craft,
    Receiver,
    Clip,
}

impl Line {
    pub const ALL: [Line; 4] = [Line::Top, Line::Craft, Line::Receiver, Line::Clip];
}

/// The tile with the number `from` is moved; `of` tiles were in its line then
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lift {
    pub from: usize,
    of: usize,
}

/// What the joystick is on, and the first aircraft shown
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Focus {
    pub line: Line,
    pub at: usize,
    pub first: usize,
    /// The tile that was here is moved, and is where the joystick is now
    pub lifted: Option<Lift>,
}

impl Focus {
    /// Which one is at the nth place while one of them is moved: the others make room
    fn under(&self, line: Line, i: usize) -> usize {
        match self.lifted {
            Some(Lift { from, .. }) if line == self.line && i == self.at => from,
            Some(Lift { from, .. }) if line == self.line => {
                let rest = if i < self.at { i } else { i - 1 };
                rest + usize::from(rest >= from)
            }
            _ => i,
        }
    }
}

struct Top {
    name: &'static str,
    icon: Icon,
    /// Empty: none
    service: &'static str,
}

const TV: &str = "airplaytv";
const TOP: [Top; 9] = [
    Top { name: "Auto-start last receiver", icon: Icon::Resume, service: "" },
    Top { name: "Wi-Fi", icon: Icon::Network, service: NETWORK },
    Top { name: "Web page", icon: Icon::Browser, service: BROWSER },
    Top { name: "SMB share", icon: Icon::Folder, service: FOLDER },
    Top { name: "Screen mirroring to PC", icon: Icon::Cast, service: "screencast" },
    Top { name: "Screen mirroring to Mac or TV", icon: Icon::Tv, service: TV },
    Top { name: "Front camera", icon: Icon::Room, service: "" },
    Top { name: "Settings", icon: Icon::Settings, service: "" },
    // beside the battery, so that no other one moves when it comes
    Top { name: "", icon: Icon::Card, service: "" },
];

/// How an icon stands
struct State {
    on: bool,
    word: String,
    color: u32,
}

fn state(h: &Home, t: &Top) -> State {
    let as_on = |on: bool| State { on, word: if on { "On" } else { "Off" }.into(), color: ON };
    if t.icon == Icon::Resume {
        return as_on(h.fleet.resume);
    }
    if let Some(trouble) = storage::trouble(&h.slot, &h.room).filter(|_| t.icon == Icon::Card) {
        return State { on: true, word: format!("{}: {}", trouble.of, trouble.word), color: trouble.color };
    }
    if let Some((_, on)) = room(h).filter(|_| t.icon == Icon::Room) {
        // never "on" with nothing to be seen
        let why = if h.room_why.is_empty() { "no video yet" } else { &h.room_why };
        return if on && h.room_waits { State { on: false, word: why.into(), color: ON } } else { as_on(on) };
    }
    if t.service.is_empty() {
        return State { on: false, word: String::new(), color: ON };
    }
    if let Some(s) = h.services.list.iter().find(|s| s.id == t.service) {
        let warns = s.phase == Phase::On && s.tone >= Tone::Warning;
        return State { on: s.is_on(), word: s.word().into(), color: if warns { s.color() } else { ON } };
    }
    match h.parts.find(t.service) {
        Some(p) => as_on(p.entries.iter().any(|e| e.kind == Press::Switch && e.on)),
        None => State { on: false, word: "Not available".into(), color: ON },
    }
}

/// Home's own part, and whether the front cameras are to be seen behind Home
fn room(h: &Home) -> Option<(usize, bool)> {
    let own = h.parts.place(HOME)?;
    Some((own, h.parts.list[own].field(ROOM)?.is_on()))
}

/// A service that is not in what is loaded has no icon. When the program of all of them has stopped, Network says so
fn tops<'t>(h: &Home) -> Vec<&'t Top> {
    let known = |id: &str| h.services.has(id) || h.parts.has(id) || (id == NETWORK && h.services.is_gone());
    let troubled = storage::trouble(&h.slot, &h.room).is_some();
    TOP.iter()
        .filter(|t| match t.icon {
            Icon::Card => troubled,
            Icon::Room => room(h).is_some(),
            _ => t.service.is_empty() || known(t.service),
        })
        .collect()
}

/// Those of the list, and behind them those that are only heard
fn drones(h: &Home) -> usize {
    h.fleet.crafts.len() + h.found.tiles.len()
}

fn drone<'h>(h: &'h Home<'_>, i: usize) -> Option<&'h Craft> {
    h.fleet.crafts.get(i).or_else(|| h.found.tiles.get(i.checked_sub(h.fleet.crafts.len())?))
}

/// Tiles of drones that are only heard have come or gone, from `was` to `now`, behind `own` others: what was in focus still is. The
/// place of one that has gone is the plus
pub fn stays(f: Focus, own: usize, was: &[Craft], now: &[Craft]) -> Focus {
    let Some(i) = f.at.checked_sub(own).filter(|_| f.line == Line::Craft) else { return f };
    let there = was.get(i).and_then(|c| now.iter().position(|n| n.is_same(c)));
    Focus { at: own + there.unwrap_or(now.len()), ..f }
}

fn clips_shown(h: &Home) -> usize {
    h.card.clips.len().min(CLIPS_SHOWN)
}

/// The cells of a line, and where each one is. "Last 15 s" waits left of the newest recording: seen only when the joystick
/// goes there
struct Cells {
    tops: usize,
    clips: usize,
    crafts: usize,
    receivers: usize,
    /// Between two tiles of receivers
    step: i32,
    /// And of drones: with a full line they make room for the plus
    craft_step: i32,
    first: usize,
    replay: bool,
}

impl Cells {
    fn new(h: &Home, f: Focus) -> Self {
        Self {
            tops: tops(h).len(),
            clips: clips_shown(h),
            crafts: drones(h),
            receivers: h.receivers().len() + usize::from(dji_page::is_on(h)),
            step: if h.receivers().len() + usize::from(dji_page::is_on(h)) > CRAFT_SHOWN { 353 } else { 441 },
            craft_step: if drones(h) < CRAFT_SHOWN { 441 } else { 416 },
            first: f.first,
            replay: f.line == Line::Clip && f.at == 0,
        }
    }

    fn count(&self, line: Line) -> usize {
        match line {
            Line::Top => self.tops,
            Line::Craft => self.crafts + 1,
            Line::Receiver => self.receivers,
            Line::Clip => self.clips + 2,
        }
    }

    fn place(&self, line: Line, i: usize) -> Area {
        let i = i as i32;
        match line {
            Line::Top => area(LEFT + WIDE - 124 - CLOCK - (self.tops as i32 - i) * 92, 40, 76, 76),
            // the plus is always on the screen
            Line::Craft if i == self.crafts as i32 => area(LEFT + (i - self.first as i32).min(CRAFT_SHOWN as i32) * self.craft_step, 299, PLUS, PLUS),
            Line::Craft => area(LEFT + (i - self.first as i32) * self.craft_step, 194, self.craft_step - 24, 286),
            Line::Receiver => area(LEFT + i * self.step, 556, self.step - 24, 116),
            Line::Clip => {
                // the others have no time below a picture
                let h = if (1..=self.clips as i32).contains(&i) { gallery::H } else { gallery::PICTURE };
                area(LEFT + (i - i32::from(!self.replay)) * 353, 748, gallery::W, h)
            }
        }
    }

    /// Up and down go to what is nearest below or above, not to the same number
    fn nearest(&self, line: Line, x: i32) -> usize {
        self.seen(line, 1).min_by_key(|i| (middle(self.place(line, *i)) - x).abs()).unwrap_or(0)
    }

    /// Those of a line that are on the screen. `clip`: the first one of the recordings
    fn seen(&self, line: Line, clip: usize) -> impl Iterator<Item = usize> {
        let (n, first) = (self.count(line), self.first);
        (if line == Line::Clip { clip } else { 0 }..n).filter(move |i| line != Line::Craft || i + 1 == n || (first..first + CRAFT_SHOWN).contains(i))
    }
}

fn middle(b: Area) -> i32 {
    b.x + b.w / 2
}

/// What the icon does and how it stands; for the one in focus
fn draw_tip(c: &mut impl Canvas, b: Area, name: &str, word: &str) {
    let tip = [name, word].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(": ");
    let w = c.text_width(Font::Small, &tip) + 40;
    let t = area((b.x + (b.w - w) / 2).min(LEFT + WIDE - w), b.y + b.h + 14, w, 46);
    c.rect(t.x, t.y, t.w, t.h, 12, ACCENT);
    kit::center(c, Font::Small, t, &tip, BACK);
}

/// A battery and its percentage; green while it charges, red when it is nearly empty
fn draw_battery(c: &mut impl Canvas, percent: i32, charging: bool) {
    let b = area(LEFT + WIDE - 112, 66, 40, 22);
    let color = match percent {
        _ if charging => GOOD,
        ..=15 => BAD,
        _ => TEXT,
    };
    c.outline(b.x, b.y, b.w, b.h, Edge { radius: 5, width: 2 }, color);
    c.rect(b.x + b.w + 1, b.y + 7, 4, 8, 2, color);
    if percent >= 4 {
        c.rect(b.x + 5, b.y + 5, (b.w - 10) * percent / 100, b.h - 10, 2, color);
    }
    kit::right(c, Font::Small, area(LEFT + WIDE - 70, 40, 70, 76), 0, &format!("{percent}%"), color);
}

fn draw_top(c: &mut impl Canvas, h: &Home, f: Focus, cells: &Cells) {
    for (i, t) in tops(h).into_iter().enumerate() {
        let (focus, s, b) = (f.line == Line::Top && f.at == i, state(h, t), cells.place(Line::Top, i));
        let off = if focus || t.icon == Icon::Settings { TEXT } else { DIM };
        kit::tile(c, b, b.h / 2, focus);
        icons::draw(c, t.icon, middle(b), b.y + b.h / 2, if s.on { s.color } else { off });
        if s.on {
            // the frame of the one in focus has the same colour: a gap keeps them apart
            if focus {
                c.rect(b.x + b.w - 22, b.y, 22, 22, 11, BACK);
            }
            c.rect(b.x + b.w - 18, b.y + 4, 14, 14, 7, s.color);
        }
        if focus {
            draw_tip(c, b, t.name, &s.word);
        }
    }
    if let Some(now) = moment(h.wall) {
        kit::right(c, Font::Small, area(LEFT + WIDE - 124 - CLOCK, 40, CLOCK, 76), 0, &now.time(), TEXT);
    }
    if let Some(percent) = h.battery {
        draw_battery(c, percent, h.charging);
    }
}

/// One aircraft: the drawing, with its name. `heard`: there is a signal on its channel
pub fn draw_craft(c: &mut impl Canvas, h: &Home, craft: &Craft, heard: bool, b: Area, focus: bool) {
    let is_on = h.is_on(craft);
    let (sub, color) = match () {
        _ if h.runs(craft) => ("Running".into(), GOOD),
        _ if is_on => (format!("On, {}", craft.sub()), GOOD),
        _ if heard && craft.name.is_empty() => (format!("Signal, {}", craft.channel), GOOD),
        _ if heard => (format!("Signal, {}", craft.sub()), GOOD),
        _ => (craft.sub(), DIM),
    };
    kit::tile(c, b, 24, focus);
    kit::drone(c, middle(b), b.y + 98, craft.source.about().rotor);
    if is_on && !focus {
        c.outline(b.x, b.y, b.w, b.h, Edge { radius: 24, width: 4 }, GOOD);
    }
    kit::text(c, Font::Strong, b.x + 29, b.y + 182, b.w - 58, craft.said(), TEXT);
    kit::text(c, Font::Small, b.x + 29, b.y + 229, b.w - 58, &sub, color);
}

/// One that is moved lies higher
fn lifted(c: &mut impl Canvas, f: Focus, focus: bool, b: Area) -> Area {
    if !focus || f.lifted.is_none() {
        return b;
    }
    c.outline(b.x, b.y, b.w, b.h, Edge { radius: 24, width: 2 }, EDGE);
    area(b.x, b.y - 22, b.w, b.h)
}

/// Beside "My drones": the ones that are on, also when their tiles are further along. Of one that nobody can tell: no name
fn who_is_on(h: &Home) -> String {
    let names: Vec<&str> = h.calls.on.iter().filter_map(|i| h.fleet.crafts.get(*i)).map(|c| &*c.name).collect();
    match names[..] {
        [] if h.calls.nameless => "Drone linked, name unknown".into(),
        [] => String::new(),
        _ => format!("On: {}", names.join(", ")),
    }
}

/// This drone, which is on, for the joystick; `None` when the joystick is on such a one already, or on a tile that is moved
pub fn to_the_one_on(h: &Home, f: Focus, name: &Name) -> Option<Focus> {
    let is_there = f.lifted.is_some() || (f.line == Line::Craft && h.calls.on.contains(&f.at));
    let at = h.calls.on.iter().copied().find(|i| h.fleet.crafts.get(*i).is_some_and(|c| c.radio.as_ref() == Some(name))).filter(|_| !is_there)?;
    let mut to = Focus { line: Line::Craft, at, ..f };
    to.follow(h);
    Some(to)
}

fn draw_crafts(c: &mut impl Canvas, h: &Home, f: Focus, cells: &Cells) {
    c.text(Font::Small, LEFT, 150, "My drones", HEADING);
    let from = c.text_width(Font::Small, "My drones") + 32;
    kit::text(c, Font::Small, LEFT + from, 150, WIDE - from, &who_is_on(h), GOOD);
    let n = drones(h);
    for i in f.first..n.min(f.first + CRAFT_SHOWN) {
        let focus = f.line == Line::Craft && f.at == i;
        let b = lifted(c, f, focus, cells.place(Line::Craft, i));
        let at = f.under(Line::Craft, i);
        if let Some(craft) = drone(h, at) {
            let heard = at >= h.fleet.crafts.len() || h.found.own.contains(&at);
            draw_craft(c, h, craft, heard, b, focus);
        }
    }
    draw_plus(c, cells.place(Line::Craft, n), f.line == Line::Craft && f.at == n, n == 0);
    kit::scroll(c, area(LEFT, 492, WIDE, 10), f.first as i32, CRAFT_SHOWN as i32, n as i32);
    if f.first > 0 {
        c.text(Font::Strong, LEFT - 44, 312, "‹", ACCENT);
    }
    if f.first + CRAFT_SHOWN < n {
        c.text(Font::Strong, LEFT + WIDE + 24, 312, "›", ACCENT);
    }
}

/// `alone`: without a drone its name is always there
fn draw_plus(c: &mut impl Canvas, b: Area, focus: bool, alone: bool) {
    kit::tile(c, b, PLUS / 2, focus);
    let (x, y) = (middle(b), b.y + b.h / 2);
    c.rect(x - 15, y - 2, 30, 4, 2, TEXT);
    c.rect(x - 2, y - 15, 4, 30, 2, TEXT);
    if alone {
        kit::left(c, Font::Body, area(b.x + b.w, b.y, WIDE - b.w, b.h), 28, ADD, TEXT);
    } else if focus {
        draw_tip(c, b, ADD, "");
    }
}

const LEGACY: &str = "DJI legacy";
const ADD: &str = "Add drone";

/// The last tile of the receivers: DJI's own screen without anything of ours. There while DJI's other tile is ours, and always at the end
fn is_legacy(h: &Home, i: usize) -> bool {
    dji_page::is_on(h) && i == h.receivers().len()
}

/// What is said of a receiver, its colour, and the bars of its signal
fn receiver(h: &Home, source: Source) -> (String, u32, Option<i32>) {
    let r = &h.receiver;
    let ours = h.receives().is_some() || r.quiet;
    let runs = r.running.as_ref().filter(|c| c.source == source);
    let linked = h.link.linked.filter(|_| source == Source::Dji && !ours);
    let signal = match runs {
        _ if linked == Some(true) => h.link.signal,
        Some(_) if source != Source::Dji => r.signal,
        _ => None,
    };
    let (said, color) = match (linked, runs) {
        (Some(false), _) => ("No drone".into(), DIM),
        (Some(true), _) if h.dji.is_empty() => ("Linked".into(), GOOD),
        (Some(true), _) => (h.dji.clone(), GOOD),
        (_, Some(_)) if source == Source::Dji => ("Running".into(), GOOD),
        (_, Some(c)) => match r.picture {
            Some(false) => (format!("{}, no video", c.channel), WARN),
            Some(true) => (format!("{}, video", c.channel), GOOD),
            None => (format!("Running, {}", c.channel), GOOD),
        },
        _ if source == Source::Dji => (if dji_page::is_on(h) { "Home panels" } else { "DJI menus" }.into(), DIM),
        _ if !h.fleet.used[source as usize] => ("Choose a channel".into(), DIM),
        _ => (format!("Last: {}", h.fleet.receivers[source as usize]), DIM),
    };
    (said, color, signal)
}

fn draw_receivers(c: &mut impl Canvas, h: &Home, f: Focus, cells: &Cells) {
    c.text(Font::Small, LEFT, 512, "Receivers", HEADING);
    let all = h.receivers();
    if is_legacy(h, all.len()) {
        let (b, focus) = (cells.place(Line::Receiver, all.len()), f.line == Line::Receiver && f.at == all.len());
        kit::tile(c, b, 20, focus);
        kit::text(c, Font::Strong, b.x + 27, b.y + 15, b.w - 54, LEGACY, TEXT);
        kit::text(c, Font::Small, b.x + 27, b.y + 60, b.w - 54, "DJI screen", DIM);
    }
    for i in 0..all.len() {
        let Some(source) = all.get(f.under(Line::Receiver, i)).copied() else { continue };
        let b = lifted(c, f, f.line == Line::Receiver && f.at == i, cells.place(Line::Receiver, i));
        let (said, color, signal) = receiver(h, source);
        kit::tile(c, b, 20, f.line == Line::Receiver && f.at == i);
        kit::text(c, Font::Strong, b.x + 27, b.y + 15, b.w - 54, source.about().name, TEXT);
        kit::text(c, Font::Small, b.x + 27, b.y + 60, b.w - 54, &said, color);
        if let Some(signal) = signal {
            kit::bars(c, b.x + b.w - 86, b.y + 56, signal);
        }
    }
}

/// "13 Dec", which is empty for today, and "14:32"
fn when(clip: i64, now: i64) -> [String; 2] {
    let Some(m) = moment(clip) else { return Default::default() };
    [moment(now).map_or(String::new(), |now| m.day.brief(now.day)), m.time()]
}

/// The last seconds, the newest recordings, all of them
fn draw_clips(c: &mut impl Canvas, h: &Home, f: Focus, cells: &Cells) {
    c.text(Font::Small, LEFT, 704, "Recordings", HEADING);
    if !cells.replay {
        c.text(Font::Strong, LEFT - 44, 816, "‹", ACCENT);
    }
    for i in usize::from(!cells.replay)..cells.clips + 2 {
        let b = cells.place(Line::Clip, i);
        let focus = f.line == Line::Clip && f.at == i;
        let (mut room, mut sub_color) = (None, DIM);
        let (title, sub, color) = match i {
            0 => (format!("Last {REPLAY_S} s"), if cells.clips > 0 { "Replay" } else { "No recordings" }.into(), ACCENT),
            _ if i > cells.clips => {
                let known = h.card.total > 0 || h.slot.is == Is::Ready;
                let sub = if known { format!("{} on the card", h.card.total) } else { h.slot.brief().into() };
                let trouble = storage::trouble(&h.slot, &h.room).map(|t| (t.said, t.color));
                room = trouble.or_else(|| Some((storage::free(&h.slot, &h.room)?, DIM)));
                let sub = match two_lines(&mut room) {
                    Some((first, color)) => {
                        sub_color = color;
                        first
                    }
                    None => sub,
                };
                ("All recordings".into(), sub, TEXT)
            }
            _ => {
                let [day, time] = when(h.card.clips[i - 1].when, h.wall);
                gallery::draw_cell(c, h, i - 1, (b.x, b.y), [&day, &time], focus);
                continue;
            }
        };
        kit::tile(c, b, 20, focus);
        kit::text(c, Font::Strong, b.x + 24, b.y + if room.is_some() { 24 } else { 46 }, b.w - 48, &title, color);
        kit::text(c, Font::Small, b.x + 24, b.y + if room.is_some() { 76 } else { 98 }, b.w - 48, &sub, sub_color);
        if let Some((said, color)) = room {
            kit::text(c, Font::Small, b.x + 24, b.y + 118, b.w - 36, &said, color);
        }
    }
}

/// What is wrong with the card, when it has two parts: both lines of the tile. The first one, and its colour; the second one stays
fn two_lines(room: &mut Option<(String, u32)>) -> Option<(String, u32)> {
    let (said, color) = room.as_mut()?;
    let (first, second) = said.split_once(", ")?;
    let first = format!("{first},");
    *said = second.to_owned();
    Some((first, *color))
}

/// The receiver in focus, when a press starts it on its last channel
fn starts_at_once(h: &Home, f: Focus) -> Option<Source> {
    let source = h.receivers().get(f.at).copied().filter(|_| f.line == Line::Receiver)?;
    let runs = h.receiver.running.as_ref().is_some_and(|c| c.source == source);
    (source != Source::Dji && !runs && h.fleet.used[source as usize] && h.engine(source).is_some()).then_some(source)
}

/// Where a tile that is moved can go
fn draw_arrows(c: &mut impl Canvas, h: &Home, cells: &Cells, f: Focus) {
    if f.lifted.is_none() {
        return;
    }
    let b = held_area(cells, f);
    let y = b.y - 22 + b.h / 2 + 14;
    if f.at > 0 {
        c.text(Font::Strong, b.x + 10, y, "‹", ACCENT);
    }
    if f.at + 1 < movable(h, f.line) {
        c.text(Font::Strong, b.x + b.w - 24, y, "›", ACCENT);
    }
}

/// The number of the tile in focus, when holding the joystick does something
fn tile_at(h: &Home, f: Focus) -> Option<usize> {
    match f.line {
        Line::Craft => (f.at < h.fleet.crafts.len()).then_some(f.at),
        Line::Receiver => h.receivers().get(f.at).map(|s| tile::number(*s)),
        _ => None,
    }
}

/// The place of the tile in focus on the screen, for what shows how long it is held
fn held_area(cells: &Cells, f: Focus) -> Area {
    cells.place(f.line, f.at)
}

/// Each tile that is on the screen, for who points at it
fn put_spots(c: &mut impl Canvas, h: &Home, f: Focus, cells: &Cells) {
    for line in Line::ALL {
        for i in cells.seen(line, usize::from(!cells.replay)) {
            let clip = i.checked_sub(1).filter(|n| line == Line::Clip && *n < cells.clips);
            let own = Focus { line, at: f.under(line, i), ..f };
            let what = clip.map_or_else(|| tells(h, own).0, |n| h.card.clips[n].name.to_string_lossy().into_owned());
            kit::spot(c, cells.place(line, i), line as u8, i, &what);
        }
    }
}

/// The joystick goes to what was pointed at. Whether it can be pressed: a tile that is moved only goes along its own line
pub fn point(h: &Home, f: &mut Focus, line: u8, at: usize) -> bool {
    let Some(line) = Line::ALL.into_iter().find(|l| *l as u8 == line) else { return false };
    if f.lifted.is_some() && (line != f.line || at >= movable(h, line)) {
        return false;
    }
    (f.line, f.at) = (line, at);
    f.follow(h);
    true
}

/// `notice`: what Home has to say. `fills`: kit::fills
pub fn draw(c: &mut impl Canvas, h: &Home, f: Focus, notice: &str, fills: i32) {
    let cells = Cells::new(h, f);
    draw_top(c, h, f, &cells);
    draw_crafts(c, h, f, &cells);
    draw_receivers(c, h, f, &cells);
    draw_clips(c, h, f, &cells);
    put_spots(c, h, f, &cells);
    kit::fills(c, held_area(&cells, f), fills);
    draw_arrows(c, h, &cells, f);
    let at_once = starts_at_once(h, f);
    let hold = tile_at(h, f).is_some() && !h.fleet.menu;
    let on = h.fleet.crafts.get(f.at).filter(|c| f.line == Line::Craft && h.is_on(c)).map(|c| &*c.name);
    let (said, color) = match h.receives() {
        _ if f.lifted.is_some() => ("Left, Right: move. Press: drop. Back: cancel.".into(), TEXT),
        _ if !notice.is_empty() => (notice.into(), TEXT),
        _ if on.is_some() => (format!("Press: start {}. Hold: edit or move. Back: return.", on.unwrap_or_default()), DIM),
        _ if h.search.looking => ("Searching for fpvOS drone".into(), DIM),
        _ if h.found.listening => ("Searching for drones".into(), DIM),
        _ if at_once.is_some() => {
            let on = &h.fleet.receivers[at_once.unwrap_or_default() as usize];
            (format!("Press: start on {on}. Hold: channels, edit or move. Back: return."), DIM)
        }
        Some(running) => (format!("Joystick: choose. Press: open. Back: video. Hold Back: stop {}.", running.said()), DIM),
        None if hold => ("Joystick: choose. Press: open. Hold: edit or move. Back: return.".into(), DIM),
        None => ("Joystick: choose. Press: open. Back: return.".into(), DIM),
    };
    c.text(Font::Small, LEFT, 1000, &said, color);
}

/// Its picture; before the first time its channels
fn open_receiver(h: &Home, source: Source) -> Wish {
    let runs = h.receiver.running.as_ref().is_some_and(|c| c.source == source);
    match source {
        // DJI's screen counts as running from the first time that it was opened: its page comes all the same, and its picture is
        // ours again after DJI legacy
        Source::Dji => dji_page::open(h),
        _ if runs => Wish::Go(Place::Live, 0),
        _ if h.fleet.used[source as usize] => Wish::Start(Craft { source, channel: h.fleet.receivers[source as usize].clone(), ..Craft::default() }),
        _ => Wish::Channels(source),
    }
}

/// What a press opens; a tile when it is let go
pub fn open(h: &Home, f: Focus) -> Wish {
    let i = f.at;
    match f.line {
        Line::Top => match tops(h).get(i) {
            Some(t) if t.icon == Icon::Room && room(h).is_some() => {
                let (own, on) = room(h).unwrap_or_default();
                Wish::Set(own, vec![(ROOM.into(), if on { "off" } else { "on" }.into())])
            }
            Some(t) if t.icon == Icon::Resume => Wish::Keep(Box::new(Fleet { resume: !h.fleet.resume, ..h.fleet.clone() })),
            Some(t) if t.icon == Icon::Card => storage::trouble(&h.slot, &h.room).map_or(Wish::Settings, |t| t.wish()),
            Some(t) if !t.service.is_empty() => Wish::Service(t.service),
            _ => Wish::Settings,
        },
        Line::Craft => match drone(h, i) {
            Some(craft) => Wish::Start(craft.clone()),
            None if i == drones(h) => Wish::Go(Place::New, 0),
            None => Wish::Redraw, // it went in this moment
        },
        Line::Receiver if is_legacy(h, i) => Wish::DjiLegacy,
        Line::Receiver => {
            let Some(source) = h.receivers().get(i).copied() else { return Wish::Redraw };
            open_receiver(h, source)
        }
        Line::Clip if i > clips_shown(h) => Wish::Go(Place::Clips, 0),
        Line::Clip if i == 0 => Wish::Replay,
        Line::Clip => Wish::Card(recordings::Wish::Play(i - 1)),
    }
}

/// What a tile stands for: its number may be another one's a moment later
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tile {
    Craft(Craft),
    Receiver(Source),
    Legacy,
}

pub fn tile(h: &Home, f: Focus) -> Option<Tile> {
    match f.line {
        Line::Craft => drone(h, f.at).cloned().map(Tile::Craft),
        Line::Receiver if is_legacy(h, f.at) => Some(Tile::Legacy),
        Line::Receiver => h.receivers().get(f.at).copied().map(Tile::Receiver),
        _ => None,
    }
}

/// What holding the joystick opens
pub fn held(h: &Home, f: Focus) -> Option<Wish> {
    if f.line == Line::Receiver && is_legacy(h, f.at) {
        return Some(Wish::DjiLegacy);
    }
    tile_at(h, f).map(|at| Wish::Enter(Place::Tile, at))
}

/// The tile with this number is moved from now on
pub fn lift(h: &Home, f: &mut Focus, number: usize) {
    let place = match tile::source(number) {
        Some(source) => h.receivers().iter().position(|s| *s == source).map(|at| (Line::Receiver, at)),
        None => (number < h.fleet.crafts.len()).then_some((Line::Craft, number)),
    };
    if let Some((line, at)) = place {
        *f = Focus { line, at, first: f.first, lifted: Some(Lift { from: at, of: movable(h, line) }) };
        f.follow(h);
    }
}

/// How many places a tile of this line has
fn movable(h: &Home, line: Line) -> usize {
    if line == Line::Craft {
        h.fleet.crafts.len()
    } else {
        h.receivers().len()
    }
}

fn move_key(h: &Home, f: &mut Focus, Lift { from, of }: Lift, key: Key) -> Option<Wish> {
    let n = movable(h, f.line);
    match key {
        // one came or went meanwhile
        _ if of != n => f.lifted = None,
        Key::Left => f.at = f.at.saturating_sub(1),
        Key::Right => f.at = (f.at + 1).min(n - 1),
        Key::Back => (f.at, f.lifted) = (from, None),
        Key::Ok => {
            let all = h.receivers();
            let shown: Vec<Source> = (0..n).filter_map(|i| all.get(f.under(Line::Receiver, i)).copied()).collect();
            let fleet = if f.line == Line::Craft { h.fleet.moved(from, f.at) } else { h.fleet.ordered(&shown) };
            f.lifted = None;
            return (f.at != from).then(|| Wish::Keep(Box::new(fleet)));
        }
        _ => {}
    }
    f.follow(h);
    None
}

impl Focus {
    fn follow(&mut self, h: &Home) {
        self.show(self.at.min(drones(h).saturating_sub(1)));
    }

    /// The nth drone is on the screen
    fn show(&mut self, at: usize) {
        if self.line == Line::Craft {
            self.first = self.first.min(at).max((at + 1).saturating_sub(CRAFT_SHOWN));
        }
    }

    /// Whatever leads away: a tile that is moved is where it was
    pub fn put_back(&mut self) {
        if let Some(Lift { from, .. }) = self.lifted.take() {
            self.at = from;
            self.show(from);
        }
    }

    /// Tiles may have come or gone meanwhile, as that of a hidden receiver that ended: then the numbers mean others, and nothing is moved
    pub fn fits(mut self, h: &Home) -> Self {
        self.lifted = self.lifted.filter(|l| l.of == movable(h, self.line));
        self.at = self.at.min(Cells::new(h, self).count(self.line) - 1);
        // no empty places at the right while there are drones left of the first one
        self.first = self.first.min(drones(h).saturating_sub(CRAFT_SHOWN));
        self.follow(h);
        self
    }
}

/// For the walk through the pages from a computer: what is in focus, and how many there are in its line
pub fn tells(h: &Home, f: Focus) -> (String, usize) {
    let label = match f.line {
        Line::Top => tops(h).get(f.at).map_or("", |t| t.name),
        Line::Craft => drone(h, f.at).map_or(ADD, |c| c.said()),
        Line::Receiver => h.receivers().get(f.at).map_or(LEGACY, |s| s.about().name),
        Line::Clip if f.at == 0 => "Last 15 s",
        Line::Clip if f.at > clips_shown(h) => "All recordings",
        Line::Clip => "Recording",
    };
    (label.to_owned(), Cells::new(h, f).count(f.line))
}

/// Whether this direction goes on by itself while it is held
pub fn goes_on(h: &Home, f: Focus, key: Key) -> bool {
    match key {
        Key::Left => f.at > 0,
        Key::Right if f.lifted.is_some() => f.at + 1 < movable(h, f.line),
        Key::Up | Key::Down if f.lifted.is_some() => false,
        Key::Right => f.at + 1 < Cells::new(h, f).count(f.line),
        Key::Up => f.line as usize > 0,
        _ => f.line as usize + 1 < Line::ALL.len(),
    }
}

pub fn key(h: &Home, f: &mut Focus, key: Key) -> Option<Wish> {
    if let Some(lift) = f.lifted {
        return move_key(h, f, lift, key);
    }
    // the card may have changed
    f.at = f.at.min(Cells::new(h, *f).count(f.line) - 1);
    let cells = Cells::new(h, *f);
    let x = middle(cells.place(f.line, f.at));
    let line = f.line as usize;
    let to = |line: Line| (line, cells.nearest(line, x));
    match key {
        Key::Left if f.at == 0 && f.line != Line::Top => return Some(Wish::Settings),
        Key::Left => f.at = f.at.saturating_sub(1),
        Key::Right => f.at = (f.at + 1).min(cells.count(f.line) - 1),
        Key::Up if line > 0 => (f.line, f.at) = to(Line::ALL[line - 1]),
        Key::Down if line + 1 < Line::ALL.len() => (f.line, f.at) = to(Line::ALL[line + 1]),
        Key::Back => (f.line, f.at) = (Line::Craft, 0),
        Key::Ok if tile(h, *f).is_some() => return Some(Wish::PressTile),
        Key::Ok => return Some(open(h, *f)),
        _ => {}
    }
    f.follow(h);
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::Field;
    use crate::fleet::parse;
    use crate::parts::{Part, Parts};
    use crate::services::{Service, Services};

    struct Nothing;

    impl Canvas for Nothing {
        fn rect(&mut self, _: i32, _: i32, _: i32, _: i32, _: i32, _: u32) {}
        fn outline(&mut self, _: i32, _: i32, _: i32, _: i32, _: Edge, _: u32) {}
        fn text(&mut self, _: Font, _: i32, _: i32, _: &str, _: u32) {}
        fn text_width(&mut self, _: Font, _: &str) -> i32 {
            0
        }
        fn line_height(&mut self, _: Font) -> i32 {
            0
        }
        fn paint(&mut self, _: i32, _: i32, _: i32, _: i32, _: &dyn Fn(i32, i32, u32) -> u32) {}
    }

    fn with(crafts: usize) -> Home<'static> {
        let text: String = (0..crafts).map(|i| format!("craft=analog|R{}|a{i}\n", i % 8 + 1)).collect();
        Home { fleet: parse(&text), ..Home::default() }
    }

    fn keys(h: &Home, f: Focus, all: &[Key]) -> Focus {
        all.iter().fold(f, |mut f, k| {
            assert_eq!(key(h, &mut f, *k), None);
            f
        })
    }

    #[test]
    fn along_the_aircraft() {
        let h = with(6);
        let f = keys(&h, Focus::default(), &[Key::Right; 5]);
        assert_eq!((f.at, f.first, goes_on(&h, f, Key::Right)), (5, 2, true));
        // the plus comes last, and the drones stay where they are
        let plus = keys(&h, f, &[Key::Right; 9]);
        assert_eq!((plus.at, plus.first, goes_on(&h, plus, Key::Right)), (6, 2, false));
        assert_eq!(keys(&h, plus, &[Key::Left]), f);
        assert_eq!(keys(&h, f, &[Key::Left; 4]), Focus { line: Line::Craft, at: 1, first: 1, lifted: None });
        // the second of those on the screen: below it the second receiver
        let below = keys(&h, Focus { at: 3, ..f }, &[Key::Down]);
        assert_eq!((below.line, below.at), (Line::Receiver, 1));
        assert_eq!(keys(&h, below, &[Key::Up]).at, 3);
        assert_eq!(keys(&h, below, &[Key::Back]), Focus::default());
    }

    /// Always there and always on the screen, wherever the line begins, small, and over none of the tiles
    #[test]
    fn a_plus_behind_the_drones() {
        for n in [0, 1, 3, 4, 5, 12] {
            let (h, last) = (with(n), Focus { at: 99, ..Focus::default() });
            let f = last.fits(&h);
            assert_eq!((tells(&h, f), f.at, f.first), ((ADD.to_owned(), n + 1), n, n.saturating_sub(CRAFT_SHOWN)));
            assert_eq!((open(&h, f), tile(&h, f), held(&h, f)), (Wish::Go(Place::New, 0), None, None));
            draw(&mut Nothing, &h, f, "", 0);
            for first in 0..=n.saturating_sub(CRAFT_SHOWN) {
                let cells = Cells::new(&h, Focus { first, ..Focus::default() });
                let all: Vec<_> = cells.seen(Line::Craft, 0).map(|i| cells.place(Line::Craft, i)).collect();
                assert_eq!(all.len(), n.min(CRAFT_SHOWN) + 1);
                assert!(all.windows(2).all(|b| b[0].x + b[0].w + 24 == b[1].x), "{n}: {all:?}");
                let plus = all[all.len() - 1];
                assert!(plus.x + plus.w <= LEFT + WIDE && plus.w * 5 < 416, "{n}: {plus:?}");
            }
        }
        // from the last receiver up: without going past all of them
        let h = with(12);
        let end = Focus { line: Line::Top, at: 99, ..Focus::default() }.fits(&h);
        assert_eq!(cells_nearest(&h, end, LEFT + WIDE), 12);
        // the last of six goes: the plus is still the last one, and the line is full. Also when the joystick is somewhere else
        let was = keys(&with(6), Focus::default(), &[Key::Right; 9]);
        assert_eq!((was.fits(&with(5)).at, was.fits(&with(5)).first), (5, 1));
        assert_eq!(Focus { line: Line::Receiver, at: 1, ..was }.fits(&with(3)), Focus { line: Line::Receiver, at: 1, ..Focus::default() });
        assert_eq!(open(&with(2), Focus { at: 3, ..Focus::default() }), Wish::Redraw);
    }

    #[test]
    fn drones_that_are_only_heard() {
        let heard = |source, channel: &str| Craft { source, channel: channel.into(), ..Craft::default() };
        let (r5, r1) = (heard(Source::Analog, "R5"), heard(Source::Hdzero, "R1"));
        let mut h = with(2);
        h.found.tiles = vec![r5.clone(), r1.clone()];
        let on = |at| Focus { at, ..Focus::default() };
        assert_eq!((tells(&h, on(2)), tells(&h, on(4))), (("Analog".into(), 5), (ADD.into(), 5)));
        assert_eq!((open(&h, on(3)), open(&h, on(4))), (Wish::Start(r1.clone()), Wish::Go(Place::New, 0)));
        // they are not in the list: nothing to edit, and not to be moved, nor another one among them
        assert_eq!((held(&h, on(2)), held(&h, on(1))), (None, Some(Wish::Enter(Place::Tile, 1))));
        assert_eq!((movable(&h, Line::Craft), on(9).fits(&h).at), (2, 4));
        draw(&mut Nothing, &h, on(2), "", 0);
        // what is in focus stays the same one when they come and go
        let stay = |at, was: &[Craft], now: &[Craft]| stays(on(at), 2, was, now).at;
        let both = [r5.clone(), r1.clone()];
        assert_eq!((stay(1, &[], &both), stay(2, &[], &both)), (1, 4), "a drone of the list; the plus");
        assert_eq!((stay(3, &both, &[r1.clone()]), stay(2, &both, &[r1])), (2, 3), "it moved up; it has gone");
        assert_eq!((stay(4, &both, &[]), stay(3, &both, &[])), (2, 2));
        let top = Focus { line: Line::Top, at: 5, ..Focus::default() };
        assert_eq!(stays(top, 2, &both, &[]), top);
    }

    fn cells_nearest(h: &Home, f: Focus, x: i32) -> usize {
        Cells::new(h, f).nearest(Line::Craft, x)
    }

    #[test]
    fn left_of_the_first_one_are_the_settings() {
        let h = with(1);
        let mut f = Focus::default();
        assert_eq!(key(&h, &mut f, Key::Left), Some(Wish::Settings));
        // of the recordings first the last seconds, and only when the joystick goes there
        let mut f = keys(&h, f, &[Key::Down, Key::Down]);
        assert_eq!((f.line, f.at), (Line::Clip, 1));
        assert_eq!(key(&h, &mut f, Key::Left), None);
        assert_eq!(key(&h, &mut f, Key::Ok), Some(Wish::Replay));
        assert_eq!(key(&h, &mut f, Key::Left), Some(Wish::Settings));
    }

    #[test]
    fn what_a_press_opens() {
        let mut h = with(1);
        let press = |h: &Home, line, at| {
            key(h, &mut Focus { line, at, ..Focus::default() }, Key::Ok)
                .map(|w| if w == Wish::PressTile { open(h, Focus { line, at, ..Focus::default() }) } else { w })
                .unwrap()
        };
        assert_eq!(press(&h, Line::Craft, 0), Wish::Start(h.fleet.crafts[0].clone()));
        assert_eq!((press(&with(0), Line::Craft, 0), press(&h, Line::Craft, 1)), (Wish::Go(Place::New, 0), Wish::Go(Place::New, 0)));
        assert_eq!(press(&h, Line::Receiver, 1), Wish::Channels(Source::Analog));
        h.fleet.used[1] = true;
        assert_eq!(press(&h, Line::Receiver, 1), Wish::Start(Craft { source: Source::Analog, channel: "R5".into(), ..Craft::default() }));
        h.receiver.running = Some(h.fleet.crafts[0].clone());
        assert_eq!(press(&h, Line::Receiver, 1), Wish::Go(Place::Live, 0));
        assert!(matches!(press(&h, Line::Top, 0), Wish::Keep(f) if f.resume));
        assert_eq!(press(&h, Line::Top, 1), Wish::Settings);
        h.services.list = vec![Service { id: "airdrop".into(), ..Service::default() }];
        assert_eq!(press(&h, Line::Top, 1), Wish::Service("airdrop"));
    }

    #[test]
    fn a_drone_that_is_on() {
        let mut h = with(6);
        h.fleet.crafts.iter_mut().for_each(|c| c.radio = crate::call::name_of(&c.name));
        let a4 = b"a4\0\0\0\0\0\0\0\0";
        assert_eq!((who_is_on(&h), to_the_one_on(&h, Focus::default(), a4)), (String::new(), None));
        h.calls.nameless = true;
        assert_eq!((who_is_on(&h), to_the_one_on(&h, Focus::default(), a4)), ("Drone linked, name unknown".into(), None));
        (h.calls.nameless, h.calls.on) = (false, vec![4, 5]);
        assert_eq!((who_is_on(&h), h.is_on(&h.fleet.crafts[4]), h.is_on(&h.fleet.crafts[0])), ("On: a4, a5".into(), true, false));
        let f = to_the_one_on(&h, Focus { line: Line::Clip, at: 2, ..Focus::default() }, a4).unwrap();
        assert_eq!((f.line, f.at, f.first), (Line::Craft, 4, 1));
        assert_eq!(open(&h, f), Wish::Start(h.fleet.crafts[4].clone()));
        assert_eq!([to_the_one_on(&h, f, a4), to_the_one_on(&h, Focus { at: 5, ..f }, a4), to_the_one_on(&h, Focus::default(), b"nobody\0\0\0\0")], [None; 3]);
        let mut moved = Focus::default();
        lift(&h, &mut moved, 1);
        assert_eq!(to_the_one_on(&h, moved, a4), None);
        draw(&mut Nothing, &h, f, "", 0);
        // the list got shorter a moment ago
        h.calls.on = vec![9];
        draw(&mut Nothing, &h, Focus { at: 6, ..f }, "", 0);
        assert_eq!(who_is_on(&h), "");
    }

    #[test]
    fn a_tile_is_moved() {
        let h = with(6);
        let mut f = Focus::default();
        lift(&h, &mut f, 1);
        let g = keys(&h, f, &[Key::Right; 9]);
        assert_eq!((g.at, g.first, (0..7).map(|i| g.under(Line::Craft, i)).collect::<Vec<_>>()), (5, 2, vec![0, 2, 3, 4, 5, 1, 6]));
        assert_eq!(keys(&h, g, &[Key::Up, Key::Down, Key::Back]), Focus { at: 1, first: 1, ..Focus::default() });
        let mut down = g;
        let Some(Wish::Keep(fleet)) = key(&h, &mut down, Key::Ok) else { panic!() };
        assert_eq!((fleet.crafts.iter().map(|c| &*c.name).collect::<String>(), down.lifted, down.at), ("a0a2a3a4a5a1".into(), None, 5));
        // put down where it was: nothing to write
        assert_eq!(key(&h, &mut f, Key::Ok), None);
    }

    #[test]
    fn a_receiver_is_moved_past_a_hidden_one() {
        use Source::{Analog, Dji, Fpvos, Hdzero};
        let mut h = Home { fleet: Fleet::default().hiding(Fpvos, true), ..Home::default() };
        assert_eq!(h.receivers(), [Dji, Analog, Hdzero]);
        let mut f = Focus::default();
        lift(&h, &mut f, tile::number(Analog));
        assert_eq!((f.line, f.at, key(&h, &mut f, Key::Right)), (Line::Receiver, 1, None));
        let Some(Wish::Keep(fleet)) = key(&h, &mut f, Key::Ok) else { panic!() };
        assert_eq!(fleet.order, [Dji, Hdzero, Fpvos, Analog]);
        h.receiver.running = Some(Craft { source: Fpvos, ..Craft::default() });
        assert_eq!(h.receivers().len(), 4);
        assert_eq!((held(&h, f), held(&h, Focus { line: Line::Top, ..f })), (Some(Wish::Enter(Place::Tile, tile::number(Fpvos))), None));
        let gone = Focus { line: Line::Receiver, at: 3, ..Focus::default() };
        h.receiver.running = None;
        assert_eq!(gone.fits(&h).at, 2);
    }

    #[test]
    fn a_hidden_receiver_ends_while_another_one_is_moved() {
        let mut h = Home { fleet: Fleet::default().hiding(Source::Fpvos, true), ..Home::default() };
        h.receiver.running = Some(Craft { source: Source::Fpvos, ..Craft::default() });
        for number in [Source::Hdzero, Source::Dji].map(tile::number) {
            let mut f = Focus::default();
            lift(&h, &mut f, number);
            assert_eq!(f.fits(&h), f);
            let ended = Home { fleet: h.fleet.clone(), ..Home::default() };
            let g = f.fits(&ended);
            assert!(g.lifted.is_none() && g.at < 3);
            draw(&mut Nothing, &ended, g, "", 0);
            draw(&mut Nothing, &ended, f, "", 0); // and without that look, too
            assert_eq!((key(&ended, &mut f, Key::Ok), f.lifted), (None, None));
        }
    }

    #[test]
    fn djis_legacy_is_the_last_tile() {
        let on = Field { kind: crate::field::Kind::Switch, key: "dji_receiver".into(), value: "on".into(), ..Field::default() };
        let mut h = with(0);
        let four = Cells::new(&h, Focus::default()).count(Line::Receiver);
        h.parts.list = vec![Part { id: crate::parts::HOME.into(), fields: vec![on], ..Part::default() }];
        let (mut f, n) = (Focus { line: Line::Receiver, ..Focus::default() }, h.receivers().len());
        assert_eq!((four, Cells::new(&h, f).count(Line::Receiver)), (n, n + 1));
        f = keys(&h, f, &[Key::Right; 9]);
        let b = Cells::new(&h, f).place(Line::Receiver, f.at);
        assert!(f.at == n && b.x + b.w <= LEFT + WIDE + 1, "five end where the recordings below them do: {b:?}");
        assert_eq!((key(&h, &mut f, Key::Ok), open(&h, f), held(&h, f)), (Some(Wish::PressTile), Wish::DjiLegacy, Some(Wish::DjiLegacy)));
        // also with an aircraft, and nothing is moved behind it
        h.link = crate::home::Dji { linked: Some(true), signal: Some(3), lost: false };
        assert_eq!(open(&h, f), Wish::DjiLegacy);
        lift(&h, &mut f, tile::number(h.receivers()[n - 1]));
        assert_eq!((keys(&h, f, &[Key::Right; 3]).at, movable(&h, Line::Receiver)), (n - 1, n));
        draw(&mut Nothing, &h, f, "", 0);
    }

    #[test]
    fn who_receives_analog() {
        let part = |id: &str| Part { id: id.into(), ..Part::default() };
        let mut h = Home { parts: Parts { known: true, list: vec![part("twotoz_analog")], ..Parts::default() }, ..Home::default() };
        assert_eq!((h.engine(Source::Analog), h.engine(Source::Hdzero), h.engine(Source::Dji)), (Some("raven"), None, Some("none")));
        h.fleet.raven = true;
        h.parts.list = vec![part("analog")];
        assert_eq!(h.engine(Source::Analog), Some("analog"));
        h.parts = Parts::default();
        assert_eq!((h.engine(Source::Analog), h.engine(Source::Hdzero)), (Some("raven"), Some("open_ofdm")));
    }

    #[test]
    fn what_is_said_of_a_receiver() {
        let mut h = with(1);
        assert_eq!(receiver(&h, Source::Analog), ("Choose a channel".into(), DIM, None));
        h.fleet.used[1] = true;
        assert_eq!(receiver(&h, Source::Analog), ("Last: R5".into(), DIM, None));
        assert_eq!(receiver(&h, Source::Dji), ("DJI menus".into(), DIM, None));
        h.link = crate::home::Dji { linked: Some(true), signal: Some(3), lost: false };
        assert_eq!(receiver(&h, Source::Dji), ("Linked".into(), GOOD, Some(3)));
        h.receiver.running = Some(h.fleet.crafts[0].clone());
        (h.receiver.picture, h.receiver.signal) = (Some(false), Some(0));
        assert_eq!(receiver(&h, Source::Analog), ("R1, no video".into(), WARN, Some(0)));
        // while a receiver of ours has the radio DJI does not
        assert_eq!(receiver(&h, Source::Dji), ("DJI menus".into(), DIM, None));
    }

    #[test]
    fn how_an_icon_stands() {
        let service = Service { id: "network".into(), phase: Phase::On, tone: Tone::Bad, ..Service::default() };
        let h = Home { services: Services { list: vec![service], seen: true, there: true, ..Services::default() }, ..Home::default() };
        let s = state(&h, &TOP[1]);
        assert_eq!((s.on, &*s.word, s.color), (true, "On", BAD));
        assert_eq!((tops(&h).len(), tops(&Home::default()).len()), (3, 2));
        // the program of all of them has stopped: a fault, which is said
        let gone = Home { services: Services { list: vec![], seen: true, there: false, ..Services::default() }, ..Home::default() };
        let s = state(&gone, tops(&gone)[1]);
        assert_eq!((tops(&gone).len(), s.on, &*s.word, s.color), (3, false, "Not available", ON));
        let own = Part { id: HOME.into(), fields: vec![Field { key: ROOM.into(), value: "off".into(), ..Field::default() }], ..Part::default() };
        let mut h = Home { parts: Parts { list: vec![own], ..Parts::default() }, ..Home::default() };
        assert_eq!(tops(&h).iter().map(|t| t.icon).collect::<Vec<_>>(), [Icon::Resume, Icon::Room, Icon::Settings]);
        let press = |h: &Home| open(h, Focus { line: Line::Top, at: 1, ..Focus::default() });
        assert_eq!((state(&h, tops(&h)[1]).on, press(&h)), (false, Wish::Set(0, vec![(ROOM.into(), "on".into())])));
        h.parts.list[0].fields[0].value = "on".into();
        assert_eq!((state(&h, tops(&h)[1]).on, press(&h)), (true, Wish::Set(0, vec![(ROOM.into(), "off".into())])));
        h.room_waits = true;
        assert_eq!((state(&h, tops(&h)[1]).on, press(&h)), (false, Wish::Set(0, vec![(ROOM.into(), "off".into())])));
        h.room_why = "HDZero is running".into();
        assert_eq!(state(&h, tops(&h)[1]).word, "HDZero is running");
        let tv = Service { id: TV.into(), phase: Phase::On, tone: Tone::Warning, text: "Enter code".into(), ..Service::default() };
        let h = Home { services: Services { list: vec![tv], seen: true, there: true, ..Services::default() }, ..Home::default() };
        let s = state(&h, tops(&h)[1]);
        assert_eq!((tops(&h).len(), s.on, &*s.word, s.color), (3, true, "Enter code", WARN));
    }
}
