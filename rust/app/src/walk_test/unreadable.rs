//! Home's files that cannot be read for a while, through the whole of Home: nothing is written over them, the pages say so, all else goes
//! on, and they count as soon as they can be read.

use std::os::unix::fs::PermissionsExt;

use home_pages::osd_set::{OsdSet, Sign, When};
use home_pages::tones::Tones;

use super::drones::choose;
use super::web::{ask, row};
use super::web_buttons::{at, with_remote};

use super::*;

const LIST: &str = "resume=0\ncraft=analog|R5|Kestrel 5\npicture=0123456789abcdef\ncraft=none||mini\npaired=0|0|DJI123\n";
const PHOTO: &str = "data/home/pictures/0123456789abcdef.tgp";
const OLD: &str = "data/home/pictures/fedcba9876543210.tgp";

fn read(w: &World, name: &str) -> String {
    fs::read_to_string(w.0.join(name)).unwrap_or_default()
}

/// The storage does not give it: here a folder in its place
fn shut(w: &World, name: &str) {
    w.away(name);
    fs::create_dir(w.0.join(name)).unwrap();
}

fn given(w: &World, name: &str, text: &str) {
    fs::remove_dir(w.0.join(name)).unwrap();
    w.put(name, text);
}

/// What a power cut leaves
const ZEROS: &str = "\0\0\0\0\0\0\0\0";

fn page(w: &World, app: &mut App, place: Place, at: usize) -> String {
    ask(w, app, &format!("change\npage\n{}\n{at}", place as i32))
}

fn is_grey(page: &str, label: &str) -> bool {
    is_grey_as(page, label, "Drones not readable")
}

fn is_grey_as(page: &str, label: &str, why: &str) -> bool {
    let row = page.split(&format!("\"label\":\"{label}\"")).nth(1).unwrap_or_else(|| panic!("no {label} in {page}"));
    row.split('}').next().unwrap().contains(why)
}

/// Home that starts while its list cannot be read
fn with_no_list(w: &World) -> App {
    let mut app = w.calm(Air::Nothing);
    fs::create_dir_all(w.0.join("data/home/pictures")).unwrap();
    w.put(PHOTO, "a photo");
    shut(w, "data/home/aircraft");
    app.fleet = home_pages::fleet::load(&app.places.fleet());
    app.now += 5000;
    with_remote(&mut app, "on");
    app.go(Place::Home, 0);
    app
}

fn the_list(w: &World) {
    let mut app = with_no_list(w);
    // the browser's first page and the plus say so
    let first = page(w, &mut app, Place::Home, 0);
    assert!(first.contains("Drones not readable") && is_grey(&first, "Add drone"), "{first}");
    let new = page(w, &mut app, Place::New, 0);
    assert!(is_grey(&new, "Manual setup"), "{new}");
    app.enter(Place::Add, 0);
    press(&mut app, Key::Ok);
    assert!(app.fleet.crafts.is_empty() && app.place == Place::Add, "{:?}", app.place);
    // whoever asks for it: it is not taken, and why is said
    let more = app.fleet.with(0, r5_named("new"));
    app.keep(more);
    assert_eq!((app.fleet.crafts.len(), &*app.notice), (0, "Not saved: drones not readable"));
    // a receiver starts all the same, and what cannot be saved is said
    app.notice.clear();
    let held = home_pages::fleet::Fleet { hold: 3, ..app.fleet.clone() };
    app.keep(held);
    app.web_rests();
    assert_eq!((app.fleet.hold, &*app.notice), (3, "Not saved: drones not readable"));
    let (mut app, lock) = w.receives(app, r5(), "analog", "data/analog/service.lock");
    drop(lock);
    app.stop();
    later(&mut app, 3000);
    app.tidy_photos();
    assert!(w.0.join("data/home/aircraft").is_dir() && w.0.join(PHOTO).exists());
    // it can be read again
    given(w, "data/home/aircraft", LIST);
    later(&mut app, 3000);
    let names: Vec<_> = app.fleet.crafts.iter().map(|c| &*c.name).collect();
    assert_eq!(names, ["Kestrel 5", "mini"]);
    app.go(Place::Home, 0);
    assert!(!page(w, &mut app, Place::Home, 0).contains("not readable"));
    let held = home_pages::fleet::Fleet { hold: 3, ..app.fleet.clone() };
    app.keep(held);
    app.web_rests();
    assert!(read(w, "data/home/aircraft").contains("hold=3\n") && read(w, "data/home/aircraft").contains("Kestrel 5"));
}

