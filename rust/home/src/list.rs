//! Every page that is a title and rows: which module makes it, and the joystick on it.

use home_ui::{Canvas, Key};

use crate::field::Slide;
use crate::home::{Home, Nav, Place, Wish};
use crate::power::Do;
use crate::recordings::{self, View};
use crate::rows::{self, Page};
use crate::services::Services;
use crate::settings::Group;
use crate::{
    adding, advanced, afresh, aircraft, backdrop, board, dji_page, downloads, general, group, log_page, osd_page, photo, plugins, power, press_word,
    receiver_pages, region_page, sections, service_page, settings, status, streaming_page, system, tile, transmitter_pages,
};

mod flat;

pub use flat::stands;
pub(crate) use flat::{only_page, page, press};

fn group_of(at: usize) -> Group {
    match at {
        0 => Group::Display,
        1 => Group::Sound,
        _ => Group::Recordings,
    }
}

fn asked(at: usize) -> Option<Do> {
    i32::try_from(at).ok().and_then(Do::from_number)
}

pub(crate) fn gone<'a>() -> Page<'a> {
    Page::new("Not available", "")
}

/// As its module makes it, before the pages below it with only one row are taken in (flat.rs)
fn plain_page<'a>(h: &'a Home, nav: &Nav) -> Page<'a> {
    let mut page = own_page(h, nav);
    afresh::complete(h, nav, &mut page);
    page
}

fn own_page<'a>(h: &'a Home, nav: &Nav) -> Page<'a> {
    let at = nav.at;
    match nav.place {
        Place::Receivers => receiver_pages::list(h),
        Place::Sharing => settings::sharing(h),
        Place::Drone => settings::drone(h),
        Place::Group => group::page(h, group_of(at)),
        Place::Part => h.parts.list.get(at).map_or_else(gone, |p| match receiver_pages::source_of(p) {
            Some(source) => receiver_pages::one(h, p, source),
            None => settings::part(p),
        }),
        Place::Service => {
            let s = h.services.list.get(at);
            let mut page = service_page::covered(s, &h.uncovered);
            page.rows.extend(transmitter_pages::rows(h, s));
            if streaming_page::is_it(s) {
                streaming_page::complete(h, s, &mut page);
            }
            if downloads::is_web(s) {
                downloads::warn(h, &mut page, service_page::SWITCH);
            }
            page
        }
        Place::Status => status::page(h),
        Place::System => system::page(h),
        Place::General => general::page(h),
        Place::About => system::about(h),
        Place::Logs => log_page::page(h),
        Place::Log => h.logs.lines.get(at).map_or_else(gone, log_page::line),
        Place::Power => power::page(h),
        Place::Sure => asked(at).map_or_else(gone, |what| power::sure(h, what)),
        Place::Clip => {
            let mut page = recordings::page(&h.card, View::One(at));
            downloads::warn(h, &mut page, recordings::SHARE);
            page
        }
        Place::ClipDelete => recordings::page(&h.card, View::Sure(at)),
        Place::Add => aircraft::add(h),
        Place::Craft => aircraft::craft(h),
        Place::Delete => aircraft::delete(h),
        Place::Picture => photo::page(h),
        Place::Tile => tile::page(h, at),
        Place::Osd => osd_page::page(h, at),
        Place::DjiSettings => dji_page::settings(h),
        Place::Radio => transmitter_pages::one(h, at),
        Place::RadioDelete => transmitter_pages::delete(at),
        Place::RadioKey => transmitter_pages::key(h),
        Place::Background => backdrop::page(h),
        Place::New => adding::page(h),
        Place::Current => adding::current(h),
        Place::Region => region_page::page(h),
        Place::RegionAsk => region_page::ask(h, at),
        Place::Advanced => advanced::page(h, at),
        Place::Plugins => plugins::page(h),
        Place::Afresh => afresh::ask(h, at),
        _ => gone(),
    }
}

/// Of a service's rows: the answers to its question, as the firewall's
const ANSWER: &str = "ask.";

/// Whether the page is a question: any with a row "Cancel" is one, and a service's with a question of its own
pub fn asks(h: &Home, nav: &Nav) -> bool {
    page(h, nav).asks() || service_asks(&h.services, nav.place, nav.at)
}

/// The question comes and goes by itself, on the page that is open
pub fn service_asks(services: &Services, place: Place, at: usize) -> bool {
    services.list.get(at).is_some_and(|s| place == Place::Service && s.rows.iter().any(|r| r.id.starts_with(ANSWER)))
}

