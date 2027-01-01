//! What can be set: Network and sharing, Drone Setup, ELRS Backpack's row in Receivers, and what has no page of its own, part by part. A setting is where the part that obeys it
//! reads it.

use std::borrow::Cow;

use home_ui::Key;

use crate::auto_record;
use crate::field::{Field, Kind};
use crate::home::{Home, Place, Typed, Wish};
use crate::logs::Level;
use crate::parts::{said, Entry, Part, Parts, Press};
use crate::rows::{Page, Row};
use crate::services::{Service, Services, BACKPACK};
use crate::streaming_page;

const BACKPACK_ROW: i32 = 54;
const BETAFLIGHT_ROW: i32 = 55;
const PC: i32 = 56;
const SERVICE: i32 = 70;
/// What is the part's own begins here
pub const OF_PART: i32 = ENTRY;
const ENTRY: i32 = 100;
const FIELD: i32 = 200;
const LOG: i32 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Display,
    Sound,
    Recordings,
    /// No page of its own: rows of Receivers, OSD (osd_page.rs)
    Osd,
}

/// Home does this itself: choosing a channel, and Home
const NOT_HERE: [&str; 8] = ["core.settings.0", "home.0", "analog.0", "fpvos.0", FPVOS_POWER, FPVOS_WIDTH, "open_ofdm.0", "open_ofdm.1"];
/// Lists of its own for the two that are rows here (fpvos/held.rs)
const FPVOS_POWER: &str = "fpvos.3";
const FPVOS_WIDTH: &str = "fpvos.4";

/// HDZero's own page shows more or less by it. Home shows what is not left out
const DETAIL: &str = "ui_mode";
/// Settings that no page has, by part. They stay what they are, and `tg config` changes them
const LEFT_OUT: [(&str, &[&str]); 4] = [
    // the second: ELRS Backpack is that switch now. The last: until it was tried with drones (all_drones.rs)
    ("home", &["dji_at_start", "radio_call", crate::all_drones::SETTING]),
    (DISPLAY_PART, &["log_debug"]),
    // where its own strip is, and what its own list of channels does: Home has both. The last is for developers
    ("analog", &["hud_side", "hud_vpos", "hud_size", "search_on_open", "cp_offload"]),
    (
        "open_ofdm",
        &[
            // the same, and what Home does instead: "Start the last one", its scan, its warnings
            "hud_side",
            "hud_vpos",
            "hud_size",
            "warnings",
            "at_start",
            "scan_open",
            DETAIL,
            // tests, and for developers
            "engine",
            "rx",
            "dc_frame",
            "diversity",
            "panel_follow",
            "manual_sync",
            "sync_offset",
            "match_first",
            "rec_all",
            "rec_times",
            "iq_live",
            "race_log",
        ],
    ),
];

/// What a setting is called here, on its page and in the Down panel, where its part has another name for it
const NAMES: [(&str, &str, &str); 30] = [
    (DISPLAY_PART, "hide_cal_error", "Hide calibration errors"),
    (DISPLAY_PART, "hide_geo_warnings", "Hide airspace advisories"),
    (DISPLAY_PART, "hide_sd_warnings", "Hide SD card warnings"),
    (DISPLAY_PART, "hide_low_power", "Hide low-power banners"),
    (DISPLAY_PART, "hide_diopter_popup", "Hide diopter pop-up"),
    (DISPLAY_PART, "block_tap_armed", "Lock double tap while armed"),
    (DISPLAY_PART, "stay_awake", "Stay awake"),
    (DISPLAY_PART, "hide_osd_goggles_bat", "Hide goggles battery"),
    (DISPLAY_PART, "hide_osd_sd", "Hide SD card icons"),
    (DISPLAY_PART, "hide_osd_rec", "Hide REC icons"),
    (DISPLAY_PART, "hide_osd_link", "Hide link and bit rate"),
    (DISPLAY_PART, "hide_osd_aircraft", "Hide drone telemetry"),
    (DISPLAY_PART, "hide_osd_guides", "Hide grid and safety frame"),
    ("analog", "picture_shape", "Aspect ratio"),
    ("analog", "weak_picture", "Weak signal filter"),
    ("analog", "temporal_filter", "Noise reduction"),
    ("analog", "steady_black", "Black level lock"),
    ("analog", "sync_flywheel", "Sync stabilisation"),
    ("analog", "hold_lost_lines", "Line dropout fill"),
    ("fpvos", "air_power", "VTX power"),
    ("fpvos", "low_power", "Low VTX power while disarmed"),
    ("open_ofdm", "aspect", "Aspect ratio"),
    ("open_ofdm", "look", "Image preset"),
    ("open_ofdm", "band", "Bandwidth"),
    ("open_ofdm", "broken", "Error concealment"),
    ("open_ofdm", "early", "Low-latency display"),
    ("open_ofdm", "match", "Match camera frame rate"),
    // the goggles' own has the row "OSD"
    ("open_ofdm", "osd", "FC OSD"),
    ("open_ofdm", "osd_font", "FC OSD font"),
    ("open_ofdm", "hold", "Video on signal loss"),
];

