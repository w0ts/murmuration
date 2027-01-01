use home_ui::Key;

use super::*;
use crate::fleet::{parse, Fleet};
use crate::home::{Place, Wish};
use crate::list::reach_test::installed;
use crate::on_now::On;
use crate::own_name::OwnName;
use crate::{adding, aircraft};

const LIST: &str =
    "craft=analog|R5|Kestrel 5\nown_name=KESTREL\ncraft=analog|R5|whoop\ncraft=fpvos|CH 15|Martin\ncraft=open_ofdm|R1|Merlin\ncraft=none||mini\n";

fn home() -> Home<'static> {
    let common_osd = crate::osd_set::OsdSet::parse("battery=always\n");
    Home { fleet: parse(LIST), common_osd, osd: common_osd, ..installed() }
}

/// As drone_values.rs tells it: the first one is on, with its own bandwidth and brightness
fn is_on(h: &mut Home) {
    let own = [("bandwidth", "10 MHz")].into_iter().map(|(k, v)| (k, v.to_owned())).collect();
    let picture: Values = [(TONES, "0 2 -1".to_owned())].into_iter().collect();
    h.fleet.crafts[0].own = Own::default().with(What::Bandwidth, Some(own)).with(What::Picture, Some(picture));
    h.receiver.running = Some(h.fleet.crafts[0].clone());
    h.receiver.picture = Some(true);
    h.on = Some(On { at: 0, name: "Kestrel 5".into(), has: [true, true, false], waits: false });
    h.tones.own = Some([0, 2, -1]);
    let part = h.parts.list.iter_mut().find(|p| p.id == "analog").unwrap();
    part.lend(&["bandwidth"], &Values::default().with("bandwidth", "10 MHz"));
}

fn said_of(h: &Home, at: usize) -> Vec<String> {
    let c = &h.fleet.crafts[at];
    rows(h, c, Whose::of(h, at)).iter().map(|r| format!("{}: {} ({})", r.label.as_deref().unwrap(), r.value, r.state)).collect()
}

fn press(h: &mut Home, at: usize, label: &str) {
    let id = rows(h, &h.fleet.crafts[at], Whose::of(h, at)).iter().find(|r| r.label.as_deref() == Some(label)).map(|r| r.id).unwrap();
    h.craft = Some(at);
    match &aircraft::press_craft(h, id, Key::Ok)[..] {
        [Wish::Keep(f)] => h.fleet = (**f).clone(),
        other => panic!("{other:?}"),
    }
}

