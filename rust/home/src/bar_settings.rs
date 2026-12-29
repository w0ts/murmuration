//! Down over the picture: what a pilot changes in flight or on the bench, of the receiver that runs. The rest is behind
//! More: the receiver's page of Settings.

use std::borrow::Cow;

use crate::bar::{Bar, Flight, Row, ARMED, NOT_SAVED};
use crate::channels::Source;
use crate::field::{Field, Kind};
use crate::home::Wish;
use crate::look::{self, Look};
use crate::panel::Tile;
use crate::tones::{self, Tones};

const MORE: i32 = 1;
const CAMERA: i32 = 2;
const RESET: i32 = 3;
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

const SETTINGS: [Setting; 17] = [
    cuts("analog", "picture_shape", "Aspect ratio"),
    at_once("analog", "weak_picture", "Weak signal filter"),
    at_once("analog", "temporal_filter", "Noise reduction"),
    cuts("analog", "antennas", "Antennas"),
    cuts("analog", "bandwidth", "Bandwidth"),
    at_once("twotoz_analog", "aspect", "Aspect ratio"),
    at_once("twotoz_analog", "picture", "Weak signal"),
    cuts("twotoz_analog", "standard", "Video standard"),
    cuts("twotoz_analog", "bandwidth", "Bandwidth"),
    cuts("twotoz_analog", "display", "Display"),
    at_once("twotoz_analog", "osd", "Reception"),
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

/// Analog's picture as the camera in use needs it
fn tone_tiles(b: &Bar) -> Vec<Tile> {
    let one = |(id, (label, v)): (i32, (&&str, i32))| Tile {
        id,
        label: (*label).into(),
        value: if v == 0 { "0".into() } else { format!("{v:+}") },
        part: Some((v + tones::MOST) * 100 / (2 * tones::MOST)),
        steps: true,
        ..Tile::default()
    };
    let camera = b.tones.camera + 1;
    let mut tiles: Vec<Tile> = (TONE..).zip(tones::LABELS.iter().zip(b.tones.now())).map(one).collect();
    tiles.push(Tile { id: RESET, label: "Reset".into(), value: format!("Camera {camera}"), ..Tile::default() });
    tiles.push(Tile { id: CAMERA, label: "Camera".into(), value: camera.to_string(), steps: true, ..Tile::default() });
    tiles
}

/// What the keys do on the tile in focus
fn keys(b: &Bar, tiles: &[Tile]) -> &'static str {
    match tiles.get(b.at).or(tiles.first()).map(|t| t.id) {
        _ if b.waits.is_some() => "OK: apply. Left, Right: cancel",
        Some(MORE) => "OK: open. Back: close",
        Some(RESET) => "OK: reset brightness, contrast, colour. Back: close",
        _ => "Left, Right: choose. Up, Down: change. Back: close",
    }
}

pub fn row(f: &Flight, b: &Bar) -> Row {
    let mut tiles = Vec::new();
    if let Some(p) = &f.part {
        for (id, s) in (SET..).zip(&SETTINGS).filter(|(_, s)| s.part == p.id) {
            let Some(field) = p.field(s.key) else { continue };
            let shown = if b.waits == Some(id) { Field { value: b.value.clone(), ..field.clone() } } else { field.clone() };
            tiles.push(Tile { id, label: s.label.into(), value: brief(&shown).into(), steps: true, ..Tile::default() });
            match s.key {
                "look" => tiles.extend(look_tiles(b, field)),
                "picture_shape" => tiles.extend(tone_tiles(b)),
                _ => {}
            }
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
    if next.store(&b.recorder.root).is_err() {
        b.say(NOT_SAVED);
    }
}

/// Not at once: a picture must not go because the joystick was touched
fn ask(f: &Flight, b: &mut Bar, id: i32, field: &Field, up: bool) {
    let shown = if b.waits == Some(id) { Field { value: b.value.clone(), ..field.clone() } } else { field.clone() };
    let Some(next) = shown.next(up) else { return };
    b.waits = (next != field.value).then_some(id);
    b.value = next;
    if b.waits.is_some() {
        b.say(if f.craft.source == Source::Fpvos { "Changes the air unit setting. OK: apply" } else { "Video restarts. OK: apply" });
    }
}

fn setting(id: i32) -> Option<&'static Setting> {
    SETTINGS.get(usize::try_from(id - SET).ok()?)
}

/// Amounts, which have two ends. A picture that starts again is asked for with one push
pub fn goes_on(f: &Flight, t: &Tile) -> bool {
    let field = setting(t.id).and_then(|s| f.part.as_ref()?.field(s.key));
    (TONE..SET).contains(&t.id) || field.is_some_and(|f| f.kind == Kind::Number)
}

pub fn step(f: &Flight, b: &mut Bar, t: &Tile, up: bool) -> Vec<Wish> {
    let by = if up { 1 } else { -1 };
    let nth = |from: i32| (t.id - from) as usize;
    match t.id {
        CAMERA => tone_change(b, b.tones.turn(up)),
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
    vec![Wish::Adjust(s.key.into(), b.value.clone())]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bar::tests::on;
    use crate::field::tests::choice;
    use crate::parts::Part;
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
        assert_eq!(Tones::load(&d.path("")), Tones { camera: 1, sets: [[1, 0, 0], [0, 0, -1], [0; 3], [0; 3]] });
        let t = at(&row(&f, &b), "Reset").clone();
        assert_eq!((&*t.value, ok(&f, &mut b, &t), b.tones.sets[1]), ("Camera 2", vec![], [0; 3]));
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
        assert_eq!(Look::load(&d.path("")).0, [0, 115, 135, 100, 0]);
        f.part = with(Source::Hdzero, "R1", vec![choice("look", "Custom", &[])]).part;
        assert_eq!((step(&f, &mut b, &t, true), b.own.0[1]), (vec![], 120));
        b.recorder.root = "/nowhere".into();
        assert_eq!((step(&f, &mut b, &t, true), &*b.note), (vec![], NOT_SAVED));
    }
}
