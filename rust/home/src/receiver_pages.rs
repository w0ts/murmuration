//! Settings, Receivers: the OSD of all of them; a row for each receiver that is there; ELRS Backpack, which is none and is treated as one
//! nowhere else; last "Auto-record" for all, so that a press too many on the way in changes nothing. A
//! receiver's own page has everything of it in one place: its part's settings, what its Down panel has beside them, and what the goggles
//! show over its picture.
//! No receiver starts from here: that is Home's. Only "Search for fpvOS" listens for some seconds.

use home_ui::Key;

use crate::advanced;
use crate::auto_record::{self, Backpack, When};
use crate::channels::Source;
use crate::field::{Field, Slide};
use crate::fleet::Fleet;
use crate::home::{Home, Place, Wish};
use crate::look;
use crate::osd_page;
use crate::osd_set::RECEIVERS;
use crate::own_set::{self, What};
use crate::parts::Part;
use crate::region_page;
use crate::rows::{Page, Row};
use crate::settings;
use crate::slot::Is;
use crate::start_on;
use crate::tile;
use crate::tones::{self, Tones};

// ---- the list ----

const RECORD: i32 = 11;
const OSD: i32 = 12;
const ORDER: [Source; 4] = [Source::Dji, Source::Analog, Source::Fpvos, Source::Hdzero];

/// The part that receives it now. `None`: nothing of it is in what is loaded
fn part_for(h: &Home, source: Source) -> Option<usize> {
    h.parts.place(h.engine(source)?)
}

/// The receiver that a part is
pub fn source_of(p: &Part) -> Option<Source> {
    Source::from_id(&p.id).filter(|s| *s != Source::Dji)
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
    page.rows.push(record_all(h, RECORD));
    page
}

pub fn press_list(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    if id == RECORD {
        return press_record_all(h, key);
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

fn record_all(h: &Home, id: i32) -> Row<'static> {
    let all = h.fleet.record.all;
    Row::new(id, "Auto-record, all receivers").state(needs_all(h, all)).value(all.said()).turns(true)
}

pub fn press_record_all(h: &Home, key: Key) -> Vec<Wish> {
    vec![Wish::Keep(Box::new(Fleet { record: auto_record::turn_all(h.fleet.record, key, h.backpack), ..h.fleet.clone() }))]
}

/// The same setting where the recordings are: whether there is a card for them, and which receivers have a value of their own
pub fn record_with_card(h: &Home, id: i32) -> Row<'static> {
    let row = record_all(h, id);
    let card = match h.slot.is {
        Is::Missing | Is::Shut | Is::AtTheComputer => h.slot.why(),
        Is::Ready | Is::Looks | Is::LetGo => String::new(),
    };
    let record = h.fleet.record;
    let own = |s: &Source| {
        let shown = record.own[*s as usize].map(|own| shown(h, *s, own))?;
        (shown != record.all.said()).then(|| format!("{}: {shown}", s.about().name))
    };
    let others: Vec<_> = ORDER.iter().filter(|s| **s != Source::Dji && part_for(h, **s).is_some()).filter_map(own).collect();
    let help = row.state.clone();
    row.help(help).state(if card.is_empty() { others.join(", ") } else { card })
}

/// What "Auto-record" depends on, or when it ends
fn needs(when: When, backpack: Backpack) -> &'static str {
    match when {
        When::Video if backpack != Backpack::Off => "Analog with Backpack: while armed",
        When::Armed if backpack != Backpack::Off => "Analog: Backpack, others: DISARMED in FC OSD",
        When::Off => "",
        When::Video | When::Hand => "Stops 5 s after video loss",
        When::Armed => "No arm state: with video",
    }
}

/// The same for all receivers: of those that are there
fn needs_all(h: &Home, when: When) -> &'static str {
    let analog = h.engine(Source::Analog).is_some();
    let others = [Source::Fpvos, Source::Hdzero].into_iter().any(|s| h.engine(s).is_some());
    match when {
        When::Armed if !analog => "No DISARMED in FC OSD: with video",
        When::Armed if !others && h.backpack != Backpack::Off => "Backpack",
        When::Video if !analog => needs(when, Backpack::Off),
        _ => needs(when, h.backpack),
    }
}

/// With the Backpack on "With video" says what it does
fn shown(h: &Home, source: Source, when: When) -> &'static str {
    let when = if h.backpack.is_for(source) { h.fleet.record.with(source, Some(when)).of(source, h.backpack) } else { when };
    when.said()
}

