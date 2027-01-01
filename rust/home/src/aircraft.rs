//! Aircraft to add, change or remove.

use home_ui::Key;

use crate::adding::is_full;
use crate::call::{self, name_of, printable};
use crate::channels::Source;
use crate::drone_rows::{self, Whose};
use crate::fleet::{unnamed, Craft, Fleet, NAME};
use crate::home::{Home, Place, Typed, Wish};
use crate::list::gone;
use crate::own_name::OwnName;
use crate::photo;
use crate::rows::{Page, Row};
use crate::scan::cut;
use crate::services::BACKPACK;
use crate::transmitter_pages;

const NAMED: i32 = 1;
const VIDEO: i32 = 2;
const CHANNEL: i32 = 3;
const FIRST: i32 = 4;
const REMOVE: i32 = 5;
const BY_ITSELF: i32 = 6;
const LATER: i32 = 7;
const KNOWN: i32 = 8;
const PICTURE: i32 = 9;
const RADIO: i32 = 10;
const HEARD: i32 = 11;
const OWN: i32 = 12;
const HEARD_OWN: i32 = 13;
/// Where it is on the page
pub const PICTURE_ROW: i32 = 3;

pub fn add<'a>(h: &Home) -> Page<'a> {
    let mut page = Page::new("Manual setup", if h.armed { "Drone armed" } else { "Receiver" });
    page.rows = h
        .fleet
        .order
        .into_iter()
        .filter(|s| h.engine(*s).is_some())
        .map(|s| Row { is_off: h.armed, ..Row::new(s as i32 + 1, s.about().name).help(s.about().help) })
        .collect();
    page
}

fn one<'a>(h: &Home, i: usize, c: &'a Craft) -> Page<'a> {
    let about = c.source.about();
    let mut page = Page::new(&*c.name, "");
    page.rows = vec![
        Row::new(NAMED, "Name").value(&c.name),
        Row::new(VIDEO, "Receiver").help(about.help).value(about.name),
        Row::new(CHANNEL, "Channel").value(if c.source == Source::Dji { "Automatic" } else { &c.channel }),
    ];
    page.rows.push(photo::row(PICTURE, c));
    page.rows.extend(on_radio(h, i, c));
    page.rows.extend(name_in_drone(h, i, c));
    page.rows.extend(drone_rows::rows(h, c, Whose::of(h, i)));
    // the others have no pairing: nobody can tell whose picture it is
    if matches!(c.source, Source::Dji | Source::Fpvos) {
        let state = if c.id.is_empty() { "Not recognised yet" } else { "" };
        page.rows.push(Row::new(BY_ITSELF, "Auto-connect").help("At drone power-on").state(state).value(if c.by_itself { "On" } else { "Off" }));
    }
    if !c.id.is_empty() {
        page.rows.push(Row::new(KNOWN, "Recognised").help("Press: forget drone ID").value("Yes"));
    }
    if c.waits(h.wall) {
        let left = format!("{} min left", (c.later - h.wall + 59) / 60);
        page.rows.push(Row::new(LATER, "Muted").help("Press: unmute").value(left));
    }
    page.rows.push(Row::new(FIRST, "Move to top").value(if h.drones().first() == Some(&i) { "First" } else { "" }));
    page.rows.push(Row::new(REMOVE, "Remove").help("From list only"));
    page
}

/// Its name on the radio, and the one that a radio says now and no drone has. DJI's own link tells which drone it is
fn on_radio<'a>(h: &Home, i: usize, c: &Craft) -> Vec<Row<'a>> {
    if c.source == Source::Dji || !transmitter_pages::is_used(h) {
        return vec![];
    }
    let others = h.drones().into_iter().filter(|k| *k != i).filter_map(|k| h.drone(k));
    let twin = others.into_iter().find(|other| c.radio.is_some() && other.radio == c.radio);
    let state = twin.map_or_else(String::new, |other| format!("Same name: {}", other.name));
    let mut rows =
        vec![Row::new(RADIO, "Name on radio").help("EdgeTX model name, 10 letters").state(state).value(c.radio.as_ref().map_or("Not set".into(), printable))];
    rows.extend(h.calls.unknown.as_ref().map(|name| Row::new(HEARD, "On radio now").help("Press: assign to drone").value(printable(name))));
    rows
}

