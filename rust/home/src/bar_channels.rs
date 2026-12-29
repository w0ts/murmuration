//! Right over the picture: all channels of the receiver in an upright panel, a band a column, with what a scan hears on them.
//! Moving in it changes nothing; OK does.

use home_ui::{Canvas, Edge, Font, Key};

use crate::bar::{Bar, Flight, ARMED};
use crate::channels::{Channel, Source};
use crate::fleet::Craft;
use crate::grid::{color, word, PAIRS_ON};
use crate::home::Wish;
use crate::kit::{self, area, Area, ACCENT, SCAN as SCANS, TEXT, WARN};
use crate::levels::{HIGH, LOW};
use crate::panel::{self, Focus, Side, DIM_OVER, FOOT, TRACK};

/// Behind the channels, as `Bar::at` counts it
const PAIR: usize = 1000;

const PAD: i32 = 18;
const GAP: i32 = 8;
const TILE_W: i32 = 208;
const TILE_H: i32 = 96;
const MORE_H: i32 = 64;
/// The receivers do not listen on what lies nearer to their picture, MHz
const NEAR: i32 = 20;

type Bands = &'static [&'static [Channel]];

fn bands(source: Source) -> Bands {
    source.about().channels
}

fn channels(f: &Flight) -> impl Iterator<Item = &'static Channel> {
    bands(f.craft.source).iter().copied().flatten()
}

/// The nth of all its channels
fn channel(f: &Flight, at: usize) -> Option<Channel> {
    channels(f).nth(at).copied()
}

/// The channel that is on
pub fn now(f: &Flight) -> usize {
    channels(f).position(|c| c.label == f.craft.channel).unwrap_or(0)
}

/// Its band, and its place there
fn cell(all: Bands, at: usize) -> Option<(usize, usize)> {
    let mut nth = at;
    for (band, channels) in all.iter().enumerate() {
        if nth < channels.len() {
            return Some((band, nth));
        }
        nth -= channels.len();
    }
    None
}

fn number(all: Bands, band: usize, nth: usize) -> usize {
    all[..band].iter().map(|b| b.len()).sum::<usize>() + nth
}

fn longest(all: Bands) -> i32 {
    all.iter().map(|b| b.len()).max().unwrap_or(0) as i32
}

/// The scan starts by itself: nobody has moved in the panel, nor holds the push that opened it
pub fn may_scan(f: &Flight, b: &Bar) -> bool {
    !b.scanned && f.can_scan && !listens(f) && !f.changes && !f.armed && b.at == now(f) && f.now >= b.held_until
}

/// A receiver that listens on the other channels beside its picture
fn listens(f: &Flight) -> bool {
    !f.levels.live.is_empty() && f.levels.live == f.engine
}

fn near(f: &Flight, c: Channel) -> bool {
    channel(f, now(f)).is_some_and(|on| on.mhz.abs_diff(c.mhz) < NEAR as u32)
}

/// Behind the channels
fn more(f: &Flight) -> Vec<usize> {
    (f.craft.source == Source::Fpvos).then_some(PAIR).into_iter().collect()
}

/// The receiver may be another one than when it was opened
pub fn follow(f: &Flight, b: &mut Bar) {
    if channel(f, b.at).is_none() && !more(f).contains(&b.at) {
        b.at = now(f);
    }
}

/// Long bands leave room for two lines at the foot, which have to be longer then
fn lines(all: Bands) -> i32 {
    if longest(all) > 6 {
        2
    } else {
        3
    }
}

/// Large enough to read at a glance; what is beside it stays picture
pub fn frame(source: Source) -> Area {
    let all = bands(source);
    let least = if lines(all) == 2 { 900 } else { 620 };
    let w = 2 * PAD + all.len() as i32 * (TILE_W + GAP) - GAP;
    let h = 2 * PAD + longest(all) * (TILE_H + GAP) + MORE_H + GAP + panel::foot_h(lines(all));
    panel::place(Side::Right, w.max(least), h, FOOT)
}

fn ago(f: &Flight) -> String {
    match (f.now - f.heard_at) / 60_000 {
        ..1 => "just now".into(),
        min @ ..60 => format!("{min} min ago"),
        _ => "over an hour ago".into(),
    }
}

