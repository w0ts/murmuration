//! Down over the picture: what a pilot changes in flight or on the bench, of the receiver that runs. The rest is behind
//! More: the receiver's page of Settings.

use std::borrow::Cow;
use std::io;

use crate::advanced;
use crate::bar::{Bar, Flight, Row, ARMED, NOT_SAVED};
use crate::channels::Source;
use crate::field::{Field, Kind};
use crate::fpvos::held::Choice;
use crate::fpvos::power;
use crate::home::Wish;
use crate::look::{self, Look};
use crate::on_now;
use crate::own_set::{self, What};
use crate::panel::Tile;
use crate::parts::Part;
use crate::tones::{self, Tones};

/// Another air unit, or another value, since it was seen
const CHANGED: &str = "Changed meanwhile";

const MORE: i32 = 1;
const CAMERA: i32 = 2;
const RESET: i32 = 3;
const ADVANCED: i32 = 4;
const FILTER: i32 = 10;
const TONE: i32 = 50;
const LOOK: i32 = 100;
const SET: i32 = 200;

struct Setting {
    part: &'static str,
    key: &'static str,
    label: &'static str,
    /// The picture starts again, or the aircraft's transmitter changes: only with OK, and never while armed
    cuts: bool,
}

const fn at_once(part: &'static str, key: &'static str, label: &'static str) -> Setting {
    Setting { part, key, label, cuts: false }
}

const fn cuts(part: &'static str, key: &'static str, label: &'static str) -> Setting {
    Setting { part, key, label, cuts: true }
}

const SETTINGS: [Setting; 10] = [
    cuts("analog", "picture_shape", "Aspect ratio"),
    at_once("analog", "weak_picture", "Weak signal filter"),
    cuts("analog", "antennas", "Antennas"),
    cuts("analog", "bandwidth", "Bandwidth"),
    cuts("fpvos", "max_bandwidth", "Max bandwidth"),
    cuts("fpvos", "air_power", "VTX power"),
    cuts("fpvos", "low_power", "Disarmed power"),
    at_once("open_ofdm", "look", "Image preset"),
    at_once("open_ofdm", "osd", "FC OSD"),
    at_once("open_ofdm", "aspect", "Aspect ratio"),
];

/// Shorter than in the receivers' own lists, for a tile: none may be cut off (test/bars.sh)
fn brief(f: &Field) -> Cow<'_, str> {
    match &*f.value {
        v if f.key == "low_power" => if v == "on" { "Low power" } else { "Full power" }.into(),
        "16:9 Fullscreen" => "16:9".into(),
        "Native (1:1)" => "1:1".into(),
        "Camera aspect ratio" => "Camera".into(),
        "Two combined" => "Best two".into(),
        "Up to 100 mW" => "100 mW max".into(),
        "Up to 200 mW" => "200 mW max".into(),
        "Up to 500 mW" => "500 mW max".into(),
        _ => f.say(),
    }
}

fn shown_look(b: &Bar, field: &Field) -> Look {
    Look::preset(&field.value).unwrap_or(b.own)
}

fn look_tiles(b: &Bar, field: &Field) -> Vec<Tile> {
    let l = shown_look(b, field);
    let one = |(i, k): (usize, &look::Kind)| Tile {
        id: LOOK + i as i32,
        label: k.label.into(),
        value: l.say(i),
        part: Some(l.part(i)),
        steps: true,
        ..Tile::default()
    };
    look::KINDS.iter().enumerate().map(one).collect()
}

/// Whose settings a tile shows and changes. `None`: it is no setting
pub fn whose<'f>(f: &'f Flight, id: i32) -> Option<&'f str> {
    let part = f.part.as_ref()?;
    let what = match id {
        MORE => return None,
        CAMERA..LOOK => Some(What::Picture),
        _ => setting(id).and_then(|s| [What::Bandwidth, What::Picture].into_iter().find(|w| own_set::keys(f.craft.source, *w).contains(&s.key))),
    };
    Source::from_id(&part.id).is_some().then(|| on_now::whose(f.on.as_ref(), what))
}

