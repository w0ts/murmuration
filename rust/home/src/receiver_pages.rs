//! Settings, Receivers: the OSD of all of them; a row for each receiver that is there; ELRS Backpack, which is none and is treated as one
//! nowhere else; last "Auto-record" for all, so that a press too many on the way in changes nothing. A
//! receiver's own page has everything of it in one place: its part's settings, what its Down panel has beside them, and what the goggles
//! show over its picture.
//! No receiver starts from here: that is Home's. Only "Search for fpvOS" listens for some seconds.

use home_ui::Key;

use crate::auto_record::{self, When};
use crate::channels::{part_of, Source, RAVEN};
use crate::field::{Field, Slide};
use crate::fleet::Fleet;
use crate::home::{Home, Place, Wish};
use crate::look;
use crate::osd_page;
use crate::osd_set::RECEIVERS;
use crate::parts::Part;
use crate::rows::{Page, Row};
use crate::settings;
use crate::tile;
use crate::tones::{self, Tones};

// ---- the list ----

const RECORD: i32 = 11;
const OSD: i32 = 12;
const ORDER: [Source; 4] = [Source::Dji, Source::Analog, Source::Fpvos, Source::Hdzero];

/// The part that receives it now. `None`: nothing of it is in what is loaded
fn part_for(h: &Home, source: Source) -> Option<usize> {
    h.parts.place(part_of(h.engine(source)?))
}

/// The receiver that a part is
pub fn source_of(p: &Part) -> Option<Source> {
    let source = if p.id == part_of(RAVEN) { Some(Source::Analog) } else { Source::from_id(&p.id) };
    source.filter(|s| *s != Source::Dji)
}

pub fn list<'a>(h: &'a Home) -> Page<'a> {
    let mut page = Page::new("Receivers", "");
    page.rows.push(osd_page::row(OSD));
    for source in ORDER {
        let row = Row::new(source as i32 + 1, source.about().name);
        if source == Source::Dji {
            page.rows.push(row.value("›"));
        } else if part_for(h, source).is_some() {
            let last = if h.fleet.used[source as usize] { format!("Last: {}", h.fleet.receivers[source as usize]) } else { String::new() };
            page.rows.push(row.state(if h.fleet.hidden[source as usize] { "Hidden on Home".into() } else { last }).value("›"));
        }
    }
    page.rows.extend(settings::backpack(h));
    let all = h.fleet.record.all;
    page.rows.push(Row::new(RECORD, "Auto-record, all receivers").state(needs(all)).value(all.said()).turns(true));
    page
}

pub fn press_list(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    if id == RECORD {
        return vec![Wish::Keep(Box::new(Fleet { record: auto_record::turn_all(h.fleet.record, key), ..h.fleet.clone() }))];
    }
    match ORDER.into_iter().find(|s| *s as i32 + 1 == id) {
        _ if key == Key::Left => vec![],
        None if id == OSD => vec![Wish::Enter(Place::Osd, 0)],
        Some(Source::Dji) => vec![Wish::Enter(Place::DjiSettings, 0)],
        Some(source) => part_for(h, source).map(Wish::OpenPart).into_iter().collect(),
        None => settings::press_backpack(h, id, key),
    }
}

// ---- for all of them ----

/// What "Auto-record" depends on, or when it ends
fn needs(when: When) -> &'static str {
    match when {
        When::Off => "",
        When::Video => "Stops 5 s after video loss",
        When::Armed => "DISARMED in FC OSD required. Analog: with video",
    }
}

fn record_row<'a>(h: &Home, source: Source) -> Row<'a> {
    let record = h.fleet.record;
    let (help, state) = match record.chosen(source) {
        When::Armed if !auto_record::knows_armed(source) => (needs(When::Video), "While armed not available: with video"),
        When::Armed => ("DISARMED in FC OSD required", ""),
        when => (needs(when), ""),
    };
    let value = match record.own[source as usize] {
        Some(own) => own.said().into(),
        None => format!("All receivers: {}", record.all.said()),
    };
    Row::new(OWN_RECORD, "Auto-record").help(help).state(state).value(value).turns(true)
}