pub fn name_of<'f>(part: &str, f: &'f Field) -> &'f str {
    NAMES.iter().find(|(p, key, _)| *p == part && *key == f.key).map_or(&f.label, |(.., name)| name)
}

/// The part with what DJI's screen leaves out (mods/qol), and what its page is called
pub const DISPLAY_PART: &str = "qol";
pub const DISPLAY_TITLE: &str = "DJI OSD and warnings";

pub fn title_of(p: &Part) -> &str {
    if p.id == DISPLAY_PART {
        DISPLAY_TITLE
    } else {
        &p.name
    }
}

pub fn is_left_out(p: &Part, f: &Field) -> bool {
    auto_record::is_old(&p.id, &f.key) || LEFT_OUT.iter().any(|(part, keys)| *part == p.id && keys.contains(&&*f.key))
}

pub fn is_listed(p: &Part, f: &Field) -> bool {
    let only = f.only.iter().filter(|o| p.id != "open_ofdm" || o.key != DETAIL).cloned().collect();
    !is_left_out(p, f) && Field { only, ..f.clone() }.is_shown(&p.fields)
}

/// The setting of a row
pub fn field_of(p: &Part, row: i32) -> Option<&Field> {
    p.fields.get(usize::try_from(row - FIELD).ok()?)
}

pub fn is_log(row: i32) -> bool {
    row >= LOG
}

/// Another value for it: Left the one before, else the next; a text is typed
pub fn turn(part: usize, f: &Field, key: Key) -> Vec<Wish> {
    match f.next(key != Key::Left) {
        Some(v) if v != f.value => vec![Wish::Set(part, vec![(f.key.clone(), v)])],
        None if key == Key::Ok && matches!(f.kind, Kind::Text | Kind::Secret) => vec![typing(f, Typed::Part(part))],
        _ => vec![],
    }
}

/// The keyboard for a setting that is a text. A secret is not shown
pub fn typing(f: &Field, typed: Typed) -> Wish {
    let text = if f.kind == Kind::Secret { String::new() } else { f.value.clone() };
    Wish::Type { title: f.label.clone(), text, key: f.key.clone(), most: 127, typed }
}

pub fn later<'a>(f: &Field, help: &'a str) -> Cow<'a, str> {
    const NEXT: &str = "After restart";
    match help {
        _ if f.live => help.into(),
        "" => NEXT.into(),
        _ => format!("{help}. {NEXT}").into(),
    }
}

/// What is not in what is loaded has no row, here and everywhere
fn program<'a>(h: &Home, id: i32, part: &str, label: &'static str, help: &'static str) -> Option<Row<'a>> {
    h.parts.find(part)?.entries.first().map(|e| Row::new(id, label).help(help).value(e.value()))
}

/// The part that leaves aircraft out of DJI's own list (mods/aircraft_list)
pub const DJI_LIST_PART: &str = "aircraft_list";
const DJI_LIST_NOTE: &str = "Off: hidden in Select Aircraft. Connection still possible.";

fn open_part(h: &Home, id: &str) -> Vec<Wish> {
    h.parts.place(id).map(Wish::OpenPart).into_iter().collect()
}

fn open_program(h: &Home, id: &str) -> Vec<Wish> {
    h.parts.place(id).filter(|i| !h.parts.list[*i].entries.is_empty()).map(|i| Wish::Program(i, 0)).into_iter().collect()
}

// ---- Network and sharing ----

pub fn sharing<'a>(h: &'a Home) -> Page<'a> {
    let note = if h.services.is_gone() { "Not available: program stopped. Retrying" } else { "" };
    let mut page = Page { waits: !h.services.there, ..Page::new("Network", note) };
    page.rows = services(h, Place::Sharing).collect();
    if !h.services.has("pcdisplay") {
        page.rows.extend(program(h, PC, "pcdisplay", "PC display", "External display over USB"));
    }
    page
}