/// The one that the linked drone says now, when the drone of this page has another one or none: a press assigns it
fn assignable(h: &Home, c: &Craft) -> Option<OwnName> {
    h.calls.own.filter(|n| c.source != Source::Dji && h.services.runs(BACKPACK) && c.own_name != Some(*n))
}

/// The name that it has in itself, and the one that the linked drone says now: "Add drone" knows it by that (adding.rs)
fn name_in_drone<'a>(h: &Home, i: usize, c: &Craft) -> Vec<Row<'a>> {
    if c.source == Source::Dji || !h.services.runs(BACKPACK) {
        return vec![];
    }
    let others = h.drones().into_iter().filter(|k| *k != i).filter_map(|k| h.drone(k));
    let twin = others.into_iter().find(|other| c.own_name.is_some() && (other.source, other.own_name) == (c.source, c.own_name));
    let state = twin.map_or_else(String::new, |other| format!("Same name: {}", other.name));
    let help = if c.own_name.is_some() { "Press: clear" } else { "Betaflight, ELRS telemetry" };
    let mut rows = vec![Row::new(OWN, "Craft name").help(help).state(state).value(c.own_name.map_or("Not set".into(), |n| n.to_string()))];
    rows.extend(assignable(h, c).map(|n| Row::new(HEARD_OWN, "Linked now").help("Press: assign to drone").value(n.to_string())));
    rows
}

/// This name on the radio for the edited aircraft; nothing: none
pub fn named_on_radio(h: &Home, text: &str) -> Option<Fleet> {
    let (i, c) = h.edited()?;
    Some(h.fleet.with(i, Craft { radio: name_of(text), ..c.clone() }))
}

pub fn craft<'a>(h: &'a Home) -> Page<'a> {
    h.edited().map_or_else(gone, |(i, c)| one(h, i, c))
}

pub fn delete<'a>(h: &'a Home) -> Page<'a> {
    let Some((_, c)) = h.edited() else { return gone() };
    let mut page = Page::new(format!("Remove {}?", c.name), "Drone unchanged.");
    page.rows = vec![Row::new(1, "Cancel"), Row::new(2, "Remove")];
    page
}

/// They are opened from Home only
pub fn back(place: Place) -> Vec<Wish> {
    vec![match place {
        Place::Add => Wish::Go(Place::New, 1),
        Place::Current => Wish::Go(Place::New, 0),
        _ => Wish::Leave,
    }]
}

fn keep(fleet: Fleet) -> Wish {
    Wish::Keep(Box::new(fleet))
}

pub fn press_add(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    let source = usize::try_from(id - 1).ok().and_then(|i| Source::ALL.get(i).copied()).filter(|s| h.engine(*s).is_some());
    let Some(source) = source.filter(|_| key == Key::Ok && !h.armed && !is_full(h)) else { return vec![] };
    let new = Craft { source, name: unnamed(source), channel: source.about().usual.into(), ..Craft::default() };
    let n = h.fleet.crafts.len();
    vec![Wish::Edit(n), keep(h.fleet.with(n, new)), Wish::Go(Place::Craft, 0)]
}

/// The edited aircraft has this name from now on; without one, its receiver's
pub fn named(h: &Home, text: &str) -> Option<Fleet> {
    let (i, c) = h.edited()?;
    let name = if text.is_empty() { unnamed(c.source) } else { cut(text, NAME).into() };
    Some(h.fleet.with(i, Craft { name, ..c.clone() }))
}

pub fn press_delete(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    let Some((i, _)) = h.edited().filter(|_| key == Key::Ok) else { return vec![] };
    if id == 1 {
        return back(Place::Delete);
    }
    vec![keep(h.fleet.without(i)), Wish::First, Wish::Go(Place::Home, 0)]
}