/// Only what the receiver has. DJI's own nothing
#[test]
fn what_each_receiver_offers() {
    let h = home();
    let labels = |at: usize| rows(&h, &h.fleet.crafts[at], Whose::Listed).iter().map(|r| r.label.as_deref().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(labels(0), ["Bandwidth", "Picture", "OSD"]);
    assert_eq!(labels(2), ["OSD"], "fpvOS does not read a drone's bandwidth yet, and nothing makes its picture");
    assert_eq!((labels(3), labels(4)), (vec!["OSD".to_owned()], vec![]));
    let mut none = home();
    none.parts.list.retain(|p| p.id != "analog");
    assert!(rows(&none, &none.fleet.crafts[0], Whose::Listed).is_empty(), "Analog is not loaded");
}

#[test]
fn on_and_off() {
    let mut h = home();
    assert_eq!(said_of(&h, 1)[..2], ["Bandwidth: Off (All drones: 20 MHz)", "Picture: Off (All drones: Brightness 0, contrast 0, colour 0)"]);
    press(&mut h, 1, "Bandwidth");
    assert_eq!((&*said_of(&h, 1)[0], h.fleet.crafts[1].own.get(What::Bandwidth).unwrap().get("bandwidth")), ("Bandwidth: On (20 MHz)", Some("20 MHz")));
    assert!(h.fleet.crafts[1].own.get(What::Picture).is_none() && h.fleet.crafts[0].own == Own::default(), "that one alone, of that drone alone");
    press(&mut h, 1, "Bandwidth");
    assert_eq!(h.fleet.crafts[1].own.get(What::Bandwidth), None);
}

/// Another drone is on with its own values: those are not the values of the moment for this one
#[test]
fn never_another_drones_values() {
    let mut h = home();
    is_on(&mut h);
    ["Bandwidth", "Picture"].iter().for_each(|l| press(&mut h, 1, l));
    let own = &h.fleet.crafts[1].own;
    assert_eq!(own.get(What::Bandwidth).unwrap().get("bandwidth"), Some("20 MHz"));
    assert_eq!(own.get(What::Picture).unwrap().get(TONES), Some("0 0 0"));
    // off and on again for the one that is on: what the picture has
    ["Bandwidth", "Bandwidth"].iter().for_each(|l| press(&mut h, 0, l));
    assert_eq!(h.fleet.crafts[0].own.get(What::Bandwidth).unwrap().get("bandwidth"), Some("10 MHz"));
}

#[test]
fn the_values_of_now_again() {
    let mut h = home();
    is_on(&mut h);
    let own = h.fleet.crafts[0].own.clone();
    h.fleet.crafts[1].own = own.with(What::Osd, None);
    assert_eq!(said_of(&h, 1).last().unwrap(), "Save current values:  (Bandwidth, Picture)");
    assert_eq!(said_of(&h, 0).len(), 3, "what is changed is the drone's already");
    press(&mut h, 1, "Save current values");
    assert_eq!((said_of(&h, 1).len(), &*said_of(&h, 1)[0]), (3, "Bandwidth: On (20 MHz)"));
}

#[test]
fn the_bandwidth_waits() {
    let mut h = home();
    is_on(&mut h);
    h.on.as_mut().unwrap().waits = true;
    assert_eq!(said_of(&h, 0)[0], "Bandwidth: On (10 MHz, next start)");
}

fn with_new(h: &mut Home, name: &str) {
    h.receiver.running = Some(Craft { source: Source::Analog, channel: "R5".into(), ..Craft::default() });
    h.receiver.picture = Some(true);
    h.calls.own = OwnName::new(name.as_bytes());
}

/// One press, and it has what is usual: its bandwidth and its picture, and the OSD of all
#[test]
fn saved_with_one_press() {
    let mut h = home();
    with_new(&mut h, "NEW");
    let [Wish::Draft(c), Wish::Go(Place::Current, 0)] = &adding::press(&h, 1, Key::Ok)[..] else { panic!() };
    h.draft = Some((**c).clone());
    let page = adding::current(&h);
    let said: Vec<_> = page.rows.iter().filter(|r| r.id >= 20 && r.id < 40).map(|r| format!("{}: {}", r.label.as_deref().unwrap(), r.value)).collect();
    assert_eq!(said, ["Bandwidth: On", "Picture: On", "OSD: Off"]);
    let save = page.rows[0].id;
    // off on that page: it goes in without
    let picture = page.rows.iter().find(|r| r.label.as_deref() == Some("Picture")).unwrap().id;
    let [Wish::Draft(without)] = &adding::press_current(&h, picture, Key::Ok)[..] else { panic!() };
    for (draft, has) in [((**c).clone(), true), ((**without).clone(), false)] {
        h.draft = Some(draft);
        let wishes = adding::press_current(&h, save, Key::Ok);
        let Wish::Keep(f) = &wishes[0] else { panic!("{wishes:?}") };
        let new = f.crafts.last().unwrap();
        assert_eq!((new.own.get(What::Bandwidth).is_some(), new.own.get(What::Picture).is_some(), new.own.get(What::Osd).is_some()), (true, has, false));
    }
}

/// Renamed in Betaflight: "+ Add drone" says so, and one press gives the drone of the list its new craft name. All it has stays
#[test]
fn a_new_craft_name_and_the_values_stay() {
    let mut h = home();
    is_on(&mut h);
    let was = h.fleet.crafts[0].clone();
    with_new(&mut h, "KESTREL 6");
    let state = |h: &Home| adding::page(h).rows[0].state.to_string();
    assert_eq!(state(&h), "KESTREL 6. Kestrel 5 renamed?");
    h.draft = Some(Craft { source: Source::Analog, channel: "R5".into(), name: "KESTREL 6".into(), own_name: h.calls.own, ..Craft::default() });
    let page = adding::current(&h);
    let update = page.rows.iter().find(|r| r.label.as_deref() == Some("Update Kestrel 5")).unwrap();
    assert_eq!(update.state, "Craft name was KESTREL");
    let wishes = adding::press_current(&h, update.id, Key::Ok);
    let [Wish::Keep(f), Wish::Called(name), Wish::Edit(0), Wish::Go(Place::Craft, 0)] = &wishes[..] else { panic!("{wishes:?}") };
    assert_eq!((f.crafts.len(), &**name), (h.fleet.crafts.len(), "Kestrel 5"), "no twin");
    assert_eq!(f.crafts[0], Craft { own_name: h.calls.own, ..was });
    // on another channel, or on another receiver, it is a new one
    h.receiver.running.as_mut().unwrap().channel = "E1".into();
    assert!(!state(&h).contains("renamed"), "{}", state(&h));
}

/// The way on the page of the drone itself
#[test]
fn its_page_takes_the_new_name_over() {
    let mut h = home();
    is_on(&mut h);
    h.calls.own = OwnName::new(b"KESTREL 6");
    h.craft = Some(0);
    h.services.list = vec![crate::services::Service { id: crate::services::BACKPACK.into(), phase: crate::services::Phase::On, ..Default::default() }];
    let own = h.fleet.crafts[0].own.clone();
    let page = aircraft::craft(&h);
    let row = page.rows.iter().find(|r| r.label.as_deref() == Some("Linked now")).unwrap();
    let wishes = aircraft::press_craft(&h, row.id, Key::Ok);
    let Some(Wish::Keep(f)) = wishes.first() else { panic!("{wishes:?}") };
    assert_eq!((f.crafts[0].own_name, &f.crafts[0].own), (h.calls.own, &own));
}

/// Another receiver: what it kept was for the one before
#[test]
fn another_receiver_starts_anew() {
    let mut h = home();
    is_on(&mut h);
    h.receiver.running = None;
    h.on = None;
    h.craft = Some(0);
    let page = aircraft::craft(&h);
    let id = page.rows.iter().find(|r| r.label.as_deref() == Some("Receiver")).unwrap().id;
    let wishes = aircraft::press_craft(&h, id, Key::Ok);
    let f: &Fleet = wishes.iter().find_map(|w| if let Wish::Keep(f) = w { Some(&**f) } else { None }).unwrap();
    assert_ne!(f.crafts[0].source, Source::Analog);
    assert_eq!(f.crafts[0].own, Own::default());
}

/// One of the list still counts as on, by its last name: what the picture has is that one's, and not the new drone's
#[test]
fn a_new_one_beside_one_that_counts_as_on() {
    let mut h = home();
    is_on(&mut h);
    with_new(&mut h, "");
    let new = Craft { source: Source::Analog, channel: "R5".into(), ..Craft::default() };
    let own =
        |c: &Craft| (c.own.get(What::Bandwidth).unwrap().get("bandwidth").map(str::to_owned), c.own.get(What::Picture).unwrap().get(TONES).map(str::to_owned));
    let common = (Some("20 MHz".to_owned()), Some("0 0 0".to_owned()));
    let c = with_usual(&h, new.clone());
    assert_eq!(own(&c), common);
    let [off, on] = [c.own.with(What::Picture, None), c.own.clone()].map(|own| Craft { own, ..c.clone() });
    assert_eq!(own(&pressed(&h, &off, FIRST + What::Picture as i32, Whose::New).unwrap()), common);
    assert_eq!(own(&again(&h, on, Whose::New.from(&h))), common, "as it is saved");
    // nobody of the list: what the receiver has, also when another bandwidth is set for all
    h.on = None;
    h.tones.own = None;
    h.tones.sets[0] = [3, 0, 0];
    h.parts.list.iter_mut().find(|p| p.id == "analog").unwrap().lend(&[], &Values::default());
    h.band = Some("10 MHz".into());
    assert_eq!(own(&with_usual(&h, new)), (Some("10 MHz".into()), Some("3 0 0".into())));
}

/// What all drones have is not known: it is no choice of the user's, and goes into no drone. One that has its own keeps it
#[test]
fn common_values_that_cannot_be_read() {
    let mut h = home();
    (h.osd.is_unread, h.common_osd.is_unread, h.tones.is_unread) = (true, true, true);
    let bare = Craft { own: Own::default(), ..h.fleet.crafts[0].clone() };
    let all = rows(&h, &bare, Whose::Listed);
    let grey: Vec<_> = all.iter().filter(|r| r.is_off).map(|r| &*r.state).collect();
    assert_eq!(grey, ["Not possible: picture settings not readable", "Not possible: OSD settings not readable"]);
    assert!([What::Picture, What::Osd].iter().all(|w| pressed(&h, &bare, FIRST + *w as i32, Whose::Listed).is_none()));
    let own = with_usual(&h, bare.clone()).own;
    assert_eq!([own.get(What::Bandwidth), own.get(What::Picture)].map(|v| v.is_some()), [true, false]);
    let has = Craft { own: Own::default().with(What::Picture, Some(Values::default().with(TONES, "1 2 3"))), ..bare };
    assert_eq!(again(&h, has.clone(), Whose::Listed.from(&h)), has);
    assert!(pressed(&h, &has, FIRST + What::Picture as i32, Whose::Listed).is_some_and(|c| c.own.get(What::Picture).is_none()), "it can be switched off");
}

/// The file with the values cannot be read: no switch, no press, and a new drone goes in without values
#[test]
fn values_that_cannot_be_read() {
    let mut h = home();
    h.fleet.own_file = OwnFile::Unreadable;
    let c = h.fleet.crafts[0].clone();
    let all = rows(&h, &c, Whose::Listed);
    assert_eq!(all.iter().map(|r| (r.is_off, &*r.state)).collect::<Vec<_>>(), [(true, "Not possible: drone settings not readable"); 3]);
    assert!((FIRST..=AGAIN).all(|id| pressed(&h, &c, id, Whose::Listed).is_none()));
    with_new(&mut h, "NEW");
    let new = Craft { source: Source::Analog, channel: "R5".into(), ..Craft::default() };
    assert_eq!(with_usual(&h, new.clone()), new);
    h.draft = Some(new);
    assert!(adding::current(&h).rows.iter().filter(|r| (FIRST..AGAIN).contains(&r.id)).all(|r| r.is_off));
}