pub fn press_sharing(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    match usize::try_from(id - SERVICE) {
        _ if key == Key::Left => vec![],
        _ if id == PC => open_program(h, "pcdisplay"),
        Ok(i) if i < h.services.list.len() => vec![Wish::Enter(Place::Service, i)],
        _ => vec![],
    }
}

// ---- Drone Setup ----

/// As a service and as a part
const BETAFLIGHT: &str = "betaflight";
const BETAFLIGHT_PART: &str = "bfconfig";

/// Where a service has its row
pub fn page_of(services: &Services, s: &Service) -> Place {
    match &*s.id {
        BACKPACK => Place::Receivers,
        BETAFLIGHT => Place::Drone,
        _ if streaming_page::has(services, s) => Place::Service,
        _ => Place::Sharing,
    }
}

fn services<'a>(h: &'a Home, page: Place) -> impl Iterator<Item = Row<'a>> {
    let all = (SERVICE..).zip(&h.services.list).filter(move |(_, s)| page_of(&h.services, s) == page);
    all.map(|(id, s)| Row::new(id, &s.name).help(&s.help).state(s.about()).value(s.word()).color(s.color()))
}

/// Whether there is anything for that page: else Settings does not have it
pub fn has_drone(parts: &Parts, services: &Services) -> bool {
    services.has(BETAFLIGHT) || parts.find(BETAFLIGHT_PART).is_some_and(|p| !p.entries.is_empty())
}

pub fn drone<'a>(h: &'a Home) -> Page<'a> {
    let mut page = Page::new("Drone Setup", "");
    page.rows = services(h, Place::Drone).collect();
    if !h.services.has(BETAFLIGHT) {
        page.rows.extend(program(h, BETAFLIGHT_ROW, BETAFLIGHT_PART, "Betaflight setup", "PIDs, rates, VTX over USB"));
    }
    page
}

pub fn press_drone(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    match id {
        _ if key == Key::Left => vec![],
        BETAFLIGHT_ROW => open_program(h, BETAFLIGHT_PART),
        _ => press_sharing(h, id, key),
    }
}

// ---- ELRS Backpack: behind the receivers, and no receiver anywhere else ----

pub fn backpack<'a>(h: &'a Home) -> Vec<Row<'a>> {
    if h.services.has(BACKPACK) {
        return services(h, Place::Receivers).collect();
    }
    program(h, BACKPACK_ROW, BACKPACK, "ELRS Backpack", "Head tracking, VTX channel, DVR control").into_iter().collect()
}

pub fn press_backpack(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    match id {
        BACKPACK_ROW if key != Key::Left => open_part(h, BACKPACK),
        _ => press_sharing(h, id, key),
    }
}

// ---- a part, with all that can be set of it ----

pub fn is_here(e: &Entry) -> bool {
    !NOT_HERE.contains(&&*e.id)
}

pub fn part<'a>(p: &'a Part) -> Page<'a> {
    let s = &p.status;
    let note = match (&*s.value, &*s.detail) {
        _ if !p.live && p.id == DJI_LIST_PART => DJI_LIST_NOTE.into(),
        // it runs and says nothing (yet)
        _ if !p.live && p.entries.iter().any(|e| e.on) => "".into(),
        _ if !p.live => (&*p.idle).into(),
        ("", one) | (one, "") => one.into(),
        (value, detail) => format!("{value}, {detail}"),
    };
    // off as such is no news: the first row says it, or Home
    let mut page = Page::new(title_of(p), if note == "Off" { String::new() } else { note });
    page.waits = p.fields.iter().any(|f| !is_left_out(p, f) && !is_listed(p, f));
    let entries = (ENTRY..).zip(&p.entries).filter(|(_, e)| is_here(e));
    page.rows.extend(entries.map(|(id, e)| Row::new(id, &e.label).help(&e.help).value(e.value()).turns(e.kind == Press::Switch)));
    let fields = (FIELD..).zip(&p.fields).filter(|(_, f)| is_listed(p, f));
    let narrows = |f: &Field| p.region.as_ref().map_or(String::new(), |r| r.narrows(f));
    page.rows.extend(fields.map(|(id, f)| Row::new(id, name_of(&p.id, f)).help(later(f, &f.help)).state(narrows(f)).value(said(f)).of(f)));
    page.rows.extend((LOG..).zip(&p.logs).map(|(id, _)| Row::new(id, "Log").value("›")));
    page
}