fn r5_named(name: &str) -> Craft {
    Craft { name: name.into(), ..r5() }
}

/// Cut off: what is left of it is there, the rest is in the copy, and so are its photos
fn a_damaged_list(w: &World) {
    for (text, left) in [("resume=0\ncraft=none||mini\npicture=0123456789abcdef\ncraft=analog|R5|Kes", 2), ("", 0)] {
        let mut app = w.calm(Air::Nothing);
        let copy = w.0.join("data/home/aircraft.broken");
        let _ = fs::remove_file(&copy);
        w.put(PHOTO, "a photo");
        w.put(OLD, "no drone has it");
        w.put("data/home/aircraft", text);
        app.fleet = home_pages::fleet::load(&app.places.fleet());
        app.now += 5000;
        with_remote(&mut app, "on");
        app.go(Place::Home, 0);
        assert!(page(w, &mut app, Place::Home, 0).contains("Drone list damaged"), "{text}");
        // as at a start: there is no copy yet
        app.tidy_photos();
        assert!(w.0.join(PHOTO).exists() && w.0.join(OLD).exists());
        let more = app.fleet.with(app.fleet.crafts.len(), r5_named("new"));
        app.keep(more);
        app.web_rests();
        let f = home_pages::fleet::load(&app.places.fleet());
        assert_eq!((f.crafts.len(), app.fleet.crafts.len()), (left + 1, left + 1), "{text}");
        assert_eq!(fs::read_to_string(&copy).ok(), Some(text.to_owned()).filter(|t| !t.is_empty()));
        assert!(!page(w, &mut app, Place::Home, 0).contains("damaged"));
        // a drone that is only in the copy keeps it, and the others are tidied all the same
        app.tidy_photos();
        assert_eq!((w.0.join(PHOTO).exists(), w.0.join(OLD).exists()), (!text.is_empty(), false), "{text}");
        let _ = fs::remove_file(&copy);
    }
}

fn osd_and_picture(w: &World) {
    let mut app = w.calm(Air::Nothing);
    let mut set = OsdSet::default();
    set.all.when[Sign::Clock as usize] = When::Always;
    set.store(&app.places.osd()).unwrap();
    Tones::default().step(0, 4).store(&w.0).unwrap();
    let files = ["data/home/osd", "data/analog/picture.conf"];
    let good = files.map(|f| read(w, f));
    files.iter().for_each(|f| shut(w, f));
    app.osd = OsdSet::load(&app.places.osd());
    let analog = app.parts.place("analog").unwrap();
    app.open_settings();
    app.open_part(analog);
    let part = page(w, &mut app, Place::Part, analog);
    assert!(part.contains("Picture settings not readable"), "{part}");
    let osd = page(w, &mut app, Place::Osd, 0);
    assert!(osd.contains("OSD settings not readable"), "{osd}");
    // changed they count for now, and are not saved
    let tones = app.bar.tones.step(1, 2);
    app.grant(Wish::Tones(tones));
    assert_eq!((app.bar.tones.now(), &*app.notice), ([0, 2, 0], "Not saved: picture settings not readable"));
    let next = OsdSet { timeout: app.osd.timeout, ..app.osd };
    app.grant(Wish::KeepOsd(Box::new(next)));
    assert_eq!(&*app.notice, "Not saved: OSD settings not readable");
    // even when they can be read by now
    files.iter().zip(&good).for_each(|(f, text)| given(w, f, text));
    app.grant(Wish::Tones(tones));
    app.grant(Wish::KeepOsd(Box::new(next)));
    assert_eq!(files.map(|f| read(w, f)), good);
    later(&mut app, 3000);
    assert_eq!((app.bar.tones.now(), app.osd.all.when[Sign::Clock as usize]), ([4, 0, 0], When::Always), "they count again");
    app.grant(Wish::Tones(app.bar.tones.step(1, 1)));
    assert!(read(w, files[1]).contains("1=4 1 0\n"));
    files.iter().for_each(|f| w.away(f));
}