/// About what is in focus
fn note(f: &Flight, at: usize) -> String {
    let Some(c) = channel(f, at) else {
        return format!("New air unit, on {PAIRS_ON}");
    };
    let is = match f.picture {
        _ if c.label != f.craft.channel => "",
        _ if f.changes => ", switching",
        Some(true) => ", current",
        Some(false) => ", no video",
        None => ", on now",
    };
    let heard = match f.levels.at(c.mhz) {
        Some((heard, dbm)) => format!(". Signal: {}, {dbm} dBm", word(heard)),
        None if listens(f) && near(f, c) => ". Too close to the current channel".into(),
        None if f.can_scan => ". Not scanned yet".into(),
        None => String::new(),
    };
    format!("{}: {} MHz{is}{heard}", c.label, c.mhz)
}

/// The name large at the left, the frequency at the right: to be read at a glance
fn draw_channel(c: &mut impl Canvas, f: &Flight, b: Area, channel: &Channel, focus: Focus) {
    const IN: i32 = 18;
    let up = area(b.x, b.y + 6, b.w, 66);
    panel::plate(c, b, 16, focus);
    if focus == Focus::No && listens(f) && f.levels.is_at(channel.mhz) {
        c.outline(b.x, b.y, b.w, b.h, Edge { radius: 16, width: 2 }, SCANS);
    }
    kit::left(c, Font::Title, up, IN, channel.label, if channel.label == f.craft.channel { ACCENT } else { TEXT });
    kit::right(c, Font::Body, up, IN, &channel.mhz.to_string(), DIM_OVER);
    if let Some((heard, dbm)) = f.levels.at(channel.mhz) {
        let (w, y) = (b.w - 2 * IN, b.y + b.h - 20);
        c.rect(b.x + IN, y, w, 12, 6, TRACK);
        c.rect(b.x + IN, y, ((dbm - LOW) * w / (HIGH - LOW)).clamp(12, w), 12, 6, color(heard, DIM_OVER));
    }
}

/// How the scan goes, and its color
fn scan(f: &Flight) -> (String, u32) {
    match () {
        () if listens(f) && !f.levels.say.is_empty() => (f.levels.say.clone(), WARN),
        () if listens(f) => ("Background scan".into(), DIM_OVER),
        () if !f.can_scan => (String::new(), DIM_OVER),
        () if f.armed => ("Paused: armed".into(), WARN),
        () if f.lost_picture => ("Paused: video lost".into(), WARN),
        () if !channels(f).any(|c| f.levels.at(c.mhz).is_some()) => ("Not scanned yet".into(), DIM_OVER),
        () => (format!("Scanned {}", ago(f)), DIM_OVER),
    }
}

fn focus(f: &Flight, b: &Bar, at: usize) -> Focus {
    match b.at == at {
        false => Focus::No,
        true if b.asks(f.now, at as i32) => Focus::Asks,
        true => Focus::Yes,
    }
}

/// The scan and Pair, below the bands
fn draw_buttons(c: &mut impl Canvas, f: &Flight, b: &Bar, all: Area) {
    let more = more(f);
    let wide = (all.w + GAP) / (more.len() as i32 + 1) - GAP;
    let place = |i: i32| area(all.x + i * (wide + GAP), all.y, wide, all.h);
    let (say, color) = scan(f);
    kit::center(c, Font::Body, place(0), &say, color);
    for (i, id) in (1..).zip(more) {
        panel::plate(c, place(i), 16, focus(f, b, id));
        kit::spot(c, place(i), 0, id, "Pair");
        kit::center(c, Font::Body, place(i), &format!("Pair on {PAIRS_ON}"), TEXT);
    }
}

pub fn draw(c: &mut impl Canvas, f: &Flight, b: &Bar, all: Area) {
    let own = bands(f.craft.source);
    let inner = all.w - 2 * PAD;
    let w = (inner + GAP) / own.len().max(1) as i32 - GAP;
    for (i, channel) in channels(f).enumerate() {
        let Some((band, nth)) = cell(own, i) else { continue };
        let place = area(all.x + PAD + band as i32 * (w + GAP), all.y + PAD + nth as i32 * (TILE_H + GAP), w, TILE_H);
        draw_channel(c, f, place, channel, focus(f, b, i));
        kit::spot(c, place, 0, i, channel.label);
    }
    let y = all.y + PAD + longest(own) * (TILE_H + GAP);
    draw_buttons(c, f, b, area(all.x + PAD, y, inner, MORE_H));
    let foot = area(all.x + PAD, y + MORE_H + GAP, inner, panel::foot_h(lines(own)));
    let keys = if b.at >= PAIR { "OK: apply. Back: close" } else { "OK: change. Back: close" };
    let about = note(f, b.at);
    let say = b.says(f).unwrap_or((&about, TEXT));
    panel::foot(c, foot, lines(own), say, keys, b.signs(f));
}