/// Analog's picture as the camera in use needs it, or the drone that is on
fn tone_tiles(b: &Bar) -> Vec<Tile> {
    let one = |(id, (label, v)): (i32, (&&str, i32))| Tile {
        id,
        label: (*label).into(),
        value: if v == 0 { "0".into() } else { format!("{v:+}") },
        part: Some((v + tones::MOST) * 100 / (2 * tones::MOST)),
        steps: true,
        ..Tile::default()
    };
    let (camera, is_drones) = (b.tones.camera + 1, b.tones.own.is_some());
    let mut tiles: Vec<Tile> = (TONE..).zip(tones::LABELS.iter().zip(b.tones.now())).map(one).collect();
    tiles.push(Tile { id: RESET, label: "Reset".into(), value: if is_drones { "Image".into() } else { format!("Camera {camera}") }, ..Tile::default() });
    if is_drones {
        return tiles;
    }
    tiles.push(Tile { id: CAMERA, label: "Camera".into(), value: camera.to_string(), steps: true, ..Tile::default() });
    tiles
}

/// What the keys do on the tile in focus
fn keys(b: &Bar, tiles: &[Tile]) -> &'static str {
    match tiles.get(b.at).or(tiles.first()).map(|t| t.id) {
        _ if b.waits.is_some() => "OK: apply. Left, Right: cancel",
        Some(MORE) => "OK: open. Back: close",
        Some(RESET) => "OK: reset brightness, contrast, colour. Back: close",
        Some(ADVANCED) => "OK: open. Back: close",
        Some(FILTER..TONE) => "Left, Right: choose. Up, Down: change. Back: all settings",
        _ => "Left, Right: choose. Up, Down: change. Back: close",
    }
}

/// Behind "Advanced", in place of all others
fn filter_tiles(p: &Part) -> Vec<Tile> {
    let one = |(i, f): (usize, Field)| Tile {
        id: FILTER + i as i32,
        label: f.label.to_string(),
        value: f.say().into(),
        part: (f.kind == Kind::Number).then(|| f.value.parse().map_or(0, |v: i32| v * 100 / f.max.max(1))),
        steps: true,
        ..Tile::default()
    };
    advanced::all(p).into_iter().map(one).collect()
}

/// Back from them, to the tile that opened them
pub fn leave_advanced(f: &Flight, b: &mut Bar) {
    b.advanced = false;
    b.note.clear();
    (b.at, b.first) = (row(f, b).tiles.iter().position(|t| t.id == ADVANCED).unwrap_or(0), 0);
}

pub fn row(f: &Flight, b: &Bar) -> Row {
    let mut tiles = f.part.as_ref().filter(|_| b.advanced).map_or(vec![], filter_tiles);
    if !tiles.is_empty() {
        let keys = keys(b, &tiles);
        return Row { tiles, keys };
    }
    if let Some(p) = &f.part {
        for (id, s) in (SET..).zip(&SETTINGS).filter(|(_, s)| s.part == p.id) {
            let Some(field) = p.field(s.key) else { continue };
            let shown = if b.waits == Some(id) { Field { value: b.value.clone(), ..field.clone() } } else { field.clone() };
            tiles.push(Tile { id, label: s.label.into(), value: brief(&shown).into(), steps: shown.turns(), ..Tile::default() });
            match s.key {
                "look" => tiles.extend(look_tiles(b, field)),
                "picture_shape" => tiles.extend(tone_tiles(b)),
                _ => {}
            }
        }
        if !advanced::all(p).is_empty() {
            tiles.push(Tile { id: ADVANCED, label: advanced::NAME.into(), value: "Filters".into(), ..Tile::default() });
        }
        tiles.push(Tile { id: MORE, label: "More".into(), value: "Settings".into(), ..Tile::default() });
    }
    let keys = keys(b, &tiles);
    Row { tiles, keys }
}

fn look_step(f: &Flight, b: &mut Bar, which: usize, by: i32) -> Vec<Wish> {
    let Some(field) = f.part.as_ref().and_then(|p| p.field("look")) else { return vec![] };
    let shown = shown_look(b, field);
    let next = shown.step(which, by);
    if next == shown {
        return vec![]; // its end
    }
    b.own = next;
    if next.store(&b.recorder.root).is_err() {
        b.say(NOT_SAVED);
        return vec![];
    }
    if field.value == look::OWN {
        vec![]
    } else {
        vec![Wish::Adjust("look".into(), look::OWN.into())]
    }
}