pub fn press_part(h: &Home, at: usize, id: i32, key: Key) -> Vec<Wish> {
    let Some(p) = h.parts.list.get(at) else { return vec![] };
    let nth = |from: i32| usize::try_from(id - from).unwrap_or(usize::MAX);
    match id {
        LOG.. if key == Key::Left => vec![],
        LOG.. => vec![Wish::OpenLog { part: p.id.clone(), level: Level::Info }],
        FIELD.. => p.fields.get(nth(FIELD)).map_or(vec![], |f| turn(at, f, key)),
        _ => match p.entries.get(nth(ENTRY)).map(|e| e.kind) {
            Some(Press::App) if key != Key::Left => vec![Wish::Program(at, nth(ENTRY))],
            Some(Press::Action) if key == Key::Ok => vec![Wish::Press(at, nth(ENTRY))],
            Some(Press::Switch) => vec![Wish::Press(at, nth(ENTRY))],
            _ => vec![],
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::tests::choice;
    use crate::parts::tests::{part as made, parts as all};

    fn home(list: Vec<Part>) -> Home<'static> {
        Home { parts: all(list), ..Home::default() }
    }

    /// Their numbers are their places in the menu of its manifest
    #[test]
    fn fpvoss_own_lists_are_no_rows_beside_the_two() {
        let menu = include_str!("../../../forks/fpvos/mod.json").split("\"menu\": [").nth(1).and_then(|t| t.split("\n  ]").next()).unwrap();
        let all: Vec<&str> = menu.split("\"label\": ").skip(1).collect();
        for (id, argument) in [(FPVOS_POWER, "--power"), (FPVOS_WIDTH, "--width")] {
            let n: usize = id.strip_prefix("fpvos.").unwrap().parse().unwrap();
            assert!(all[n].contains(&format!("\"args\": [\"{argument}\"]")), "{id}");
            assert!(!is_here(&Entry { id: id.into(), ..Entry::default() }));
        }
    }

    #[test]
    fn aircraft_in_djis_list() {
        let switch = |key: &str, value: &str| Field { kind: Kind::Switch, key: key.into(), value: value.into(), live: true, ..Field::default() };
        let h = home(vec![made("x", vec![]), made(DJI_LIST_PART, vec![switch("show_152", "on"), switch("show_120", "off")])]);
        assert_eq!(part(&h.parts.list[1]).note, DJI_LIST_NOTE);
        assert_eq!(press_part(&h, 1, FIELD, Key::Ok), [Wish::Set(1, vec![("show_152".into(), "off".into())])]);
    }

    #[test]
    fn what_is_left_out() {
        let only = |key: &str, values: &str| vec![crate::field::Only { key: key.into(), values: values.into() }];
        let detail = choice(DETAIL, "Simple", &["Simple", "Full list"]);
        let look = Field { only: only(DETAIL, "Full list"), ..choice("look", "Vivid", &["Vivid"]) };
        let font = Field { only: only("osd", "on"), ..choice("osd_font", "Bold", &["Bold"]) };
        let osd = Field { kind: Kind::Switch, ..choice("osd", "off", &[]) };
        let p = made("open_ofdm", vec![detail, look, choice("engine", "a", &["a"]), osd, font, choice("new", "a", &["a"])]);
        let labels = |p: &Part| part(p).rows.iter().map(|r| r.label.clone().unwrap().into_owned()).collect::<Vec<_>>();
        assert_eq!(labels(&p), ["Image preset", "FC OSD", "new"], "a setting that nobody knows is there");
        assert_eq!(labels(&made("x", vec![choice("engine", "a", &["a"])])), ["engine"]);
    }

    #[test]
    fn off_is_not_said_below_the_title() {
        let idle = |text: &str| Part { idle: text.into(), ..made("analog", vec![]) };
        assert_eq!((&*part(&idle("Off")).note, &*part(&idle("Off until the next start")).note), ("", "Off until the next start"));
    }

    #[test]
    fn a_setting_turns() {
        let f = choice("k", "a", &["a", "b"]);
        assert_eq!(turn(3, &f, Key::Right), [Wish::Set(3, vec![("k".into(), "b".into())])]);
        assert_eq!(turn(3, &choice("k", "a", &["a"]), Key::Right), []);
        let secret = Field { kind: Kind::Secret, value: "set".into(), ..Field::default() };
        assert_eq!(turn(3, &secret, Key::Left), []);
        assert!(matches!(&turn(3, &secret, Key::Ok)[..], [Wish::Type { text, .. }] if text.is_empty()));
    }

    #[test]
    fn an_action_needs_ok() {
        let entry = |kind| Entry { kind, id: "x.1".into(), ..Entry::default() };
        let h = home(vec![Part { entries: vec![entry(Press::App), entry(Press::Action), entry(Press::Switch)], ..made("x", vec![]) }]);
        let press = |id, key| press_part(&h, 0, id, key);
        assert_eq!((press(ENTRY + 1, Key::Right), press(ENTRY + 1, Key::Ok)), (vec![], vec![Wish::Press(0, 1)]));
        assert_eq!((press(ENTRY, Key::Left), press(ENTRY, Key::Right)), (vec![], vec![Wish::Program(0, 0)]));
        assert_eq!((press(ENTRY + 2, Key::Left), press(ENTRY + 9, Key::Ok)), (vec![Wish::Press(0, 2)], vec![]));
        assert_eq!(part(&h.parts.list[0]).rows.iter().map(|r| r.turns).collect::<Vec<_>>(), [false, false, true]);
    }

    #[test]
    fn what_is_for_the_drone() {
        let labels = |rows: &[Row]| rows.iter().map(|r| r.label.clone().unwrap_or_default().into_owned()).collect::<Vec<_>>();
        // behind OSD and DJI, before Auto-record
        let receivers = |h: &Home| labels(crate::receiver_pages::list(h).rows.split_last().unwrap().1).split_off(2);
        let elsewhere = |h: &Home| {
            let all = [labels(&sharing(h).rows), labels(&crate::system::page(h).rows)].concat();
            all.iter().any(|l| l.contains("Backpack") || l.contains("Betaflight"))
        };
        let with = |id: &str| Part { entries: vec![Entry::default()], ..made(id, vec![]) };
        let both = ["ELRS Backpack", "Betaflight setup"];
        let mut h = home(vec![with("backpack"), with("bfconfig")]);
        let split = (vec![both[0].to_owned()], vec![both[1].to_owned()], false);
        assert_eq!((receivers(&h), labels(&drone(&h).rows), elsewhere(&h)), split);
        assert!(has_drone(&h.parts, &h.services));
        let press = crate::receiver_pages::press_list;
        assert_eq!((press(&h, BACKPACK_ROW, Key::Ok), press(&h, BACKPACK_ROW, Key::Left)), (vec![Wish::OpenPart(0)], vec![]));
        assert_eq!((press_drone(&h, BETAFLIGHT_ROW, Key::Ok), press_drone(&h, BETAFLIGHT_ROW, Key::Left)), (vec![Wish::Program(1, 0)], vec![]));
        // as services of ours
        let service = |id: &str, name: &str| Service { id: id.into(), name: name.into(), ..Service::default() };
        h.services.list = vec![service("smb", "Files"), service("backpack", both[0]), service("betaflight", both[1])];
        assert_eq!((receivers(&h), labels(&drone(&h).rows), elsewhere(&h)), split);
        assert_eq!(press_drone(&h, SERVICE + 2, Key::Ok), [Wish::Enter(Place::Service, 2)]);
        assert_eq!((press(&h, SERVICE + 1, Key::Ok), press(&h, SERVICE + 1, Key::Left)), (vec![Wish::Enter(Place::Service, 1)], vec![]));
        // only one of them, and none: the Backpack alone leaves no empty Drone Setup
        h.services.list.pop();
        h.parts.list.pop();
        assert_eq!((receivers(&h), drone(&h).rows.len(), has_drone(&h.parts, &h.services)), (vec![both[0].into()], 0, false));
        let h = home(vec![with("bfconfig")]);
        assert_eq!((labels(&drone(&h).rows), has_drone(&h.parts, &h.services)), (vec![both[1].into()], true));
        let h = home(vec![with("fpvos")]);
        assert_eq!((drone(&h).rows.len(), receivers(&h), elsewhere(&h), has_drone(&h.parts, &h.services)), (0, vec!["fpvOS".into()], false, false));
    }

    #[test]
    fn a_service_takes_the_place_of_its_program() {
        let mut h = home(vec![Part { entries: vec![Entry::default()], ..made("pcdisplay", vec![]) }]);
        let rows = |h: &Home| sharing(h).rows.iter().map(|r| r.label.clone().unwrap_or_default().into_owned()).collect::<Vec<_>>();
        assert_eq!(rows(&h), ["PC display"]);
        h.services.list = (1..16).map(|i| Service { id: format!("s{i}"), name: format!("Service {i}"), ..Service::default() }).collect();
        assert_eq!(rows(&h).len(), 16);
        h.services.list.push(Service { id: "pcdisplay".into(), name: "PC screen".into(), ..Service::default() });
        assert_eq!((rows(&h).len(), rows(&h)[15].as_str()), (16, "PC screen"));
        assert_eq!(press_sharing(&h, SERVICE + 15, Key::Ok), [Wish::Enter(Place::Service, 15)]);
    }
}