fn plain_press(h: &Home, nav: &Nav, id: i32, key: Key) -> Vec<Wish> {
    afresh::press(h, nav, id, key).unwrap_or_else(|| own_press(h, nav, id, key))
}

fn own_press(h: &Home, nav: &Nav, id: i32, key: Key) -> Vec<Wish> {
    let at = nav.at;
    let card = |view| recordings::press(view, id, key).map(Wish::Card).into_iter().collect();
    match nav.place {
        Place::Receivers => receiver_pages::press_list(h, id, key),
        Place::Sharing => settings::press_sharing(h, id, key),
        Place::Drone => settings::press_drone(h, id, key),
        Place::Group => group::press(h, group_of(at), id, key),
        Place::Part => match h.parts.list.get(at).and_then(receiver_pages::source_of) {
            Some(source) => receiver_pages::press_one(h, at, source, id, key),
            None => settings::press_part(h, at, id, key),
        },
        Place::Service => {
            let s = h.services.list.get(at);
            let more = streaming_page::is_it(s).then(|| streaming_page::press(h, id, key == Key::Ok)).flatten();
            more.or_else(|| transmitter_pages::press_row(h, s, id, key)).unwrap_or_else(|| service_page::press(s, id, key))
        }
        Place::Status => status::press(h, id, key),
        Place::System => system::press(h, id, key),
        Place::General => general::press(h, id, key),
        Place::About | Place::Log => vec![],
        Place::Logs => log_page::press(h, id, key),
        Place::Power => power::press(id, key),
        Place::Sure => asked(at).map_or(vec![], |what| power::press_sure(what, id, key)),
        Place::Clip => card(View::One(at)),
        Place::ClipDelete => card(View::Sure(at)),
        Place::Tile => tile::press(h, at, id, key),
        Place::Add => aircraft::press_add(h, id, key),
        Place::Craft => aircraft::press_craft(h, id, key),
        Place::Osd => osd_page::press(h, at, id, key),
        Place::DjiSettings => dji_page::press_settings(h, id, key),
        Place::Radio => transmitter_pages::press_one(h, at, id, key),
        Place::RadioDelete => transmitter_pages::press_delete(h, at, id, key),
        Place::RadioKey => transmitter_pages::press_key(h, id, key),
        Place::Background => backdrop::press(h, id, key),
        Place::Picture => photo::press(h, id, key),
        Place::Delete => aircraft::press_delete(h, id, key),
        Place::New => adding::press(h, id, key),
        Place::Current => adding::press_current(h, id, key),
        Place::Region => region_page::press(h, id, key),
        Place::RegionAsk => region_page::press_ask(h, at, id, key),
        Place::Advanced => advanced::press(h, at, id, key),
        Place::Plugins => plugins::press(h, id, key),
        Place::Afresh => afresh::press_ask(h, at, id, key),
        _ => vec![],
    }
}

/// Back goes where it was opened; the pages of the aircraft have their own order
fn back(place: Place) -> Vec<Wish> {
    match place {
        Place::Picture => photo::back(),
        _ => aircraft::back(place),
    }
}

/// Whether the joystick was on somebody who watches
fn left_viewer(h: &Home, nav: &Nav, id: i32) -> bool {
    nav.place == Place::Service && streaming_page::is_it(h.services.list.get(nav.at)) && streaming_page::is_viewer(id)
}

/// The page as it is now. Rows come and go by themselves: the joystick stays on what it was on
fn make<'a>(h: &'a Home, nav: &mut Nav) -> Page<'a> {
    let mut page = page(h, nav);
    if let Some((_, id)) = nav.held.filter(|(place, _)| *place == nav.place) {
        if page.rows.get(nav.sel).is_none_or(|r| r.id != id) {
            let gone = || if left_viewer(h, nav, id) { streaming_page::behind_viewers(&page) } else { None };
            // "Switch off" goes with its own press: the joystick goes to the switch, not to whatever stands there now
            let gone_off = nav.place == Place::Service && id == service_page::OFF;
            let at = |id| page.rows.iter().position(|r| r.id == id);
            nav.sel = at(id).or_else(|| at(service_page::SWITCH).filter(|_| gone_off)).or_else(gone).unwrap_or(nav.sel);
        }
    }
    if nav.rail && sections::is_one(nav) {
        nav.sel = 0;
    }
    nav.sel = nav.sel.min(page.rows.len().saturating_sub(1));
    let press = page.rows.get(nav.sel).map_or("", |row| press_word::word(h, nav, row));
    sections::put(&mut page, nav, press);
    page
}