fn tone_change(b: &mut Bar, next: Tones) {
    if next == b.tones {
        return; // its end
    }
    b.tones = next;
    // while somebody else is writing it waits, and the app stores it again (web_slides.rs)
    if b.tones.store(&b.recorder.root).is_err_and(|why| why.kind() != io::ErrorKind::WouldBlock) {
        b.say(NOT_SAVED);
    }
}

/// Not at once: a picture must not go because the joystick was touched
fn ask(f: &Flight, b: &mut Bar, id: i32, field: &Field, up: bool) {
    let shown = if b.waits == Some(id) { Field { value: b.value.clone(), ..field.clone() } } else { field.clone() };
    let Some(next) = shown.next(up) else { return };
    let is_first = b.waits != Some(id);
    b.waits = (next != field.value).then_some(id);
    b.value = next;
    let chosen = f.part.as_ref().and_then(|p| p.held.choice(power::what(&field.key)?, &b.value));
    b.over = match (&b.over, chosen) {
        // it stays what was seen when the value was first changed
        (Some(was), Some(now)) if !is_first => Some(Choice { wanted: now.wanted, ..was.clone() }),
        (_, now) => now,
    };
    if b.waits.is_some() {
        let what = if f.craft.source == Source::Fpvos { "Changes the air unit setting. OK: apply" } else { "Video restarts. OK: apply" };
        let drone = whose(f, id).filter(|name| *name != on_now::ALL_DRONES);
        b.say(drone.map_or_else(|| what.into(), |name| format!("{name}: {}{}", what[..1].to_lowercase(), &what[1..])));
    }
}

fn setting(id: i32) -> Option<&'static Setting> {
    SETTINGS.get(usize::try_from(id - SET).ok()?)
}

/// Amounts, which have two ends. A picture that starts again is asked for with one push
pub fn goes_on(f: &Flight, t: &Tile) -> bool {
    let field = setting(t.id).and_then(|s| f.part.as_ref()?.field(s.key));
    (TONE..SET).contains(&t.id) || (FILTER..TONE).contains(&t.id) && t.part.is_some() || field.is_some_and(|f| f.kind == Kind::Number)
}

pub fn step(f: &Flight, b: &mut Bar, t: &Tile, up: bool) -> Vec<Wish> {
    let by = if up { 1 } else { -1 };
    let nth = |from: i32| (t.id - from) as usize;
    match t.id {
        CAMERA => tone_change(b, b.tones.turn(up)),
        FILTER..TONE => {
            let next = f.part.as_ref().map_or(vec![], |p| advanced::step(p, nth(FILTER), up));
            return next.into_iter().map(|(key, value)| Wish::Adjust(key, value)).collect();
        }
        LOOK..SET => return look_step(f, b, nth(LOOK), by),
        TONE..LOOK => tone_change(b, b.tones.step(nth(TONE), by)),
        _ => {
            let Some((s, field)) = setting(t.id).and_then(|s| Some((s, f.part.as_ref()?.field(s.key)?))) else { return vec![] };
            if s.cuts && f.armed {
                b.say(ARMED);
            } else if s.cuts {
                ask(f, b, t.id, field, up);
            } else {
                return field.next(up).map(|v| Wish::Adjust(field.key.clone(), v)).into_iter().collect();
            }
        }
    }
    vec![]
}

pub fn ok(f: &Flight, b: &mut Bar, t: &Tile) -> Vec<Wish> {
    if t.id == MORE {
        return vec![Wish::More];
    }
    if t.id == ADVANCED {
        (b.advanced, b.at, b.first) = (true, 0, 0);
        return vec![];
    }
    if t.id == RESET {
        tone_change(b, b.tones.reset());
        return vec![];
    }
    let Some(s) = setting(t.id).filter(|_| b.waits == Some(t.id)) else { return vec![] };
    b.waits = None;
    if f.armed {
        b.say(ARMED);
        return vec![];
    }
    let over = b.over.take().filter(|_| power::what(s.key).is_some());
    if over.is_some_and(|was| f.part.as_ref().is_none_or(|p| !p.held.still(&was))) {
        b.say(CHANGED);
        return vec![];
    }
    vec![Wish::Adjust(s.key.into(), b.value.clone())]
}