/// The next receiver: another device sends to it, and what it kept for itself was for the one before
fn other_video(h: &Home, c: &Craft) -> Craft {
    // DJI is always there
    let next = std::iter::successors(Some(c.source.next()), |s| Some(s.next())).find(|s| h.engine(*s).is_some());
    let source = next.unwrap_or(c.source);
    let channel = if source.mhz(&c.channel).is_some() { &c.channel } else { source.about().usual }.into();
    Craft {
        source,
        channel,
        name: c.name.clone(),
        not_id: c.not_id.clone(),
        picture: c.picture.clone(),
        radio: c.radio,
        own_name: c.own_name,
        ..Craft::default()
    }
}

pub fn press_craft(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    let Some((i, c)) = h.edited().filter(|_| key == Key::Ok) else { return vec![] };
    let with = |c: Craft| vec![keep(h.fleet.with(i, c))];
    let c = c.clone();
    match id {
        NAMED => vec![Wish::Type { title: "Name".into(), text: c.name, key: String::new(), most: NAME, typed: Typed::Name }],
        VIDEO => with(other_video(h, &c)),
        CHANNEL if c.source != Source::Dji => vec![Wish::Go(Place::Channel, -1), Wish::Scan(c.source)],
        PICTURE => vec![Wish::Go(Place::Picture, 0)],
        RADIO => {
            // the drone's own name is a proposal, no more
            let text = printable(&c.radio.or_else(|| name_of(&c.name)).unwrap_or_default());
            vec![Wish::Type { title: "Name on radio".into(), text, key: String::new(), most: call::NAME, typed: Typed::RadioName }]
        }
        HEARD => h.calls.unknown.map_or(vec![], |name| with(Craft { radio: Some(name), ..c })),
        OWN if c.own_name.is_some() => with(Craft { own_name: None, ..c }),
        HEARD_OWN => assignable(h, &c).map_or(vec![], |name| with(Craft { own_name: Some(name), ..c })),
        FIRST => {
            // the first one of those that are shown
            let shown = h.drones();
            let Some(at) = shown.iter().position(|number| *number == i) else { return vec![] };
            vec![keep(h.fleet.moved(&shown, at, 0)), Wish::Edit(shown[0])]
        }
        BY_ITSELF => with(Craft { by_itself: !c.by_itself, ..c }),
        LATER => with(Craft { later: 0, answered: false, ..c }),
        KNOWN => with(Craft { id: String::new(), not_id: String::new(), here: false, answered: false, ..c }),
        REMOVE => vec![Wish::Go(Place::Delete, 0)],
        _ => drone_rows::pressed(h, &c, id, Whose::of(h, i)).map_or(vec![], with),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::parse;
    use crate::list::reach_test::installed;

    fn home(text: &str, craft: usize) -> Home<'static> {
        Home { fleet: parse(text), craft: Some(craft), ..Home::default() }
    }

    fn kept(wishes: Vec<Wish>) -> Fleet {
        wishes.into_iter().find_map(|w| if let Wish::Keep(f) = w { Some(*f) } else { None }).unwrap()
    }

    #[test]
    fn another_receiver_is_another_device() {
        let h = home("craft=analog|R5|quad\n", 0);
        let c = &kept(press_craft(&h, VIDEO, Key::Ok)).crafts[0];
        assert_eq!((c.source, &*c.channel, &*c.name), (Source::Fpvos, "CH 15", "quad"));
        let h = home("craft=fpvos|CH 25|whoop\npaired=1|99|abc\n", 0);
        let c = &kept(press_craft(&h, VIDEO, Key::Ok)).crafts[0];
        assert_eq!((c.source, &*c.channel, &*c.id, c.by_itself, c.later), (Source::Hdzero, "R1", "", false, 0));
    }

    #[test]
    fn its_name_on_the_radio() {
        let mut h =
            Home { fleet: parse("craft=analog|R5|Swift 750 HD\ncraft=fpvos|CH 15|Merlin\nradio=4d65726c696e00000000\n"), craft: Some(0), ..installed() };
        let rows = |h: &Home| craft(h).rows.iter().filter(|r| [RADIO, HEARD].contains(&r.id)).map(|r| r.value.to_string()).collect::<Vec<_>>();
        assert!(rows(&h).is_empty(), "nothing hears it");
        h.radios = vec![1];
        assert_eq!(rows(&h), ["Not set"], "paired, and the Backpack is off");
        h.radios.clear();
        h.services.list = vec![crate::services::Service { id: crate::services::BACKPACK.into(), phase: crate::services::Phase::On, ..Default::default() }];
        assert_eq!((rows(&h), craft(&h).title), (vec!["Not set".into()], "Swift 750 HD".into()));
        // proposed, and not taken for it before the user says so
        let [Wish::Type { text, most: 10, typed: Typed::RadioName, .. }] = &press_craft(&h, RADIO, Key::Ok)[..] else { panic!() };
        assert_eq!((&**text, h.fleet.crafts[0].radio), ("Swift 750", None));
        h.fleet = named_on_radio(&h, "Merlin").unwrap();
        assert_eq!((h.fleet.crafts[0].radio, on_radio(&h, 0, &h.fleet.crafts[0])[0].state.as_ref()), (Some(*b"Merlin\0\0\0\0"), "Same name: Merlin"));
        // with bytes that nobody can type
        h.calls.unknown = Some(*b"\x01\xffwhoop\0\0\0");
        assert_eq!(rows(&h), ["Merlin", "??whoop"]);
        h.fleet = kept(press_craft(&h, HEARD, Key::Ok));
        assert_eq!(h.fleet.crafts[0].radio, h.calls.unknown);
        // another receiver on the same drone: its radio stays. DJI's link tells which one it is
        h.fleet = kept(press_craft(&h, VIDEO, Key::Ok));
        assert_eq!(h.fleet.crafts[0].radio, h.calls.unknown);
        h.fleet.crafts[0].source = Source::Dji;
        assert!(rows(&h).is_empty());
        h.fleet = named_on_radio(&h, "").unwrap();
        assert_eq!(h.fleet.crafts[0].radio, None);
    }

    #[test]
    fn its_name_in_itself() {
        let mut h = Home { fleet: parse("craft=analog|R5|Swift\ncraft=analog|R5|Merlin\nown_name=Kestrel\n"), craft: Some(0), ..installed() };
        let rows = |h: &Home| craft(h).rows.iter().filter(|r| [OWN, HEARD_OWN].contains(&r.id)).map(|r| r.value.to_string()).collect::<Vec<_>>();
        h.calls.own = crate::own_name::OwnName::new(b"Kestrel");
        assert!(rows(&h).is_empty(), "nothing hears it");
        h.services.list = vec![crate::services::Service { id: BACKPACK.into(), phase: crate::services::Phase::On, ..Default::default() }];
        assert_eq!(rows(&h), ["Not set", "Kestrel"]);
        assert_eq!(press_craft(&h, OWN, Key::Ok), []);
        h.fleet = kept(press_craft(&h, HEARD_OWN, Key::Ok));
        assert_eq!((h.fleet.crafts[0].own_name, rows(&h)), (h.calls.own, vec!["Kestrel".to_string()]));
        assert_eq!(craft(&h).rows.iter().find(|r| r.id == OWN).unwrap().state, "Same name: Merlin");
        // another receiver on the same drone: it keeps its name
        assert_eq!(kept(press_craft(&h, VIDEO, Key::Ok)).crafts[0].own_name, h.calls.own);
        h.fleet = kept(press_craft(&h, OWN, Key::Ok));
        assert_eq!(rows(&h), ["Not set", "Kestrel"]);
    }

    #[test]
    fn a_new_one_and_its_name() {
        let mut h = home("", 9);
        h.fleet = kept(press_add(&h, 2, Key::Ok));
        h.craft = Some(0);
        assert_eq!(h.fleet.crafts[0].name, "Analog drone");
        assert_eq!(named(&h, "Swift 75").unwrap().crafts[0].name, "Swift 75");
        assert_eq!(named(&h, "").unwrap().crafts[0].name, "Analog drone");
        assert_eq!(press_delete(&h, 2, Key::Ok).last(), Some(&Wish::Go(Place::Home, 0)));
        assert_eq!(press_craft(&h, REMOVE, Key::Left), []);
        h.craft = None;
        assert_eq!((named(&h, "x"), craft(&h).title), (None, "Not available".into()));
    }
}
