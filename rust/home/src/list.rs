//! Every page that is a title and rows: which module makes it, and the joystick on it.

use home_ui::{Canvas, Key};

use crate::home::{Home, Nav, Place, Wish};
use crate::power::Do;
use crate::recordings::{self, View};
use crate::rows::{self, Page};
use crate::settings::Group;
use crate::{
    adding, aircraft, backdrop, board, controls, dji_page, general, group, log_page, osd_page, power, press_word, receiver_pages, sections, service_page,
    settings, status, system, tile, transmitter_pages,
};

fn group_of(at: usize) -> Group {
    match at {
        0 => Group::Display,
        1 => Group::Sound,
        _ => Group::Recordings,
    }
}

fn asked(at: usize) -> Do {
    i32::try_from(at).ok().and_then(Do::from_number).unwrap_or(Do::Restart)
}

pub(crate) fn gone<'a>() -> Page<'a> {
    Page::new("Not available", "")
}

pub(crate) fn page<'a>(h: &'a Home, nav: &Nav) -> Page<'a> {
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
            let mut page = service_page::page(s);
            page.rows.extend(transmitter_pages::rows(h, s));
            page
        }
        Place::Status => status::page(h),
        Place::System => system::page(h),
        Place::General => general::page(h),
        Place::About => system::about(h),
        Place::Logs => log_page::page(h),
        Place::Log => h.logs.lines.get(at).map_or_else(gone, log_page::line),
        Place::Power => power::page(h),
        Place::Sure => power::sure(h, asked(at)),
        Place::Clip => recordings::page(&h.card, View::One(at)),
        Place::ClipDelete => recordings::page(&h.card, View::Sure(at)),
        Place::Add => aircraft::add(h),
        Place::Craft => aircraft::craft(h),
        Place::Delete => aircraft::delete(h),
        Place::Tile => tile::page(h, at),
        Place::Osd => osd_page::page(h, at),
        Place::DjiSettings => dji_page::settings(h),
        Place::Radio => transmitter_pages::one(h, at),
        Place::RadioDelete => transmitter_pages::delete(at),
        Place::RadioKey => transmitter_pages::key(h),
        Place::Background => backdrop::page(h),
        Place::Controls => controls::page(h),
        Place::New => adding::page(h),
        Place::Current => adding::current(h),
        _ => gone(),
    }
}

pub(crate) fn press(h: &Home, nav: &Nav, id: i32, key: Key) -> Vec<Wish> {
    let at = nav.at;
    let card = |view| recordings::press(&h.card, view, id, key).map(Wish::Card).into_iter().collect();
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
            transmitter_pages::press_row(h, s, id, key).unwrap_or_else(|| service_page::press(s, id, key))
        }
        Place::Status => status::press(h, id, key),
        Place::System => system::press(h, id, key),
        Place::General => general::press(h, id, key),
        Place::About | Place::Log => vec![],
        Place::Logs => log_page::press(h, id, key),
        Place::Power => power::press(id, key),
        Place::Sure => power::press_sure(asked(at), id, key),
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
        Place::Controls => controls::press(h, id, key),
        Place::Delete => aircraft::press_delete(h, id, key),
        Place::New => adding::press(h, id, key),
        Place::Current => adding::press_current(h, id, key),
        _ => vec![],
    }
}

/// Back goes where it was opened; the pages of the aircraft have their own order
fn back(place: Place) -> Vec<Wish> {
    aircraft::back(place)
}

/// The page as it is now. Rows come and go by themselves: the joystick stays on what it was on
fn make<'a>(h: &'a Home, nav: &mut Nav) -> Page<'a> {
    let mut page = page(h, nav);
    if let Some((_, id)) = nav.held.filter(|(place, _)| *place == nav.place) {
        if page.rows.get(nav.sel).is_none_or(|r| r.id != id) {
            nav.sel = page.rows.iter().position(|r| r.id == id).unwrap_or(nav.sel);
        }
    }
    if nav.rail && sections::now(nav.place, nav.at).is_some() {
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
    let section = sections::now(nav.place, nav.at).is_some();
    rows::draw(c, &page, (!section || !nav.rail).then_some(nav.sel), notice);
    sections::draw(c, h, nav);
    if nav.place == Place::Status {
        board::draw(c, h, page.x, page.w);
    }
}