#[cfg(test)]
mod tests {
    use home_ui::Key;

    use super::*;
    use crate::bar::tests::on;
    use crate::field::tests::choice;
    use crate::fpvos::held::What;
    use crate::fpvos::power::{tests::linked, Shown};
    use crate::testing::Folder;

    fn with(source: Source, channel: &str, fields: Vec<Field>) -> Flight<'static> {
        let id = source.about().id.into();
        Flight { part: Some(Part { id, fields, ..Part::default() }), ..on(source, channel) }
    }

    /// The same name as on its page in Settings
    #[test]
    fn one_name_for_one_setting() {
        for s in SETTINGS.iter().filter(|s| ["analog", "open_ofdm", "fpvos"].contains(&s.part) && s.key != "low_power") {
            let f = Field { key: s.key.into(), label: s.label.into(), ..Field::default() };
            assert_eq!(crate::settings::name_of(s.part, &f), s.label, "{}", s.key);
        }
    }

    fn at<'t>(r: &'t Row, label: &str) -> &'t Tile {
        r.tiles.iter().find(|t| t.label == label).unwrap()
    }

    #[test]
    fn what_cuts_the_picture_waits_for_ok() {
        let mut f = with(Source::Analog, "R5", vec![choice("antennas", "Two combined", &["Two combined", "Left"])]);
        let mut b = Bar::default();
        let t = at(&row(&f, &b), "Antennas").clone();
        assert_eq!(t.value, "Best two");
        assert_eq!((step(&f, &mut b, &t, true), b.waits, &*b.value), (vec![], Some(t.id), "Left"));
        assert_eq!((&*at(&row(&f, &b), "Antennas").value, row(&f, &b).keys), ("Left", "OK: apply. Left, Right: cancel"));
        // back to what it is: nothing waits
        step(&f, &mut b, &t, true);
        assert_eq!((b.waits, ok(&f, &mut b, &t)), (None, vec![]));
        step(&f, &mut b, &t, true);
        f.armed = true;
        assert_eq!((ok(&f, &mut b, &t), &*b.note, b.waits), (vec![], ARMED, None));
        assert_eq!((step(&f, &mut b, &t, true), b.waits), (vec![], None));
        f.armed = false;
        step(&f, &mut b, &t, true);
        assert_eq!(ok(&f, &mut b, &t), [Wish::Adjust("antennas".into(), "Left".into())]);
    }

    /// fpvOS's session has them. OK is for what was seen: not for another air unit, nor for more power than that over another value
    #[test]
    fn the_air_units_power_over_what_was_seen() {
        let on = |address: &str, mw: u32| {
            let mut f = with(Source::Fpvos, "CH 15", vec![]);
            let p = f.part.as_mut().unwrap();
            let held = linked(address, mw, 20);
            p.fields = [What::Width, What::Power].map(|w| held.field(w)).to_vec();
            p.holds(held);
            f
        };
        let apply = |up: bool, then: &Flight| {
            let (f, mut b) = (on("0a1b2c3d", 101), Bar::default());
            let t = at(&row(&f, &b), "VTX power").clone();
            assert_eq!((&*t.value, step(&f, &mut b, &t, up)), ("100 mW max", vec![]));
            (ok(then, &mut b, &t), b.note)
        };
        let adjust = |value: &str| vec![Wish::Adjust("air_power".into(), value.into())];
        let none = (vec![], CHANGED.to_owned());
        assert_eq!(apply(true, &on("0a1b2c3d", 101)).0, adjust("Up to 200 mW"));
        assert_eq!((apply(true, &on("0a1b2c3d", 25)), apply(true, &on("0a1b2c3e", 101))), (none.clone(), none.clone()));
        assert_eq!((apply(false, &on("0a1b2c3d", 501)).0, apply(false, &on("0a1b2c3e", 501))), (adjust("25 mW"), none));
        // without a session the tile says so, and has nothing to change
        let mut f = on("0a1b2c3d", 101);
        f.part.as_mut().unwrap().holds(Shown::default());
        let t = at(&row(&f, &Bar::default()), "VTX power").clone();
        assert_eq!((&*t.value, t.steps), ("fpvOS off", false));
    }

    #[test]
    fn the_picture_of_a_camera() {
        let d = Folder::new("bar-tones");
        std::fs::create_dir_all(d.path("data/analog")).unwrap();
        let f = with(Source::Analog, "R5", vec![choice("picture_shape", "4:3", &["4:3", "16:9 Fullscreen"])]);
        let mut b = Bar::default();
        b.recorder.root = d.path("");
        for (label, up) in [("Brightness", true), ("Camera", true), ("Colour", false)] {
            let t = at(&row(&f, &b), label).clone();
            assert_eq!((step(&f, &mut b, &t, up), &*b.note), (vec![], ""));
        }
        assert_eq!(Tones::load(&d.path("")), Tones { camera: 1, sets: [[1, 0, 0], [0, 0, -1], [0; 3], [0; 3]], ..Tones::default() });
        let t = at(&row(&f, &b), "Reset").clone();
        assert_eq!((&*t.value, ok(&f, &mut b, &t), b.tones.sets[1]), ("Camera 2", vec![], [0; 3]));
    }

    /// The panel says for whom, and the drone's picture goes into no camera preset
    #[test]
    fn whose_they_are() {
        let d = Folder::new("bar-whose");
        std::fs::create_dir_all(d.path("data/analog")).unwrap();
        let fields = vec![choice("bandwidth", "10 MHz", &["10 MHz", "20 MHz"]), choice("picture_shape", "4:3", &["4:3", "16:9 Fullscreen"])];
        let mut f = with(Source::Analog, "R5", fields);
        let mut b = Bar::default();
        b.recorder.root = d.path("");
        let id = |f: &Flight, b: &Bar, label: &str| at(&row(f, b), label).id;
        let said = |f: &Flight, b: &Bar| ["Bandwidth", "Brightness", "Aspect ratio"].map(|l| whose(f, id(f, b, l)).unwrap().to_owned());
        assert_eq!(said(&f, &b), ["All drones"; 3]);
        f.on = Some(on_now::On { at: 0, name: "Kestrel 5".into(), has: [false, true, false], waits: false });
        b.tones.own = Some([0; 3]);
        assert_eq!(said(&f, &b), ["All drones", "Kestrel 5", "All drones"]);
        assert!(!row(&f, &b).tiles.iter().any(|t| t.label == "Camera"));
        let t = at(&row(&f, &b), "Brightness").clone();
        step(&f, &mut b, &t, true);
        assert_eq!((b.tones.now(), b.tones.sets, Tones::load(&d.path(""))), ([1, 0, 0], [[0; 3]; 4], Tones::default()));
        let t = at(&row(&f, &b), "Reset").clone();
        ok(&f, &mut b, &t);
        assert_eq!((&*t.value, b.tones.own), ("Image", Some([0; 3])));
        // what starts the receiver anew says so for the drone
        f.on.as_mut().unwrap().has[0] = true;
        let t = at(&row(&f, &b), "Bandwidth").clone();
        step(&f, &mut b, &t, true);
        assert_eq!(b.note, "Kestrel 5: video restarts. OK: apply");
    }

    /// Every tile of the real Analog, with all switches on: the foot names the drone only where the value is kept with it
    #[test]
    fn the_foot_of_each_tile() {
        let h = crate::list::reach_test::installed();
        let part = h.parts.list.into_iter().find(|p| p.id == "analog");
        let mut f = Flight { part, ..on(Source::Analog, "R5") };
        f.on = Some(on_now::On { at: 0, name: "Kestrel 5".into(), has: [true; 3], waits: false });
        let mut b = Bar::default();
        b.tones.own = Some([0; 3]);
        let feet = |f: &Flight, b: &Bar, of: &str| -> Vec<String> {
            row(f, b).tiles.iter().filter(|t| whose(f, t.id) == Some(of)).map(|t| t.label.to_string()).collect()
        };
        assert_eq!(feet(&f, &b, "Kestrel 5"), ["Brightness", "Contrast", "Colour", "Reset", "Bandwidth", "Advanced"]);
        assert_eq!(feet(&f, &b, "All drones"), ["Aspect ratio", "Weak signal filter", "Antennas"]);
        b.advanced = true;
        assert_eq!((feet(&f, &b, "Kestrel 5").len(), feet(&f, &b, "All drones").len()), (row(&f, &b).tiles.len(), 0), "the filters are its own");
    }

    /// Behind one tile, each once, and Back leads out of them before it closes the panel
    #[test]
    fn the_filters_behind_advanced() {
        const FILTERS: [&str; 4] = ["Noise reduction", "Sharpness", "Grain filter", "Cross-colour filter"];
        let mut fields = advanced::tests::fields();
        fields.push(choice("picture_shape", "4:3", &["4:3"]));
        let mut f = with(Source::Analog, "R5", fields);
        let mut b = Bar { kind: crate::bar::Kind::Settings, ..Bar::default() };
        let labels = |r: &Row| r.tiles.iter().map(|t| t.label.clone()).collect::<Vec<_>>();
        let all = labels(&row(&f, &b));
        assert_eq!(all[all.len() - 2..], ["Advanced", "More"]);
        assert!(!all.iter().any(|l| FILTERS.contains(&&**l)));
        b.at = all.len() - 2;
        let t = at(&row(&f, &b), "Advanced").clone();
        assert_eq!((ok(&f, &mut b, &t), b.advanced, b.at), (vec![], true, 0));
        let r = row(&f, &b);
        assert_eq!((labels(&r), r.keys), (FILTERS.map(String::from).to_vec(), "Left, Right: choose. Up, Down: change. Back: all settings"));
        // at once, armed too
        f.armed = true;
        let adjust = |key: &str, value: &str| Wish::Adjust(key.into(), value.into());
        assert_eq!(step(&f, &mut b, at(&r, FILTERS[0]), true), [adjust("noise_level", "High"), adjust("temporal_filter", "on")]);
        assert_eq!(step(&f, &mut b, at(&r, FILTERS[1]), false), [adjust("sharpness", "1")]);
        assert_eq!(step(&f, &mut b, at(&r, FILTERS[3]), true), [adjust("cross_colour", "on")]);
        assert_eq!(FILTERS.map(|l| goes_on(&f, at(&r, l))), [false, true, false, false]);
        crate::bar::key(&f, &mut b, 9, Key::Back);
        assert_eq!((b.advanced, b.at), (false, all.len() - 2));
        assert!(crate::bar::key(&f, &mut b, 9, Key::Back).len() > 1, "closed");
        // the receiver has changed meanwhile
        b.advanced = true;
        assert_eq!(labels(&row(&with(Source::Hdzero, "R1", vec![]), &b)), ["More"]);
    }

    #[test]
    fn a_look_becomes_custom() {
        let d = Folder::new("bar-look");
        std::fs::create_dir_all(d.path("data/open_ofdm")).unwrap();
        let mut f = with(Source::Hdzero, "R1", vec![choice("look", "Vivid", &["Vivid", "Custom"])]);
        let mut b = Bar::default();
        b.recorder.root = d.path("");
        let t = at(&row(&f, &b), "Contrast").clone();
        assert_eq!((&*t.value, step(&f, &mut b, &t, true)), ("110%", vec![Wish::Adjust("look".into(), "Custom".into())]));
        assert_eq!(Look::load(&d.path("")).unwrap().0, [0, 115, 135, 100, 0]);
        f.part = with(Source::Hdzero, "R1", vec![choice("look", "Custom", &[])]).part;
        assert_eq!((step(&f, &mut b, &t, true), b.own.0[1]), (vec![], 120));
        b.recorder.root = "/nowhere".into();
        assert_eq!((step(&f, &mut b, &t, true), &*b.note), (vec![], NOT_SAVED));
    }
}
