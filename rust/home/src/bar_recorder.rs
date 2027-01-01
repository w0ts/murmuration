//! Up over the picture: the recorder, and behind it the goggles' own tiles. No card in it, but it says why nothing can be recorded on
//! that.

use home_ui::Key;

use crate::auto_record;
use crate::bar::{Bar, Flight, Row, DIM, NOT_SAVED};
use crate::channels::Source;
use crate::display_tiles;
use crate::field::Field;
use crate::fleet::Fleet;
use crate::home::Wish;
use crate::kit::BUSY;
use crate::panel::{clock, Tile};
use crate::recorder::{card_free, News};
use crate::slot::{self, Is};
use crate::storage::FULL_BYTES;

const RECORD: i32 = 1;
const BY_ITSELF: i32 = 2;
const FORMAT: i32 = 3;

const CARD_MS: i64 = 5000;
const NO_CARD: &str = "No SD card";
const LOSSLESS: &str = "Lossless (60 fps)";

/// HDZero's own format; the others have none
fn setting<'f>(f: &'f Flight, key: &str) -> Option<&'f Field> {
    f.part.as_ref().filter(|_| f.craft.source == Source::Hdzero)?.field(key)
}

pub fn records_nothing(f: &Flight) -> bool {
    setting(f, "recording").is_some_and(|f| f.value == "Off")
}

fn record_tile(f: &Flight, b: &Bar) -> Tile {
    let r = &b.recorder;
    let nothing = !r.known || records_nothing(f);
    let value = match r.asked {
        Some(true) => "Starting".into(),
        Some(false) => "Stopping".into(),
        None if r.on => clock((f.now - r.since) / 1000),
        None if !r.known => "Not ready".into(),
        None if nothing => "Off".into(),
        None => "Start".into(),
    };
    let color = if r.on { Some(BUSY) } else { nothing.then_some(DIM) };
    Tile { id: RECORD, label: if r.on { "Recording" } else { "Record" }.into(), value, color, ..Tile::default() }
}

pub fn row(f: &Flight, b: &Bar) -> Row {
    let mut tiles = vec![record_tile(f, b)];
    if let Some(fleet) = f.fleet {
        let value = fleet.record.of(f.craft.source, f.backpack).said();
        tiles.push(Tile { id: BY_ITSELF, label: "Auto-record".into(), value: value.into(), steps: true, ..Tile::default() });
    }
    let format = setting(f, "recording");
    if let Some(format) = format {
        let value = if format.value == LOSSLESS { "Best quality".into() } else { format.word().into() };
        tiles.push(Tile { id: FORMAT, label: "DVR format".into(), value, steps: true, ..Tile::default() });
    }
    tiles.extend(f.display.into_iter().flat_map(display_tiles::tiles));
    let keys = match tiles.get(b.at) {
        _ if b.at == 0 && b.recorder.on => "OK: stop. Back: close",
        _ if b.at == 0 => "OK: start. Back: close",
        t if t.unwrap_or(&tiles[0]).steps => "Up, Down: change. Back: close",
        _ => "Left, Right: choose. Back: close",
    };
    Row { tiles, keys }
}

pub fn step(f: &Flight, t: &Tile, up: bool) -> Vec<Wish> {
    if let Some(wish) = display_tiles::step(t, up) {
        return vec![wish];
    }
    if t.id == BY_ITSELF {
        let next = |fleet: &Fleet| {
            let record = auto_record::turn_flying(fleet.record, f.craft.source, if up { Key::Right } else { Key::Left }, f.backpack);
            Wish::Keep(Box::new(Fleet { record, ..fleet.clone() }))
        };
        return f.fleet.map(next).into_iter().collect();
    }
    setting(f, "recording").and_then(|f| Some(Wish::Adjust(f.key.clone(), f.next(up)?))).into_iter().collect()
}

/// The recorder only knows that there is none for it
fn no_card(slot: &slot::State) -> String {
    if slot.is == Is::Ready {
        NO_CARD.into()
    } else {
        slot.why()
    }
}