fn record_row<'a>(h: &Home, source: Source) -> Row<'a> {
    let record = h.fleet.record;
    let (help, state) = match record.of(source, h.backpack) {
        When::Armed if h.backpack == Backpack::On(None) && h.backpack.is_for(source) => ("No arm state: with video", "Backpack: no arm state"),
        When::Armed if h.backpack.is_for(source) => ("Stops 5 s after disarm", "Backpack"),
        When::Armed if source != Source::Analog => ("No DISARMED in FC OSD: with video", ""),
        when => (needs(when, Backpack::Off), ""),
    };
    let value = match record.own[source as usize] {
        Some(own) => shown(h, source, own).into(),
        None => format!("All receivers: {}", shown(h, source, record.all)),
    };
    Row::new(OWN_RECORD, "Auto-record").help(help).state(state).value(value).turns(true)
}

// ---- one receiver ----

const ON_HOME: i32 = 2;
const OVER: i32 = 4;
const OWN_RECORD: i32 = 5;
const SEARCH: i32 = 6;
const REGION: i32 = 7;
const START_ON: i32 = 8;
const ADVANCED: i32 = 9;
const CAMERA: i32 = 10;
const TONE: i32 = 11;
const RESET: i32 = 14;
const LOOK: i32 = 20;
const LOOK_END: i32 = LOOK + look::ALL as i32;

/// The drone that is on, when this setting is one of its own
fn drone_of<'h>(h: &'h Home, source: Source, key: &str) -> Option<&'h str> {
    let is_on = h.receives().is_some_and(|c| c.source == source);
    let what = [What::Bandwidth, What::Picture].into_iter().find(|w| own_set::keys(source, *w).contains(&key))?;
    h.own_of(what).filter(|_| is_on)
}

/// Brightness, contrast and colour of the drone that is on, or of the camera in use
fn camera_rows<'a>(h: &Home) -> Vec<Row<'a>> {
    let t = &h.tones;
    let drone = h.own_of(What::Picture).filter(|_| t.own.is_some()).map(str::to_owned);
    let camera = t.camera + 1;
    let tone = |((id, label), v): ((i32, &'static str), i32)| {
        let value = if v == 0 { "0".into() } else { format!("{v:+}") };
        Row {
            slide: Some(Slide { now: v, min: -tones::MOST, max: tones::MOST, step: 1 }),
            ..Row::new(id, label).help(drone.clone().unwrap_or_else(|| format!("Camera preset {camera}"))).value(value).turns(true)
        }
    };
    let which = Row::new(CAMERA, "Camera preset").help("Separate image settings per camera").value(camera.to_string()).turns(true);
    let reset = Row::new(RESET, if drone.is_some() { "Reset image" } else { "Reset camera preset" }).help("Brightness, contrast, colour");
    drone.is_none().then_some(which).into_iter().chain((TONE..).zip(tones::LABELS).zip(t.now()).map(tone)).chain([reset]).collect()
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
        ("analog", "picture_shape") => camera_rows(h),
        ("open_ofdm", "look") => look_rows(look_of(h, f)),
        _ => vec![],
    }
}