/// Below the bands, and up from there into the band that was left
fn step_below(all: Bands, more: &[usize], b: &Bar, key: Key) -> usize {
    let i = more.iter().position(|id| *id == b.at).unwrap_or(0);
    let band = b.band.min(all.len().saturating_sub(1));
    match key {
        Key::Left => more.get(i.saturating_sub(1)),
        Key::Right => more.get(i + 1),
        Key::Up => return all.get(band).map_or(b.at, |channels| number(all, band, channels.len().saturating_sub(1))),
        _ => None,
    }
    .copied()
    .unwrap_or(b.at)
}

/// In another band: the nearest one. At an edge it stays where it is
pub fn step(f: &Flight, b: &mut Bar, key: Key) {
    let (all, more) = (bands(f.craft.source), more(f));
    b.sure = None;
    let Some((band, nth)) = cell(all, b.at) else {
        b.at = step_below(all, &more, b, key);
        return;
    };
    let beside = |band: usize| number(all, band, nth.min(all[band].len().saturating_sub(1)));
    b.band = band;
    b.at = match key {
        Key::Up => number(all, band, nth.saturating_sub(1)),
        Key::Down if nth + 1 < all[band].len() => number(all, band, nth + 1),
        Key::Down => more.first().copied().unwrap_or(b.at),
        Key::Left if band > 0 => beside(band - 1),
        Key::Right if band + 1 < all.len() => beside(band + 1),
        _ => b.at,
    };
}