/// Why nothing can be recorded on the card; empty: it can
pub fn trouble(slot: &slot::State, free: Option<i64>) -> String {
    match free {
        None => no_card(slot),
        Some(_) if slot.cannot_write().is_some() => slot.cannot_write().unwrap_or_default().into(),
        Some(..FULL_BYTES) => "SD card full".into(),
        _ => String::new(),
    }
}

fn record(f: &Flight, b: &mut Bar) {
    let (known, on) = (b.recorder.known, b.recorder.on);
    if b.recorder.asked.is_some() {
        return;
    }
    if !known {
        b.say("Recorder not ready");
    } else if !on && records_nothing(f) {
        b.say("Choose a DVR format first");
    } else if !on && b.card.is_none() {
        b.say(no_card(&f.slot));
    } else if let Some(why) = f.slot.cannot_write().filter(|_| !on) {
        b.say(why);
    } else if b.recorder.ask(f.engine, !on, f.now).is_err() {
        b.say(NOT_SAVED);
    }
}

pub fn ok(f: &Flight, b: &mut Bar, t: &Tile) -> Vec<Wish> {
    match t.id {
        RECORD => record(f, b),
        BY_ITSELF | FORMAT if t.steps => return step(f, t, true),
        _ => return display_tiles::ok(t).into_iter().collect(),
    }
    vec![]
}