/// `notice`: what Home has to say
pub fn draw(c: &mut impl Canvas, h: &Home, nav: &mut Nav, notice: &str) {
    let page = make(h, nav);
    let id = page.rows.get(nav.sel).map_or(0, |r| r.id);
    // a log goes on: its lines are not what they were
    nav.held = (id != 0 && nav.place != Place::Logs).then_some((nav.place, id));
    let section = sections::is_one(nav);
    rows::draw(c, &page, (!section || !nav.rail).then_some(nav.sel), notice);
    sections::draw(c, h, nav);
    if nav.place == Place::Status {
        board::draw(c, h, page.x, page.w);
    }
    if nav.place == Place::Picture {
        photo::draw_beside(c, h);
    }
}

/// For the walk through the pages from a computer: the title, the row in focus and what it is, how many rows, and how many of them are
/// seen at once
pub fn tells(h: &Home, nav: &Nav) -> (String, String, i32, usize, usize) {
    let mut nav = nav.clone();
    let page = make(h, &mut nav);
    let row = page.rows.get(nav.sel);
    let label = row.and_then(|r| r.label.as_deref()).unwrap_or_default().to_owned();
    (page.title.to_string(), label, row.map_or(0, |r| r.id), page.rows.len(), rows::seen_at_once(&page))
}

/// Whether this direction goes on by itself while it is held. Not at the end, and never for what opens or leaves
pub fn goes_on(h: &Home, nav: &mut Nav, key: Key) -> bool {
    let page = make(h, nav);
    if nav.rail && sections::is_one(nav) {
        return sections::goes_on(h, nav, key);
    }
    match key {
        Key::Up => nav.sel > 0,
        Key::Down => nav.sel + 1 < page.rows.len(),
        _ => page.rows.get(nav.sel).is_some_and(|r| r.slide.is_some()),
    }
}

/// Whether nothing is above what the joystick is on. Never on a question
pub fn is_at_top(h: &Home, nav: &Nav) -> bool {
    let is_top = if nav.rail && sections::is_one(nav) { !sections::goes_on(h, nav, Key::Up) } else { nav.sel == 0 };
    is_top && !asks(h, nav)
}

/// Left and Right change a number of many steps there
pub fn is_fine(h: &Home, nav: &mut Nav) -> bool {
    let page = make(h, nav);
    !nav.rail && page.rows.get(nav.sel).and_then(|r| r.slide).is_some_and(Slide::is_fine)
}

pub fn key(h: &Home, nav: &mut Nav, key: Key) -> Vec<Wish> {
    let page = make(h, nav);
    // the press was for somebody who has gone meanwhile
    let was = nav.held.filter(|(place, id)| *place == nav.place && left_viewer(h, nav, *id));
    if key == Key::Ok && was.is_some_and(|(_, id)| page.rows.get(nav.sel).is_some_and(|r| r.id != id)) {
        return vec![];
    }
    nav.held = None;
    let fresh = std::mem::take(&mut nav.fresh);
    let row = page.rows.get(nav.sel);
    if let Some(wishes) = sections::key(h, nav, row, fresh, key) {
        return wishes;
    }
    match (key, row) {
        (Key::Up, _) => nav.sel = nav.sel.saturating_sub(1),
        (Key::Down, _) if nav.sel + 1 < page.rows.len() => nav.sel += 1,
        (Key::Back, _) => return back(nav.place),
        (Key::Ok | Key::Left | Key::Right, Some(row)) => return press(h, nav, row.id, key),
        _ => {}
    }
    vec![]
}