/// The core writes what it could not read as if it were empty: all other settings of the part would be gone
fn the_settings(w: &World) {
    let mut app = w.calm(Air::Nothing);
    let (name, home) = ("data/tinkerglass/config/home.conf", app.parts.place("home").unwrap());
    let was = read(w, name);
    app.parts.list[home].look_at_settings();
    w.put(name, "all=0\nsound=Wood\n");
    let may_be_read = |is: bool| fs::set_permissions(w.0.join(name), fs::Permissions::from_mode(if is { 0o644 } else { 0 })).unwrap();
    may_be_read(false);
    assert!(fs::read(w.0.join(name)).is_err(), "not as root");
    assert!(!app.set(home, "all", "on"));
    may_be_read(true);
    assert_eq!(read(w, name), "all=0\nsound=Wood\n");
    assert!(app.set(home, "all", "on"));
    assert_eq!(read(w, name), "all=1\nsound=Wood\n");
    // what is behind a zero would be gone
    w.put(name, "all=0\n\0\0\nsound=Wood\n");
    assert!(app.set(home, "all", "on"));
    assert_eq!(read(w, &format!("{name}.broken")), "all=0\n\0\0\nsound=Wood\n");
    w.away(&format!("{name}.broken"));
    if was.is_empty() {
        w.away(name)
    } else {
        w.put(name, &was)
    }
}

fn answer(w: &World, app: &mut App, may: &str, page: &str, label: &str) -> String {
    ask(w, app, &format!("{may}\nok\n{}\n{}", at(page), row(page, label)))
}

/// Damaged for good: a row begins a new one, after a question, and the old one stays under another name
fn afresh(w: &World) {
    let mut app = w.calm(Air::Nothing);
    app.now += 5000;
    with_remote(&mut app, "on");
    let (list, own) = ("data/home/aircraft", "data/home/aircraft.own");
    let drones = "craft=analog|R5|Kestrel 5\nown=1\ncraft=analog|F4|whoop\n";
    let begin = |app: &mut App, name: &str| {
        w.put(name, ZEROS);
        app.fleet = home_pages::fleet::load(&app.places.fleet());
        later(app, 3000);
        app.go(Place::Home, 0);
    };
    // with the joystick, for the values of the drones
    w.put(list, drones);
    begin(&mut app, own);
    app.craft = Some(0);
    app.enter(Place::Craft, 0);
    let of_one = page(w, &mut app, Place::Craft, 0);
    assert!(of_one.contains("Drone settings damaged") && of_one.contains("Not possible: drone settings damaged"), "{of_one}");
    choose(&mut app, "Start afresh");
    assert_eq!((app.place, app.at), (Place::Afresh, 1));
    // the first answer changes nothing
    press(&mut app, Key::Ok);
    assert_eq!((app.place, read(w, own)), (Place::Craft, ZEROS.to_owned()));
    choose(&mut app, "Start afresh");
    choose(&mut app, "Start afresh");
    assert_eq!((app.place, read(w, &format!("{own}.broken")), w.0.join(own).exists()), (Place::Craft, ZEROS.to_owned(), false));
    assert!(!page(w, &mut app, Place::Craft, 0).contains("damaged"));
    let picture = app.with_home(|h| home_pages::drone_rows::pressed(h, &h.fleet.crafts[1], 21, home_pages::drone_rows::Whose::Listed));
    let more = app.fleet.with(1, picture.unwrap());
    app.keep(more);
    app.web_rests();
    assert!(read(w, own).contains("of=analog|whoop"));
    // from a browser, for the list: not for a guest, and not without the question
    w.put(own, "own=1\nof=analog|Kestrel 5\nosd=1\n");
    begin(&mut app, list);
    let first = page(w, &mut app, Place::Home, 0);
    assert!(first.contains("Drone list damaged"), "{first}");
    let new = page(w, &mut app, Place::New, 0);
    assert!(is_grey_as(&new, "Manual setup", "Drone list damaged"), "{new}");
    let sure = page(w, &mut app, Place::Afresh, 0);
    let refused = answer(w, &mut app, "guest\nsure", &sure, "Start afresh");
    assert!(read(w, list) == ZEROS, "{refused}");
    let done = answer(w, &mut app, "sure", &sure, "Start afresh");
    assert_eq!((read(w, &format!("{list}.broken")), w.0.join(list).exists()), (ZEROS.to_owned(), false), "{done}");
    assert!(read(w, &format!("{own}.broken2")).contains("Kestrel 5"), "whose they were is in the copy");
    assert!(app.fleet.crafts.is_empty() && !page(w, &mut app, Place::Home, 0).contains("damaged"));
    let more = app.fleet.with(0, r5_named("new"));
    app.keep(more);
    app.web_rests();
    assert!(read(w, list).contains("craft=analog|R5|new\n"));
    for f in [own, list] {
        [".broken", ".broken2", ""].iter().for_each(|end| w.away(&format!("{f}{end}")));
    }
}