/// Whether it looks different now, and what follows
pub fn tick(f: &Flight, b: &mut Bar) -> (bool, Vec<Wish>) {
    let was = b.recorder.on;
    let news = b.recorder.look(f.engine, f.now);
    let on = b.recorder.on;
    let seconds = if on { (f.now - b.recorder.since) / 1000 } else { 0 };
    let mut changed = news != News::None || seconds != b.seconds;
    b.seconds = seconds;
    if f.now >= b.card_at {
        let free = f.card.and_then(card_free);
        changed |= free != b.card;
        (b.card, b.card_at) = (free, f.now + CARD_MS);
    }
    let why = std::mem::take(&mut b.recorder.why);
    if b.card.is_none() && ["no SD card", "no SD card"].iter().any(|w| why.contains(w)) {
        b.say(no_card(&f.slot));
    } else if !why.is_empty() {
        b.say(why);
    } else if news == News::Failed {
        b.say(if on { "Recording not stopped" } else { "Recording not started" });
    }
    (changed, if was && !on { vec![Wish::LookAtCard] } else { vec![] })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auto_record::{Backpack, When};
    use crate::bar::tests::on;
    use crate::field::tests::choice;
    use crate::parts::Part;

    fn values(r: &Row) -> String {
        r.tiles.iter().map(|t| format!("{}={}", t.label, t.value)).collect::<Vec<_>>().join(" ")
    }

    fn hdzero(format: &str) -> Flight<'static> {
        let fields = vec![choice("recording", format, &["Off", "DJI (30 fps)", LOSSLESS])];
        Flight { part: Some(Part { id: "open_ofdm".into(), fields, ..Part::default() }), ..on(Source::Hdzero, "R1") }
    }

    #[test]
    fn what_it_shows() {
        let mut b = Bar { card: Some(41_540_000_000), ..Bar::default() };
        assert_eq!(values(&row(&on(Source::Analog, "R5"), &b)), "Record=Not ready");
        b.recorder.known = true;
        assert_eq!(values(&row(&hdzero(LOSSLESS), &b)), "Record=Start DVR format=Best quality");
        assert_eq!(values(&row(&hdzero("Off"), &b)), "Record=Off DVR format=Off");
        (b.recorder.on, b.card) = (true, None);
        let r = row(&Flight { now: 3_723_000, ..hdzero("DJI (30 fps)") }, &b);
        assert_eq!((&*values(&r), r.tiles[0].color, r.keys), ("Recording=1:02:03 DVR format=Normal video", Some(BUSY), "OK: stop. Back: close"));
    }

    /// Behind its own, always at the same place
    #[test]
    fn the_goggles_own_tiles() {
        let d = crate::testing::Folder::new("bar-display");
        let set = display_tiles::tests::set(&d, "brightness=4\nenhanced=0\ndefog=1\n");
        let f = Flight { display: Some(&set), armed: true, ..hdzero(LOSSLESS) };
        let mut b = Bar { at: 2, ..Bar::default() };
        let r = row(&f, &b);
        assert_eq!(values(&r), "Record=Not ready DVR format=Best quality Brightness=5 Enhanced display=Off Defog=On");
        // armed, too
        assert_eq!((step(&f, &r.tiles[3], true), ok(&f, &mut b, &r.tiles[3])), (vec![Wish::Display(1, true)], vec![Wish::Display(1, true)]));
        assert_eq!(
            (step(&f, &r.tiles[2], false), ok(&f, &mut b, &r.tiles[2]), r.keys),
            (vec![Wish::Display(0, false)], vec![], "Up, Down: change. Back: close")
        );
        // DJI's part does not answer
        let none = crate::dji_set::DjiSet::default();
        let f = Flight { display: Some(&none), ..on(Source::Analog, "R5") };
        let r = row(&f, &Bar { at: 1, ..Bar::default() });
        assert_eq!(values(&r), "Record=Not ready Brightness=Not available Enhanced display=Not available Defog=Not available");
        assert_eq!((step(&f, &r.tiles[1], true), r.keys), (vec![], "Left, Right: choose. Back: close"));
    }

    #[test]
    fn what_it_says_of_the_card() {
        let mut ready = slot::State::default();
        ready.is = Is::Ready;
        let is = [None, Some(0), Some(99_999_999), Some(100_000_000)].map(|free| trouble(&ready, free));
        assert_eq!(is, [NO_CARD, "SD card full", "SD card full", ""]);
    }

    #[test]
    fn why_it_cannot_record() {
        let mut b = Bar::default();
        let mut press = |f: &Flight, known, card| {
            (b.recorder.known, b.card) = (known, card);
            b.recorder.root = "/nowhere".into();
            assert_eq!(ok(f, &mut b, &Tile { id: RECORD, ..Tile::default() }), []);
            std::mem::take(&mut b.note)
        };
        assert_eq!(press(&hdzero("Off"), false, None), "Recorder not ready");
        assert_eq!(press(&hdzero("Off"), true, None), "Choose a DVR format first");
        assert_eq!(press(&hdzero(LOSSLESS), true, None), "Checking SD card");
        assert_eq!(press(&hdzero(LOSSLESS), true, Some(1)), NOT_SAVED);
    }

    /// The goggles' own recorder only says that there is no card
    #[test]
    fn a_card_that_does_not_open_is_named() {
        let f = Flight { slot: slot::State::shut("FAT32"), ..on(Source::Analog, "R5") };
        let mut b = Bar::default();
        b.recorder.why = "no SD card".into();
        tick(&f, &mut b);
        assert_eq!(&*b.note, "SD card is FAT32. exFAT required");
    }

    #[test]
    fn auto_record_of_this_receiver() {
        let fleet = Fleet::default();
        let f = Flight { fleet: Some(&fleet), ..on(Source::Analog, "R5") };
        let t = &row(&f, &Bar::default()).tiles[1];
        assert_eq!((&*t.label, &*t.value), ("Auto-record", "Off"));
        let [Wish::Keep(next)] = &step(&f, t, true)[..] else { panic!() };
        let of = |s| next.record.of(s, Backpack::Off);
        assert_eq!((of(Source::Analog), next.record.all, of(Source::Hdzero)), (When::Video, When::Off, When::Off));
        // the Backpack is on: as that does it, and "With video" is still to be had
        let f = Flight { fleet: Some(next), backpack: Backpack::On(None), ..on(Source::Analog, "R5") };
        let t = &row(&f, &Bar::default()).tiles[1];
        assert_eq!(&*t.value, "While armed");
        let [Wish::Keep(next)] = &step(&f, t, false)[..] else { panic!() };
        let f = Flight { fleet: Some(next), ..f };
        assert_eq!(&*row(&f, &Bar::default()).tiles[1].value, "With video");
    }

    #[test]
    fn a_format_is_chosen() {
        let f = hdzero(LOSSLESS);
        let t = &row(&f, &Bar::default()).tiles[1];
        assert_eq!(step(&f, t, false), [Wish::Adjust("recording".into(), "DJI (30 fps)".into())]);
        assert_eq!(ok(&f, &mut Bar::default(), t), [Wish::Adjust("recording".into(), "Off".into())]);
    }
}
