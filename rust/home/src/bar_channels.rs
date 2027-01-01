//! Right over the picture: all channels of the receiver in an upright panel, a band a column, with what a scan hears on them.
//! Moving in it changes nothing; OK does.

use home_ui::{Canvas, Edge, Font, Key};

use crate::bar::{Bar, Flight, ARMED};
use crate::channel_tile::{self, words, Of, APPROX, DARK};
use crate::channels::{Channel, Source};
use crate::fleet::Craft;
use crate::grid::PAIRS_ON;
use crate::home::Wish;
use crate::kit::{self, area, Area, ACCENT, TEXT, WARN};
use crate::levels::Trail;
use crate::panel::{self, Focus, Side, DIM_OVER, FOOT};

/// Behind the channels, as `Bar::at` counts it
const PAIR: usize = 1000;

const PAD: i32 = 18;
const GAP: i32 = 8;
const TILE_W: i32 = 208;
const TILE_H: i32 = 96;
const MORE_H: i32 = 64;
/// The receivers do not listen on what lies nearer to their picture, MHz
const NEAR: i32 = 20;
/// None of them does on what lies nearer than this
const NEVER: i32 = 10;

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

/// A receiver that listens on the other channels beside its picture
fn listens(f: &Flight) -> bool {
    !f.levels.live.is_empty() && f.levels.live == f.engine
}

fn near(f: &Flight, c: Channel) -> bool {
    channel(f, now(f)).is_some_and(|on| on.mhz.abs_diff(c.mhz) < NEAR as u32)
}

/// It was on these just now
fn trail(f: &Flight) -> Trail {
    if !listens(f) {
        return Trail::default();
    }
    let shown: Vec<i32> = channels(f).map(|c| c.mhz).collect();
    f.levels.trail(&shown)
}

/// It leaves this one out, beside its picture. What it hears there is the picture itself
fn left_out(f: &Flight, c: Channel) -> bool {
    near(f, c) && (f.levels.at(c.mhz).is_none() || channel(f, now(f)).is_some_and(|on| on.mhz.abs_diff(c.mhz) < NEVER as u32))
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
    let heard = match f.levels.level(c.mhz) {
        Some((heard, level)) => format!(". Signal: {}", words(heard, level)),
        None if listens(f) && near(f, c) => ". Too close to the current channel".into(),
        None if listens(f) => ". Not scanned yet".into(),
        None => String::new(),
    };
    let limit = f.part.as_ref().and_then(|p| p.region.as_ref()).map_or("", |r| r.note(c.mhz));
    let limit = if limit.is_empty() { String::new() } else { format!(". {limit}") };
    format!("{}: {} MHz{is}{limit}{heard}", c.label, c.mhz)
}

fn draw_channel(c: &mut impl Canvas, f: &Flight, b: Area, channel: &Channel, focus: Focus, trail: &Trail) {
    let is_heard = listens(f) && f.levels.is_at(channel.mhz);
    let ground = match focus {
        Focus::No | Focus::Yes if is_heard => Focus::Listens,
        Focus::No if !left_out(f, *channel) => trail.step(channel.mhz).map_or(Focus::No, Focus::Passed),
        _ => focus,
    };
    panel::plate(c, b, 16, ground);
    // the joystick is there, too: its border, on the scan's ground
    if focus == Focus::Yes && is_heard {
        c.outline(b.x, b.y, b.w, b.h, Edge { radius: 16, width: 4 }, ACCENT);
    }
    // beside a picture nobody listens long enough to say which one is the quietest
    let of = Of { is_now: channel.label == f.craft.channel, is_quietest: false };
    channel_tile::draw(c, b, channel, of, ground, f.levels.level(channel.mhz));
}

/// How the scan goes, and its color
fn scan(f: &Flight) -> (String, u32) {
    match () {
        () if !f.levels.say.is_empty() && (listens(f) || f.levels.live.is_empty()) => (f.levels.say.clone(), WARN),
        () if listens(f) => ("Scanning".into(), DIM_OVER),
        () if f.engine == Source::Fpvos.about().id => ("No scan".into(), DIM_OVER),
        () if f.heard_at == 0 || !channels(f).any(|c| !near(f, *c) && f.levels.at(c.mhz).is_some()) => {
            (if f.craft.source == Source::Analog { NO_LEVELS.into() } else { String::new() }, DIM_OVER)
        }
        () => (format!("Scanned {}", ago(f)), DIM_OVER),
    }
}