/// The storage did not take it, a moment after it was changed
fn too_late(w: &World) {
    let mut app = w.calm(Air::Nothing);
    let why = std::io::ErrorKind::StorageFull.into();
    for name in ["data/home/osd", "data/analog/picture.conf"] {
        app.notice.clear();
        app.was_not_kept(&w.0.join(name), &why);
        assert_eq!(app.notice, crate::NOT_SAVED, "{name}");
    }
    app.notice.clear();
    app.was_not_kept(&w.0.join("data/home/other"), &why);
    assert_eq!(app.notice, "");
}

/// The values of the drones cannot be written any more: names are saved all the same, and the values wait
fn the_list_alone(w: &World) {
    let (list, own) = ("data/home/aircraft", "data/home/aircraft.own");
    let values = "own=1\nof=analog|Kestrel 5\npicture=1\npicture.tones=0 2 -1\n";
    for is_damaged in [false, true] {
        let mut app = w.calm(Air::Nothing);
        w.put(list, "craft=analog|R5|Kestrel 5\nown=1\ncraft=analog|F4|whoop\n");
        w.put(own, values);
        app.fleet = home_pages::fleet::load(&app.places.fleet());
        if is_damaged {
            w.put(own, ZEROS)
        } else {
            shut(w, own)
        }
        let rename = |app: &mut App, name: &str| {
            let named = app.fleet.with(1, Craft { name: name.into(), ..app.fleet.crafts[1].clone() });
            app.notice.clear();
            app.keep(named);
            app.web_rests();
        };
        rename(&mut app, "first");
        assert_eq!(&*app.notice, if is_damaged { "Not saved: drone settings damaged" } else { "Not saved: drone settings not readable" });
        rename(&mut app, "second");
        assert_eq!((&*app.notice, read(w, list).contains("craft=analog|F4|second\n")), ("", true), "said once");
        let tones = |app: &App| app.fleet.crafts[0].own.get(home_pages::own_set::What::Picture).and_then(|v| v.get("tones").map(str::to_owned));
        assert_eq!(tones(&app).as_deref(), Some("0 2 -1"), "known all the time");
        // the number of one that goes is given to no other while the old file is there
        let one_more = app.fleet.with(2, Craft { own: app.fleet.crafts[0].own.clone(), ..r5_named("third") });
        app.keep(one_more);
        let number = app.fleet.crafts[2].own.number;
        let gone = app.fleet.without(2);
        app.keep(gone);
        let again = app.fleet.with(2, Craft { own: app.fleet.crafts[0].own.clone(), ..r5_named("fourth") });
        app.keep(again);
        assert!(app.fleet.crafts[2].own.number > number);
        if is_damaged {
            later(&mut app, 3000);
            app.grant(Wish::Afresh(home_pages::afresh::File::Own));
        } else {
            given(w, own, values);
            later(&mut app, 3000);
        }
        app.web_rests();
        assert!(read(w, own).starts_with(values) && read(w, own).contains("of=analog|fourth\n"), "{}", read(w, own));
        assert_eq!(app.with_home(|h| h.files), home_pages::afresh::Files::default());
        [own, "data/home/aircraft.own.broken"].iter().for_each(|f| w.away(f));
    }
}

pub fn all(w: &World) {
    the_list(w);
    afresh(w);
    the_list_alone(w);
    a_damaged_list(w);
    too_late(w);
    osd_and_picture(w);
    the_settings(w);
    fs::remove_dir_all(w.0.join("data/home/pictures")).unwrap();
}