pub fn ok(f: &Flight, b: &mut Bar) -> Vec<Wish> {
    let to = channel(f, b.at);
    if to.is_some_and(|c| c.label == f.craft.channel) {
        return vec![];
    }
    if f.armed {
        b.say(ARMED);
        return vec![];
    }
    let (say, wish) = match to {
        Some(c) => (format!("Video switches. OK: confirm {}", c.label), Wish::Tune(Craft { channel: c.label.into(), ..f.craft.clone() })),
        None => ("Current drone may lose video. OK: confirm pairing".into(), Wish::Pair),
    };
    if f.live() && !f.changes && !b.is_sure(f.now, b.at as i32, say) {
        return vec![];
    }
    vec![wish]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bar::tests::on;
    use crate::levels::parse;

    fn walk(f: &Flight, from: usize, keys: &[Key]) -> usize {
        let mut b = Bar { at: from, ..Bar::default() };
        keys.iter().for_each(|k| step(f, &mut b, *k));
        b.at
    }

    #[test]
    fn where_the_joystick_goes() {
        let f = on(Source::Hdzero, "F2");
        assert_eq!((now(&f), channel(&f, 10).unwrap().label), (10, "F2"));
        // to the nearest one of a shorter band, and not around the ends
        assert_eq!(walk(&f, 7, &[Key::Right]), 11);
        assert_eq!(walk(&f, 0, &[Key::Left, Key::Up]), 0);
        assert_eq!(walk(&f, 11, &[Key::Down]), 11);
        let f = on(Source::Fpvos, "CH 15");
        assert_eq!(walk(&f, 3, &[Key::Down, Key::Right, Key::Right]), PAIR);
        assert_eq!(walk(&f, 3, &[Key::Down, Key::Down, Key::Up]), 3);
    }

    /// Of Analog's five bands. There is no line for a scan: it scans by itself
    #[test]
    fn between_the_bands() {
        let f = on(Source::Analog, "R5");
        let named = |label: &str| (0..PAIR).find(|i| channel(&f, *i).is_some_and(|c| c.label == label)).unwrap();
        for (from, key, to) in [
            ("R5", Key::Right, "R5"),
            ("R5", Key::Left, "F5"),
            ("R5", Key::Down, "R6"),
            ("A1", Key::Left, "A1"),
            ("A1", Key::Up, "A1"),
            ("A8", Key::Right, "B8"),
            ("A8", Key::Down, "A8"),
            ("R8", Key::Down, "R8"),
        ] {
            assert_eq!(walk(&f, named(from), &[key]), named(to), "{from}, {key:?}");
        }
    }

    #[test]
    fn where_it_lies() {
        assert_eq!(frame(Source::Analog), area(778, 34, 1108, 1012));
        for source in [Source::Analog, Source::Hdzero, Source::Fpvos] {
            let b = frame(source);
            assert!(b.y >= 34 && b.y + b.h <= FOOT && b.x > 700, "{b:?}");
        }
    }

    #[test]
    fn no_other_channel_with_one_press_while_there_is_a_picture() {
        let mut f = on(Source::Analog, "R5");
        let mut b = Bar { at: 36, ..Bar::default() };
        assert_eq!(ok(&f, &mut b), []); // it is on
        b.at = 37;
        assert_eq!((ok(&f, &mut b), &*b.note), (vec![], "Video switches. OK: confirm R6"));
        assert!(matches!(&ok(&f, &mut b)[..], [Wish::Tune(c)] if c.channel == "R6"));
        f.armed = true;
        b.at = 38;
        assert_eq!((ok(&f, &mut b), &*b.note), (vec![], ARMED));
    }

    #[test]
    fn it_listens_beside_the_picture() {
        let mut f = on(Source::Analog, "R5");
        f.levels = parse("live fpvos\n5880 -66 0\n");
        assert!(!listens(&f));
        f.levels = parse("live analog\n5880 -66 0\n");
        assert_eq!((scan(&f).0.as_str(), more(&f)), ("Background scan", vec![]));
        f.levels.say = "Paused: weak signal".into();
        assert_eq!(scan(&f), ("Paused: weak signal".into(), WARN));
        // another receiver than when it was opened
        let mut b = Bar { at: PAIR, ..Bar::default() };
        follow(&f, &mut b);
        assert_eq!(b.at, 36);
    }

    #[test]
    fn it_scans_by_itself() {
        let (mut f, b) = (on(Source::Analog, "R5"), Bar { at: 36, held_until: 750, ..Bar::default() });
        f.now = 749;
        assert!(!may_scan(&f, &b)); // the push may still be held
        f.now = 750;
        assert!(may_scan(&f, &b));
        assert!(!may_scan(&f, &Bar { at: 37, ..b.clone() })); // somebody chooses
        assert!(!may_scan(&f, &Bar { scanned: true, ..b.clone() })); // it was refused, and says why
        f.levels = parse("live analog\n5880 -66 0\n");
        assert!(!may_scan(&f, &b));
        f.levels = Default::default();
        f.armed = true;
        assert_eq!((may_scan(&f, &b), scan(&f).0.as_str()), (false, "Paused: armed"));
        (f.armed, f.lost_picture) = (false, true);
        assert_eq!(scan(&f).0, "Paused: video lost");
        f.changes = true;
        assert!(!may_scan(&f, &b));
        (f.changes, f.can_scan) = (false, false);
        assert_eq!((may_scan(&f, &b), scan(&f).0.as_str()), (false, ""));
    }

    #[test]
    fn beside_the_picture_not_every_channel_can_be_heard() {
        let mut f = on(Source::Hdzero, "R4");
        let f2 = 10; // 5760, 9 beside R4
        assert_eq!(note(&f, f2), "F2: 5760 MHz. Not scanned yet");
        f.levels = parse("live open_ofdm\n5769 -60 1\n");
        assert_eq!((note(&f, f2), note(&f, 0)), ("F2: 5760 MHz. Too close to the current channel".into(), "R1: 5658 MHz. Not scanned yet".into()));
        assert_eq!(note(&f, 3), "R4: 5769 MHz, current. Signal: in use, video, -60 dBm");
    }

    #[test]
    fn what_was_heard() {
        let mut f = on(Source::Analog, "R5");
        f.levels = parse("5658 -96 0\n5695 -95 0\n5732 -97 0\n5880 -66 0\n");
        (f.heard_at, f.now) = (1, 180_001);
        assert_eq!((note(&f, 38), scan(&f).0), ("R7: 5880 MHz. Signal: in use, -66 dBm".into(), "Scanned 3 min ago".into()));
        assert_eq!((note(&f, 36), note(&f, 34)), ("R5: 5806 MHz, current. Not scanned yet".into(), "R3: 5732 MHz. Signal: free, -97 dBm".into()));
        // what another receiver heard, on none of these channels
        f.levels = parse("5473 -90 0\n");
        assert_eq!(scan(&f).0, "Not scanned yet");
        f.changes = true;
        assert_eq!(note(&f, 36), "R5: 5806 MHz, switching. Not scanned yet");
    }
}