/// Analog does not scan beside its picture
const NO_LEVELS: &str = "Levels not available";

fn focus(f: &Flight, b: &Bar, at: usize) -> Focus {
    match b.at == at {
        false => Focus::No,
        true if b.asks(f.now, at as i32) => Focus::Asks,
        true => Focus::Yes,
    }
}

/// Below the lines under the tiles, as below the numbers on them: small letters are lost in noise. `b`: the letters' room
fn dark(c: &mut impl Canvas, b: Area) {
    c.rect(b.x - 8, b.y - 2, b.w + 16, b.h + 4, 8, DARK);
}

/// The scan and Pair, below the bands
fn draw_buttons(c: &mut impl Canvas, f: &Flight, b: &Bar, all: Area) {
    let more = more(f);
    let wide = (all.w + GAP) / (more.len() as i32 + 1) - GAP;
    let place = |i: i32| area(all.x + i * (wide + GAP), all.y, wide, all.h);
    let (mut say, color) = scan(f);
    if channels(f).any(|c| f.levels.at(c.mhz).is_some()) {
        say = if say.is_empty() { APPROX.into() } else { format!("{say}. {APPROX}") };
    }
    if !say.is_empty() {
        let (b, w) = (place(0), c.text_width(Font::Body, &say).min(wide - 16));
        dark(c, area(b.x + (b.w - w) / 2, b.y + 10, w, b.h - 20));
    }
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
    let trail = trail(f);
    for (i, channel) in channels(f).enumerate() {
        let Some((band, nth)) = cell(own, i) else { continue };
        let place = area(all.x + PAD + band as i32 * (w + GAP), all.y + PAD + nth as i32 * (TILE_H + GAP), w, TILE_H);
        draw_channel(c, f, place, channel, focus(f, b, i), &trail);
        kit::spot(c, place, 0, i, channel.label);
    }
    let y = all.y + PAD + longest(own) * (TILE_H + GAP);
    draw_buttons(c, f, b, area(all.x + PAD, y, inner, MORE_H));
    let foot = area(all.x + PAD, y + MORE_H + GAP, inner, panel::foot_h(lines(own)));
    let keys = if b.at >= PAIR { "OK: apply. Back: close" } else { "OK: change. Back: close" };
    let about = note(f, b.at);
    let say = b.says(f).unwrap_or((&about, TEXT));
    dark(c, foot);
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
    use crate::panel::{head, LIT_OVER, OUTLINE, SCANNED_FOOT, TILE_OVER, TRAIL};
    use crate::testing::Shapes;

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

    #[test]
    fn what_the_region_leaves_of_a_channel() {
        use crate::parts::{tests::part, Part};
        let region = Some(crate::region::tests::here("DE", None));
        let f = Flight { part: Some(Part { region, ..part("fpvos", vec![]) }), ..on(Source::Fpvos, "CH 15") };
        assert_eq!((&*note(&f, 0), &*note(&f, 3)), ("CH 23: 5740 MHz. Region limit: 20 MHz wide", "CH 15: 5839 MHz, current"));
    }

    /// Of Analog's five bands. There is no line for a scan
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
        f.levels = parse("");
        assert_eq!(scan(&f).0, NO_LEVELS);
        // from the first moment on
        f.levels = parse("live analog\nnow 5865\n5806 -66 1\n");
        assert_eq!((scan(&f).0.as_str(), more(&f)), ("Scanning", vec![]));
        f.levels = parse("live analog\nnow 5865\n5806 -66 1\n5845 -90 0\n");
        assert_eq!((scan(&f).0.as_str(), more(&f)), ("Scanning", vec![]));
        // home for a moment, between two turns
        f.levels = parse("live analog\n5806 -66 1\n5845 -90 0\n");
        assert_eq!(scan(&f).0, "Scanning");
        f.levels.say = "Paused: weak signal".into();
        assert_eq!(scan(&f), ("Paused: weak signal".into(), WARN));
        // fpvOS has none, whatever another receiver heard before; short enough beside "Pair"
        let mut other = on(Source::Fpvos, "R1");
        (other.engine, other.heard_at) = (Source::Fpvos.about().id, 1);
        assert_eq!(scan(&other).0, "No scan");
        // it cannot, and says why
        f.levels = parse("say No scan: Antennas not on All four\n5806 -50 1\n");
        assert_eq!((scan(&f), listens(&f)), (("No scan: Antennas not on All four".into(), WARN), false));
        // another receiver than when it was opened
        let mut b = Bar { at: PAIR, ..Bar::default() };
        follow(&f, &mut b);
        assert_eq!(b.at, 36);
    }

    /// A border says where the joystick is, and nothing else
    #[test]
    fn where_it_listens_only_the_ground_is_lit() {
        for (source, on_now, heard, other) in
            [(Source::Analog, "R5", "F2", "A1"), (Source::Hdzero, "R1", "R7", "R3"), (Source::Fpvos, "CH 15", "CH 23", "CH 24")]
        {
            let mut f = on(source, on_now);
            let of = |label: &str| channels(&f).position(|c| c.label == label);
            let (cursor, at) = (now(&f), of(heard).unwrap());
            let mhz = channel(&f, at).unwrap().mhz;
            f.levels = parse(&format!("live {}\nnow {mhz}\n", source.about().id));
            let drawn = |at: usize| {
                let mut c = Shapes::default();
                draw(&mut c, &f, &Bar { at, ..Bar::default() }, frame(source));
                c
            };
            let c = drawn(cursor);
            assert_eq!(c.of(c.spot_of(heard)), (Some(SCANNED_FOOT), vec![]), "{source:?}: scanned");
            assert_eq!(c.of(c.spot_of(other)), (Some(TILE_OVER), vec![(1, OUTLINE)]), "{source:?}: another one");
            assert_eq!(c.of(c.spot_of(on_now)), (Some(LIT_OVER), vec![(4, ACCENT)]), "{source:?}: the joystick");
            assert_eq!(c.thick(), 1, "{source:?}");
            // the joystick is where it listens: its border, on the scan's ground
            let c = drawn(at);
            assert_eq!((c.of(c.spot_of(heard)), c.thick()), ((Some(SCANNED_FOOT), vec![(4, ACCENT)]), 1), "{source:?}");
        }
    }

    /// Over noise, at any transparency
    #[test]
    fn the_lines_below_the_tiles_have_a_dark_ground() {
        for (source, channel) in [(Source::Analog, "R5"), (Source::Hdzero, "R1"), (Source::Fpvos, "CH 15")] {
            let mut f = on(source, channel);
            let all = frame(source);
            let grounds = |f: &Flight| {
                let mut c = Shapes::default();
                draw(&mut c, f, &Bar { at: now(f), ..Bar::default() }, all);
                let below = all.y + PAD + longest(bands(source)) * (TILE_H + GAP);
                c.grounds.into_iter().filter(|(b, color)| *color == DARK && b.y >= below).map(|(b, _)| b).collect::<Vec<_>>()
            };
            // no word of a scan: no ground for it. Analog and fpvOS always have one
            assert_eq!(grounds(&f).len(), if source == Source::Hdzero { 1 } else { 2 }, "{source:?}");
            f.levels = parse(&format!("live {}\nsay No scan: Antennas not on All four\n5658 -90 0\n5740 -90 0\n", source.about().id));
            let both = grounds(&f);
            assert_eq!(both.len(), 2, "{source:?}");
            assert!(both[0].y + both[0].h <= both[1].y, "{source:?}: {both:?}");
            assert!(both.iter().all(|b| b.x > all.x && b.x + b.w < all.x + all.w && b.y + b.h < all.y + all.h), "{source:?}: {both:?}");
        }
    }

    /// Home looks less often than it moves on: the end of its way is lit, too, and fades
    #[test]
    fn where_it_has_just_been() {
        let mut f = on(Source::Analog, "R5");
        let at = |mhz: i32| parse(&format!("live analog\nnow {mhz}\n"));
        f.levels = at(5752).after(&at(5785)); // A5 to B2
        let mut c = Shapes::default();
        draw(&mut c, &f, &Bar { at: now(&f), ..Bar::default() }, frame(Source::Analog));
        let grounds = |labels: &[&str]| labels.iter().map(|l| c.of(c.spot_of(l)).0.unwrap()).collect::<Vec<_>>();
        let heads = ["B1", "R3", "A8", "A7"].map(|l| c.of(head(c.spot_of(l))).0.unwrap());
        assert_eq!(heads, [0, 0, 1, 2].map(|ago| TRAIL[ago][0])); // R3 is B1
        assert_eq!(grounds(&["A6", "A5"]), [TILE_OVER, TILE_OVER]);
        assert_eq!(grounds(&["B2", "A4", "B3", "F1"]), [SCANNED_FOOT, TILE_OVER, TILE_OVER, TILE_OVER]);
        // A3 is near the picture and was listened to all the same; A4 is the picture's own signal
        f.levels = parse("live analog\nnow 5785\n5806 -50 1\n5825 -90 0\n").after(&at(5825));
        let mut c = Shapes::default();
        draw(&mut c, &f, &Bar { at: now(&f), ..Bar::default() }, frame(Source::Analog));
        assert_eq!((c.of(c.spot_of("A4")).0, c.of(head(c.spot_of("A3"))).0), (Some(TILE_OVER), Some(TRAIL[1][0])));
    }

    /// Without the scan beside the picture none starts in the panel. It says that there are no levels, not that a scan waits
    #[test]
    fn it_never_says_that_a_scan_waits() {
        let mut f = on(Source::Analog, "R5");
        for (armed, picture) in [(false, Some(false)), (true, Some(false)), (true, Some(true)), (false, None)] {
            (f.armed, f.picture) = (armed, picture);
            assert_eq!(scan(&f), (NO_LEVELS.into(), DIM_OVER));
        }
        // of the others it says nothing
        assert_eq!(scan(&on(Source::Hdzero, "R4")).0, "");
    }

    #[test]
    fn beside_the_picture_not_every_channel_can_be_heard() {
        let mut f = on(Source::Hdzero, "R4");
        let f2 = 10; // 5760, 9 beside R4
        assert_eq!(note(&f, f2), "F2: 5760 MHz");
        f.levels = parse("live open_ofdm\n5769 -60 1\n");
        assert_eq!((note(&f, f2), note(&f, 0)), ("F2: 5760 MHz. Too close to the current channel".into(), "R1: 5658 MHz. Not scanned yet".into()));
        assert_eq!(note(&f, 3), "R4: 5769 MHz, current. Signal: in use, video, -60 dBm");
    }

    #[test]
    fn what_was_heard() {
        let mut f = on(Source::Analog, "R5");
        f.levels = parse("5658 -96 0\n5695 -95 0\n5732 -97 0\n5880 -66 0\nby analog 1\n");
        (f.heard_at, f.now) = (f.levels.heard, 180_001);
        assert_eq!((note(&f, 38), scan(&f).0), ("R7: 5880 MHz. Signal: in use, -66 dBm".into(), "Scanned 3 min ago".into()));
        assert_eq!((note(&f, 36), note(&f, 34)), ("R5: 5806 MHz, current".into(), "R3: 5732 MHz. Signal: free, -97 dBm".into()));
        // nobody knows when, or it is only the picture's own
        f.heard_at = 0;
        assert_eq!(scan(&f).0, NO_LEVELS);
        f.heard_at = 1;
        f.levels = parse("5806 -50 1\nby analog 1\n");
        assert_eq!(scan(&f).0, NO_LEVELS);
        // on none of these channels
        f.levels = parse("5473 -90 0\nby analog 1\n");
        assert_eq!(scan(&f).0, NO_LEVELS);
        f.changes = true;
        assert_eq!(note(&f, 36), "R5: 5806 MHz, switching");
    }
}