/// For the walk through the pages from a computer: the title, the row in focus and what it is, how many rows, and how many of them are
/// seen at once
pub fn tells(h: &Home, nav: &Nav) -> (String, String, i32, usize, usize) {
    let page = make(h, &mut nav.clone());
    let row = page.rows.get(nav.sel);
    let label = row.and_then(|r| r.label.as_deref()).unwrap_or_default().to_owned();
    (page.title.to_string(), label, row.map_or(0, |r| r.id), page.rows.len(), rows::seen_at_once(&page))
}

/// Whether this direction goes on by itself while it is held. Not at the end, and never for what opens or leaves
pub fn goes_on(h: &Home, nav: &mut Nav, key: Key) -> bool {
    let page = make(h, nav);
    if nav.rail && sections::now(nav.place, nav.at).is_some() {
        return sections::goes_on(h, nav, key);
    }
    match key {
        Key::Up => nav.sel > 0,
        Key::Down => nav.sel + 1 < page.rows.len(),
        _ => page.rows.get(nav.sel).is_some_and(|r| r.slide.is_some()),
    }
}

pub fn key(h: &Home, nav: &mut Nav, key: Key) -> Vec<Wish> {
    let page = make(h, nav);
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
        fn paint(&mut self, _: i32, _: i32, _: i32, _: i32, _: &dyn Fn(i32, i32, u32) -> u32) {}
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
        // these are about one of a list that is empty here
        let none = [Place::Part, Place::Log, Place::Tile];
        let mut words = Words::default();
        for place in Place::LISTS.into_iter().filter(|p| !none.contains(p)) {
            for at in 0..if place == Place::Group { 3 } else { 1 } {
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
            (0..4).for_each(|at| first::draw(&mut words, &h, Focus { line, at, ..Focus::default() }, "", 0));
        }
        assert!(words.0.iter().any(|w| w == "Receivers") && words.0.len() > 100, "{:?}", words.0);
        for said in ["not installed", "left out of what", "not loaded", "not available", "cannot receive", "make a normal video"] {
            assert!(!words.0.iter().any(|w| w.to_lowercase().contains(said)), "{said}: {:?}", words.0);
        }
        for name in ["Analog", "fpvOS", "HDZero", "HDZero on Home", "PC display", "Front camera FOV", "Analog receiver", "ELRS Backpack", "Web page"] {
            assert!(!words.0.iter().any(|w| w == name), "{name}");
        }
    }

    /// It has none. The headings of its rows stay
    #[test]
    fn the_first_page_has_no_title() {
        let mut words = Words::default();
        crate::first::draw(&mut words, &Home::default(), crate::first::Focus::default(), "", 0);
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
        let h = Home::default();
        let mut nav = Nav { rail: true, depth: 1, base: 1, ..at(Place::Status) };
        assert_eq!(key(&h, &mut nav, Key::Up), [Wish::Section(Place::Power, 0)]);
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

    /// Drone Setup is there only with something in it
    #[test]
    fn the_sections_for_a_drone() {
        let mut h = Home::default();
        let mut nav = Nav { rail: true, ..at(Place::Receivers) };
        nav = Nav { at: 2, ..nav };
        nav.place = Place::Group;
        assert_eq!(key(&h, &mut nav, Key::Down), [Wish::Section(Place::General, 0)]);
        h.services.list = vec![Service { id: "betaflight".into(), ..Service::default() }];
        assert_eq!(key(&h, &mut nav, Key::Down), [Wish::Section(Place::Drone, 0)]);
        nav.place = Place::Drone;
        assert_eq!((key(&h, &mut nav, Key::Up), key(&h, &mut nav, Key::Down)), (vec![Wish::Section(Place::Group, 2)], vec![Wish::Section(Place::General, 0)]));
        nav.place = Place::Status;
        assert_eq!(key(&h, &mut nav, Key::Up), [Wish::Section(Place::Power, 0)]);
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