/// `p`: its part, a receiver
pub fn one<'a>(h: &'a Home, p: &'a Part, source: Source) -> Page<'a> {
    let mut part = settings::part(p);
    part.rows.retain(|row| !settings::field_of(p, row.id).is_some_and(|f| advanced::holds(p, &f.key)));
    let mut page = Page { title: source.about().name.into(), rows: vec![], ..part };
    let on_home = if h.fleet.hidden[source as usize] { "Off" } else { "On" };
    page.rows.push(Row::new(ON_HOME, "Show on Home").value(on_home).turns(true));
    page.rows.extend(start_on::row(h, START_ON, source));
    page.rows.push(record_row(h, source));
    page.rows.extend(p.region.as_ref().map(|r| region_page::row(REGION, r)));
    let (logs, rows): (Vec<_>, Vec<_>) = part.rows.into_iter().partition(|r| settings::is_log(r.id));
    for row in rows {
        let field = settings::field_of(p, row.id);
        let more = field.map_or(vec![], |f| beside(h, p, f));
        let drone = field.and_then(|f| drone_of(h, source, &f.key));
        page.rows.push(if let Some(drone) = drone { row.state(drone) } else { row });
        page.rows.extend(more);
    }
    page.rows.extend(advanced::row(p, ADVANCED));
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
        START_ON => vec![Wish::Keep(Box::new(start_on::turned(&h.fleet, source)))],
        OWN_RECORD => vec![Wish::Keep(Box::new(Fleet { record: auto_record::turn_own(h.fleet.record, source, key, h.backpack), ..h.fleet.clone() }))],
        OVER if key != Key::Left => {
            let part = h.parts.list.get(at).map_or("", |p| &p.id);
            let signs = RECEIVERS.iter().position(|r| r.0 == source && r.1 == part);
            signs.map(|i| Wish::Enter(Place::Osd, i + 1)).into_iter().collect()
        }
        SEARCH if key == Key::Ok => vec![Wish::Look],
        ADVANCED if key != Key::Left => vec![Wish::Enter(Place::Advanced, at)],
        REGION if key != Key::Left => vec![Wish::Enter(Place::Region, 0)],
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

    /// A press is told by it
    #[test]
    fn every_row_has_its_own_number() {
        let ids = [ON_HOME, OVER, OWN_RECORD, SEARCH, REGION, START_ON, ADVANCED, CAMERA, TONE, TONE + 1, TONE + 2, RESET];
        for (i, id) in ids.iter().enumerate() {
            assert!(!ids[..i].contains(id) && *id < LOOK, "{id}");
        }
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
        assert_eq!((h.receives(), crate::sections::dot(&h, Place::Receivers, 0)), (None, None));
        h.services.list[1].phase = Phase::Failed;
        assert_eq!(crate::sections::dot(&h, Place::Receivers, 0), Some(crate::kit::BAD));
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

    /// Those for a weak picture are off as delivered: each has its row, on the goggles and on the web page
    #[test]
    fn analogs_filters_can_be_switched_on() {
        const KEYS: [&str; 2] = ["weak_recovery", "burst_filter"];
        let switch = |key: &str| Field { kind: Kind::Switch, key: key.into(), label: key.into(), value: "off".into(), live: true, ..Field::default() };
        let h = home(vec![part("analog", KEYS.map(switch).into())]);
        let page = one(&h, &h.parts.list[0], Source::Analog);
        let seen = crate::web::show(&h, crate::web::May::Sure, Place::Part, 0, "");
        for key in KEYS {
            let wish = Wish::Set(0, vec![(key.into(), "on".into())]);
            let is_there = seen.split("},{").any(|row| row.contains(&format!("\"{key}\"")) && row.contains("\"turn\":1"));
            assert!(is_there, "{key}: not on the web page: {seen}");
            assert_eq!(press_one(&h, 0, Source::Analog, id(&page, key), Key::Ok), [wish]);
        }
    }

    /// The page "Advanced" is behind one row, and what it holds is not here, too
    #[test]
    fn advanced_is_a_page_of_its_own() {
        let h = home(vec![part("analog", advanced::tests::fields().into_iter().chain([choice("click_filter", "Off", &["Off"])]).collect())]);
        let page = one(&h, &h.parts.list[0], Source::Analog);
        let all = labels(&page);
        assert!(
            all.contains(&"click_filter".into()) && !all.iter().any(|l| ["temporal_filter", "noise_level", "sharpness", "cross_colour"].contains(&&**l)),
            "{all:?}"
        );
        let press = |key| press_one(&h, 0, Source::Analog, id(&page, advanced::NAME), key);
        assert_eq!((press(Key::Ok), press(Key::Left)), (vec![Wish::Enter(Place::Advanced, 0)], vec![]));
        let without = home(vec![part("analog", vec![])]);
        assert!(!labels(&one(&without, &without.parts.list[0], Source::Analog)).contains(&advanced::NAME.into()));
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
        assert_eq!(said(&h, 0, Source::Hdzero), ("All receivers: While armed".into(), "No DISARMED in FC OSD: with video".into()));
        assert_eq!(said(&h, 1, Source::Analog).1, "No arm state: with video");
        let [Wish::Keep(f)] = &press_one(&h, 0, Source::Hdzero, OWN_RECORD, Key::Right)[..] else { panic!() };
        h.fleet = (**f).clone();
        assert_eq!((said(&h, 0, Source::Hdzero).0.as_str(), said(&h, 1, Source::Analog).0.as_str()), ("Off", "All receivers: While armed"));
        // the Backpack is on, and says something, or nothing
        h.fleet.record = auto_record::Choice { all: When::Video, ..Default::default() };
        let analog = |h: &Home| said(h, 1, Source::Analog);
        assert_eq!(analog(&h), ("All receivers: With video".into(), "Stops 5 s after video loss".into()));
        h.backpack = Backpack::On(Some(false));
        assert_eq!(analog(&h), ("All receivers: While armed".into(), "Backpack".into()));
        assert_eq!(said(&h, 0, Source::Hdzero), ("All receivers: With video".into(), "Stops 5 s after video loss".into()));
        assert_eq!((record_all(&h, 1).value, record_all(&h, 1).state), ("With video".into(), "Analog with Backpack: while armed".into()));
        h.backpack = Backpack::On(None);
        assert_eq!(analog(&h).1, "Backpack: no arm state");
        h.fleet.record = h.fleet.record.with(Source::Analog, Some(When::Video));
        assert_eq!((analog(&h).0.as_str(), record_with_card(&h, 1).state.contains("Analog: While armed")), ("While armed", true));
        let [Wish::Keep(f)] = &press_one(&h, 1, Source::Analog, OWN_RECORD, Key::Left)[..] else { panic!() };
        h.fleet = (**f).clone();
        assert_eq!(analog(&h), ("With video".into(), "Stops 5 s after video loss".into()), "by hand: it stays");
        h.backpack = Backpack::Off;
        assert_eq!(analog(&h).0, "With video");
    }
}