#[cfg(test)]
mod flat_test;
#[cfg(test)]
mod press_test;
#[cfg(test)]
pub(crate) mod reach_test;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::parse;
    use crate::services::Service;
    use home_ui::{Edge, Font};

    fn at(place: Place) -> Nav {
        Nav { place, ..Nav::default() }
    }

    #[test]
    fn the_joystick_stays_on_what_it_was_on() {
        let mut h = Home { fleet: parse("craft=none||a\ncraft=none||b\n"), ..Home::default() };
        // Move, Edit, Remove
        let mut nav = Nav { sel: 2, held: Some((Place::Tile, 3)), ..at(Place::Tile) };
        make(&h, &mut nav);
        assert_eq!(nav.sel, 2);
        nav.held = Some((Place::Tile, 2));
        make(&h, &mut nav);
        assert_eq!(nav.sel, 1);
        // with one drone there is nothing to move
        h.fleet.crafts.pop();
        (nav.sel, nav.held) = (9, Some((Place::Tile, 2)));
        make(&h, &mut nav);
        assert_eq!(nav.sel, 0);
    }

    /// A second press of the joystick must not act on the setting that was above it
    #[test]
    fn after_switch_off_the_joystick_is_on_the_switch() {
        use crate::{field::Field, services::Phase};
        let field = Field { key: "a".into(), label: "a".into(), ..Field::default() };
        let failed = Service { id: "web".into(), phase: Phase::Failed, power_on: Some(true), fields: vec![field], ..Service::default() };
        let of = |s| Home { services: Services { list: vec![s], seen: true, there: true, ..Services::default() }, ..Home::default() };
        let h = of(failed.clone());
        let last = page(&h, &at(Place::Service)).rows.len() - 1;
        let mut nav = Nav { sel: last, held: Some((Place::Service, service_page::OFF)), ..at(Place::Service) };
        assert_eq!(make(&h, &mut nav).rows[nav.sel].id, service_page::OFF);
        let h = of(Service { phase: Phase::Off, ..failed });
        assert_eq!(make(&h, &mut nav).rows[nav.sel].id, service_page::SWITCH);
    }

    /// All that is written on a page
    #[derive(Default)]
    struct Words(Vec<String>);

    impl Canvas for Words {
        fn rect(&mut self, _: i32, _: i32, _: i32, _: i32, _: i32, _: u32) {}
        fn outline(&mut self, _: i32, _: i32, _: i32, _: i32, _: Edge, _: u32) {}
        fn text(&mut self, _: Font, _: i32, _: i32, text: &str, _: u32) {
            self.0.push(text.into());
        }
        fn text_width(&mut self, _: Font, _: &str) -> i32 {
            0
        }
        fn line_height(&mut self, _: Font) -> i32 {
            0
        }
        fn wipe(&mut self, _: [i32; 4]) {}
        fn paint(&mut self, _: u64, _: [i32; 4], _: home_ui::Pixels) {}
    }

    /// What is not installed is not shown
    #[test]
    fn what_is_not_in_the_load_is_not_shown() {
        use crate::clips::Clip;
        use crate::first::{self, Focus, Line};
        use crate::movie::{Movie, State};
        use crate::parts::Parts;
        use crate::services::Services;
        let clips = [Clip { name: "OpenOFDM/OFDM_1.cells".into(), when: 1, bytes: 1, parts: 1 }];
        let movies = [Movie { state: State::Good, ..Movie::default() }];
        let network = Service { id: "network".into(), name: "Network".into(), ..Service::default() };
        // a bare load: of all receivers, services and parts only Network. One receiver was hidden, too
        let h = Home {
            fleet: parse("craft=none||quad\n").hiding(crate::channels::Source::Hdzero, true),
            craft: Some(0),
            parts: Parts { known: true, ..Parts::default() },
            services: Services { list: vec![network], seen: true, there: true, ..Services::default() },
            card: recordings::Card { clips: &clips, movies: &movies, total: 1, no_maker: true, ..recordings::Card::default() },
            ..Home::default()
        };
        // these are about one of a list that is empty here, or opened from the page of a receiver that is not there
        let none = [Place::Part, Place::Log, Place::Tile, Place::Region, Place::RegionAsk, Place::Advanced, Place::Plugins, Place::Afresh];
        let mut words = Words::default();
        for place in Place::LISTS.into_iter().filter(|p| !none.contains(p)) {
            let all = match place {
                Place::Group => 0..3,
                Place::Sure => 1..5,
                _ => 0..1,
            };
            for at in all {
                let page = page(&h, &Nav { at, ..self::at(place) });
                words.0.push(page.title.to_string());
                words.0.extend(
                    page.rows
                        .iter()
                        .flat_map(|r| [r.label.as_deref().unwrap_or_default().into(), r.help.to_string(), r.state.to_string(), r.value.to_string()]),
                );
            }
        }
        for line in [Line::Top, Line::Craft, Line::Receiver, Line::Clip] {
            (0..4).for_each(|at| first::draw(&mut words, &h, Focus { line, at, ..Focus::default() }, "", None));
        }
        assert!(words.0.iter().any(|w| w == "Receivers") && words.0.len() > 100, "{:?}", words.0);
        for said in ["not installed", "left out of what", "not loaded", "not available", "cannot receive", "make a normal video"] {
            assert!(!words.0.iter().any(|w| w.to_lowercase().contains(said)), "{said}: {:?}", words.0);
        }
        for name in ["Analog", "fpvOS", "HDZero", "HDZero on Home", "PC display", "Analog receiver", "ELRS Backpack", "Web page"] {
            assert!(!words.0.iter().any(|w| w == name), "{name}");
        }
    }

    /// It has none. The headings of its rows stay
    #[test]
    fn the_first_page_has_no_title() {
        let mut words = Words::default();
        crate::first::draw(&mut words, &Home::default(), crate::first::Focus::default(), "", None);
        assert!(words.0.iter().any(|w| w == "My drones") && !words.0.iter().any(|w| w == "Home"), "{:?}", words.0);
    }

    #[test]
    fn what_is_told_of_a_page() {
        let h = Home { fleet: parse("craft=none||a\ncraft=none||b\n"), ..Home::default() };
        let nav = Nav { sel: 2, ..at(Place::Tile) };
        let (title, label, id, rows, seen) = tells(&h, &nav);
        assert_eq!((&*title, &*label, id, rows, seen), ("a", "Remove", 3, 3, 9));
        assert_eq!(nav.sel, 2);
    }

    #[test]
    fn the_sections() {
        let h = Home { on_status: vec![(20, "Web page".into()), (21, "SMB share".into())], ..Home::default() };
        let mut nav = Nav { rail: true, depth: 1, base: 1, ..at(Place::Status) };
        assert_eq!(key(&h, &mut nav, Key::Up), [], "its upper edge");
        assert_eq!(key(&h, &mut nav, Key::Right), []);
        assert!(!nav.rail);
        key(&h, &mut nav, Key::Down);
        assert_eq!((nav.sel, key(&h, &mut nav, Key::Back), nav.rail, nav.sel), (1, vec![], true, 0));
        nav.depth = 3;
        assert_eq!((key(&h, &mut nav, Key::Back), nav.depth), (vec![Wish::Leave], 1));
        // opened from a row of another page
        let mut nav = Nav { depth: 2, base: 1, ..at(Place::Logs) };
        assert_eq!(key(&h, &mut nav, Key::Back), [Wish::Leave]);
    }

    /// Drone Setup is there only with something in it, and is the page of Betaflight setup when that is all
    #[test]
    fn the_sections_for_a_drone() {
        let mut h = Home::default();
        let mut nav = Nav { rail: true, ..at(Place::Receivers) };
        nav = Nav { at: 2, ..nav };
        nav.place = Place::Group;
        assert_eq!(key(&h, &mut nav, Key::Down), [Wish::Section(Place::General, 0)]);
        h.services.list = vec![Service { id: "betaflight".into(), ..Service::default() }];
        assert_eq!(key(&h, &mut nav, Key::Down), [Wish::Section(Place::Service, 0)]);
        nav = Nav { place: Place::Service, at: 0, depth: 1, base: 1, root: Some((Place::Service, 0)), ..nav };
        assert_eq!((key(&h, &mut nav, Key::Up), key(&h, &mut nav, Key::Down)), (vec![Wish::Section(Place::Group, 2)], vec![Wish::Section(Place::General, 0)]));
        nav.place = Place::Status;
        assert_eq!(key(&h, &mut nav, Key::Up), []);
    }

    #[test]
    fn what_goes_on() {
        let h = Home { fleet: parse("craft=none||a\ncraft=none||b\n"), ..Home::default() };
        let mut nav = at(Place::Tile);
        let mut all = |sel, keys: [Key; 3]| {
            nav.sel = sel;
            keys.map(|k| goes_on(&h, &mut nav, k))
        };
        assert_eq!(all(0, [Key::Up, Key::Down, Key::Right]), [false, true, false]);
        assert_eq!(all(2, [Key::Up, Key::Down, Key::Left]), [true, false, false]);
        let mut rail = Nav { rail: true, ..at(Place::Status) };
        assert_eq!([Key::Up, Key::Down, Key::Right].map(|k| goes_on(&h, &mut rail, k)), [false, true, false]);
    }

    #[test]
    fn left_changes_what_turns() {
        let h = Home::default();
        let last = Nav { sel: page(&h, &at(Place::Receivers)).rows.len() - 1, ..at(Place::Receivers) };
        let mut nav = last.clone();
        assert!(matches!(&key(&h, &mut nav, Key::Left)[..], [Wish::Keep(f)] if f.record != h.fleet.record));
        // on the way in: nothing is changed
        nav = Nav { fresh: true, ..last };
        assert_eq!((key(&h, &mut nav, Key::Left), nav.rail), (vec![], true));
    }
}