// ---- one receiver ----

const ON_HOME: i32 = 2;
const ENGINE: i32 = 3;
const OVER: i32 = 4;
const OWN_RECORD: i32 = 5;
const SEARCH: i32 = 6;
const CAMERA: i32 = 10;
const TONE: i32 = 11;
const RESET: i32 = 14;
const LOOK: i32 = 20;
const LOOK_END: i32 = LOOK + look::ALL as i32;

/// Which program receives analog video. Only with two programs for it there is a choice
fn has_two(h: &Home, source: Source) -> bool {
    source == Source::Analog && h.parts.has("analog") && h.parts.has(part_of(RAVEN))
}

/// Brightness, contrast and colour of the camera in use
fn camera_rows<'a>(t: &Tones) -> Vec<Row<'a>> {
    let camera = t.camera + 1;
    let tone = |((id, label), v): ((i32, &'static str), i32)| {
        let value = if v == 0 { "0".into() } else { format!("{v:+}") };
        Row {
            slide: Some(Slide { now: v, min: -tones::MOST, max: tones::MOST, step: 1 }),
            ..Row::new(id, label).help(format!("Camera preset {camera}")).value(value).turns(true)
        }
    };
    let which = Row::new(CAMERA, "Camera preset").help("Separate image settings per camera").value(camera.to_string()).turns(true);
    let reset = Row::new(RESET, "Reset camera preset").help("Brightness, contrast, colour");
    std::iter::once(which).chain((TONE..).zip(tones::LABELS).zip(t.now()).map(tone)).chain([reset]).collect()
}

fn look_rows<'a>(shown: look::Look) -> Vec<Row<'a>> {
    let row = |(i, k): (usize, &look::Kind)| {
        let row = Row::new(LOOK + i as i32, k.label).value(shown.say(i)).turns(true);
        Row { slide: Some(Slide { now: shown.0[i], min: k.min, max: k.max, step: k.step }), ..row }
    };
    look::KINDS.iter().enumerate().map(row).collect()
}

fn look_of(h: &Home, f: &Field) -> look::Look {
    look::Look::preset(&f.value).unwrap_or(h.own_look)
}

/// What the Down panel has next to this setting, and no part has
fn beside<'a>(h: &Home, p: &Part, f: &Field) -> Vec<Row<'a>> {
    match (&*p.id, &*f.key) {
        ("analog", "picture_shape") => camera_rows(&h.tones),
        ("open_ofdm", "look") => look_rows(look_of(h, f)),
        _ => vec![],
    }
}

/// `p`: its part, a receiver
pub fn one<'a>(h: &'a Home, p: &'a Part, source: Source) -> Page<'a> {
    let part = settings::part(p);
    let mut page = Page { title: source.about().name.into(), rows: vec![], ..part };
    let on_home = if h.fleet.hidden[source as usize] { "Off" } else { "On" };
    page.rows.push(Row::new(ON_HOME, "Show on Home").value(on_home).turns(true));
    if has_two(h, source) {
        let name = if h.fleet.raven { "Raven" } else { "Analog" };
        page.rows.push(Row::new(ENGINE, "Receiver software").help("Applies at next start").value(name).turns(true));
    }
    page.rows.push(record_row(h, source));
    let (logs, rows): (Vec<_>, Vec<_>) = part.rows.into_iter().partition(|r| settings::is_log(r.id));
    for row in rows {
        let more = settings::field_of(p, row.id).map_or(vec![], |f| beside(h, p, f));
        page.rows.push(row);
        page.rows.extend(more);
    }
    page.rows.push(osd_page::row(OVER));
    // no drone has to be in the list for it
    page.rows.extend((source == Source::Fpvos && h.search.able).then(|| tile::look_row(h, SEARCH)));
    page.rows.extend(logs);
    page
}

/// `change`: what it becomes
fn set_look(h: &Home, at: usize, change: impl Fn(look::Look) -> look::Look) -> Vec<Wish> {
    let Some(f) = h.parts.list.get(at).and_then(|p| p.field("look")) else { return vec![] };
    let shown = look_of(h, f);
    let next = change(shown);
    if next == shown {
        return vec![]; // its end
    }
    let custom = (f.value != look::OWN).then(|| Wish::Set(at, vec![(f.key.clone(), look::OWN.into())]));
    std::iter::once(Wish::OwnLook(next)).chain(custom).collect()
}

/// The picture's own numbers, set at once to what a slider says. `at`: its part. Empty: it is none of them, or has that already
pub fn slide_to(h: &Home, at: usize, id: i32, to: i32) -> Vec<Wish> {
    match id {
        TONE..RESET => {
            let which = (id - TONE) as usize;
            let next = h.tones.step(which, to - h.tones.now()[which]);
            if next == h.tones {
                vec![]
            } else {
                vec![Wish::Tones(next)]
            }
        }
        // a preset may be between two steps
        LOOK..LOOK_END => set_look(h, at, |l| l.with((id - LOOK) as usize, to)),
        _ => vec![],
    }
}

/// `at`: its part
pub fn press_one(h: &Home, at: usize, source: Source, id: i32, key: Key) -> Vec<Wish> {
    let by = if key == Key::Left { -1 } else { 1 };
    let tones = |next: Tones| if next == h.tones { vec![] } else { vec![Wish::Tones(next)] };
    match id {
        ON_HOME => vec![Wish::Keep(Box::new(h.fleet.hiding(source, !h.fleet.hidden[source as usize])))],
        ENGINE => vec![Wish::Keep(Box::new(Fleet { raven: !h.fleet.raven, ..h.fleet.clone() }))],
        OWN_RECORD => vec![Wish::Keep(Box::new(Fleet { record: auto_record::turn_own(h.fleet.record, source, key), ..h.fleet.clone() }))],
        OVER if key != Key::Left => {
            let part = h.parts.list.get(at).map_or("", |p| &p.id);
            let signs = RECEIVERS.iter().position(|r| r.0 == source && r.1 == part);
            signs.map(|i| Wish::Enter(Place::Osd, i + 1)).into_iter().collect()
        }
        SEARCH if key == Key::Ok => vec![Wish::Look],
        CAMERA => tones(h.tones.turn(by > 0)),
        TONE..RESET => tones(h.tones.step((id - TONE) as usize, by)),
        RESET if key == Key::Ok => tones(h.tones.reset()),
        LOOK..LOOK_END => set_look(h, at, |l| l.step((id - LOOK) as usize, by)),
        _ if id < settings::OF_PART => vec![],
        _ => settings::press_part(h, at, id, key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::{tests::choice, Kind};
    use crate::parts::tests::{part, parts};

    fn home(list: Vec<Part>) -> Home<'static> {
        Home { parts: parts(list), ..Home::default() }
    }

    fn labels(p: &Page) -> Vec<String> {
        p.rows.iter().map(|r| r.label.clone().unwrap_or_default().into_owned()).collect()
    }

    fn id(p: &Page, label: &str) -> i32 {
        p.rows.iter().find(|r| r.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("{label}: {:?}", labels(p))).id
    }

    #[test]
    fn only_those_that_are_there() {
        let two = Field { kind: Kind::Switch, key: crate::dji_page::SWITCH.into(), value: "on".into(), ..Field::default() };
        let h = home(vec![part("open_ofdm", vec![]), part("analog", vec![]), part("fpvos", vec![]), part("home", vec![two])]);
        assert_eq!(labels(&list(&h)), ["OSD", "DJI", "Analog", "fpvOS", "HDZero", "Auto-record, all receivers"]);
        assert_eq!((press_list(&h, OSD, Key::Ok), press_list(&h, OSD, Key::Left)), (vec![Wish::Enter(Place::Osd, 0)], vec![]));
        assert_eq!(press_list(&h, id(&list(&h), "Analog"), Key::Ok), [Wish::OpenPart(1)]);
        assert_eq!(press_list(&h, id(&list(&h), "DJI"), Key::Right), [Wish::Enter(Place::DjiSettings, 0)]);
        assert_eq!(press_list(&h, id(&list(&h), "HDZero"), Key::Left), []);
        let h = home(vec![part("fpvos", vec![])]);
        assert_eq!(labels(&list(&h)), ["OSD", "DJI", "fpvOS", "Auto-record, all receivers"]);
    }

    /// It is in no list of receivers
    #[test]
    fn the_backpack_is_behind_them_and_no_receiver() {
        use crate::services::{Phase, Service, BACKPACK};
        let service = |id: &str, name: &str| Service { id: id.into(), name: name.into(), phase: Phase::On, ..Service::default() };
        let mut h = crate::list::reach_test::installed();
        let (before, last) = (h.receivers(), |h: &Home| labels(&list(h)).split_off(4));
        assert_eq!(last(&h), ["HDZero", "ELRS Backpack", "Auto-record, all receivers"]);
        h.services.list = vec![service("network", "Network"), service(BACKPACK, "ELRS Backpack")];
        assert_eq!(last(&h), ["HDZero", "ELRS Backpack", "Auto-record, all receivers"], "once, as a part and as a service");
        // on is no receiver that runs; a failure is seen
        assert_eq!((h.receives(), crate::sections::dot(&h, Place::Receivers)), (None, None));
        h.services.list[1].phase = Phase::Failed;
        assert_eq!(crate::sections::dot(&h, Place::Receivers), Some(crate::kit::BAD));
        h.services.list[1].phase = Phase::On;
        assert_eq!((h.receivers(), h.parts.find(BACKPACK).and_then(source_of), Source::from_id(BACKPACK)), (before, None, None));
    }

    #[test]
    fn nothing_starts_from_here() {
        let h = home(vec![part("fpvos", vec![choice("max_bandwidth", "a", &["a", "b"])])]);
        let page = one(&h, &h.parts.list[0], Source::Fpvos);
        assert_eq!(page.rows[0].label.as_deref(), Some("Show on Home"));
        for row in &page.rows {
            for key in [Key::Left, Key::Right, Key::Ok] {
                let starts = press_one(&h, 0, Source::Fpvos, row.id, key).iter().any(|w| matches!(w, Wish::Start(_) | Wish::Channels(_)));
                assert!(!starts, "{:?} {key:?}", row.label);
            }
        }
    }

    #[test]
    fn fpvos_is_searched_for_without_a_drone() {
        let mut h = home(vec![part("fpvos", vec![]), part("analog", vec![])]);
        let has = |h: &Home, i: usize, source| labels(&one(h, &h.parts.list[i], source)).contains(&"Search for fpvOS".into());
        assert!(h.fleet.crafts.is_empty() && !has(&h, 0, Source::Fpvos), "this fpvOS cannot look");
        h.search.able = true;
        assert_eq!((has(&h, 0, Source::Fpvos), has(&h, 1, Source::Analog)), (true, false));
        let press = |key| press_one(&h, 0, Source::Fpvos, SEARCH, key);
        assert_eq!((press(Key::Ok), press(Key::Left), press(Key::Right)), (vec![Wish::Look], vec![], vec![]));
        h.search.heard = Some(false);
        assert_eq!(one(&h, &h.parts.list[0], Source::Fpvos).rows.iter().find(|r| r.id == SEARCH).unwrap().value, "No signal");
    }

    #[test]
    fn a_hidden_receiver_comes_back() {
        let h = Home { fleet: Fleet::default().hiding(Source::Fpvos, true), ..home(vec![part("fpvos", vec![])]) };
        assert_eq!(list(&h).rows[2].state, "Hidden on Home");
        assert_eq!(press_one(&h, 0, Source::Fpvos, ON_HOME, Key::Ok), [Wish::Keep(Box::default())]);
    }

    #[test]
    fn the_analog_program_is_a_choice_of_two() {
        let both = home(vec![part("analog", vec![]), part("twotoz_analog", vec![])]);
        let one_of = home(vec![part("twotoz_analog", vec![])]);
        assert!(labels(&one(&both, &both.parts.list[0], Source::Analog)).contains(&"Receiver software".into()));
        assert!(!labels(&one(&one_of, &one_of.parts.list[0], Source::Analog)).contains(&"Receiver software".into()));
        assert_eq!(source_of(&one_of.parts.list[0]), Some(Source::Analog));
    }

    #[test]
    fn what_the_down_panel_has_too() {
        let mut h =
            home(vec![part("analog", vec![choice("picture_shape", "4:3", &["4:3"])]), part("open_ofdm", vec![choice("look", "Vivid", &["Vivid", "Custom"])])]);
        let page = one(&h, &h.parts.list[0], Source::Analog);
        let brighter = press_one(&h, 0, Source::Analog, id(&page, "Brightness"), Key::Right);
        assert_eq!(brighter, [Wish::Tones(Tones::default().step(0, 1))]);
        assert_eq!(press_one(&h, 0, Source::Analog, id(&page, "Camera preset"), Key::Left), [Wish::Tones(Tones::default().turn(false))]);
        assert_eq!(press_one(&h, 0, Source::Analog, RESET, Key::Ok), [], "nothing to reset");
        // a preset becomes the user's own look, from what is seen
        let page = one(&h, &h.parts.list[1], Source::Hdzero);
        let contrast = id(&page, "Contrast");
        let vivid = look::Look::preset("Vivid").unwrap();
        let custom = Wish::Set(1, vec![("look".into(), "Custom".into())]);
        assert_eq!(press_one(&h, 1, Source::Hdzero, contrast, Key::Right), [Wish::OwnLook(vivid.step(1, 1)), custom]);
        h.parts.list[1].fields[0].value = "Custom".into();
        assert_eq!(press_one(&h, 1, Source::Hdzero, contrast, Key::Left), [Wish::OwnLook(look::Look::default().step(1, -1))]);
    }

    #[test]
    fn auto_record_of_all_and_of_one() {
        let before = choice("rec_start", "Automatic", &["Switch or button", "Automatic"]);
        let mut h = home(vec![part("open_ofdm", vec![before]), part("analog", vec![])]);
        let said = |h: &Home, i: usize, source| {
            let page = one(h, &h.parts.list[i], source);
            let row = page.rows.iter().find(|r| r.id == OWN_RECORD).unwrap();
            (row.value.to_string(), if row.state.is_empty() { &row.help } else { &row.state }.to_string())
        };
        assert!(!labels(&one(&h, &h.parts.list[0], Source::Hdzero)).contains(&"rec_start".into()), "Home has it");
        assert_eq!((said(&h, 0, Source::Hdzero).0.as_str(), list(&h).rows.last().unwrap().id), ("All receivers: Off", RECORD));
        let [Wish::Keep(f)] = &press_list(&h, RECORD, Key::Left)[..] else { panic!() };
        h.fleet = (**f).clone();
        assert_eq!(said(&h, 0, Source::Hdzero), ("All receivers: While armed".into(), "DISARMED in FC OSD required".into()));
        assert_eq!(said(&h, 1, Source::Analog).1, "While armed not available: with video");
        let [Wish::Keep(f)] = &press_one(&h, 0, Source::Hdzero, OWN_RECORD, Key::Right)[..] else { panic!() };
        h.fleet = (**f).clone();
        assert_eq!((said(&h, 0, Source::Hdzero).0.as_str(), said(&h, 1, Source::Analog).0.as_str()), ("Off", "All receivers: While armed"));
    }
}
