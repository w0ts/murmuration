//! "Ignore" ends DJI's link (rust/app/src/dji_off.rs), with a made-up program: when it is started and told to put the radio back

use std::os::unix::fs::PermissionsExt;
use std::thread::sleep;

use home_pages::dji_off::{NOTE, REQUEST, SWITCH};
use home_pages::receive::About;

use super::remote::{center, seen, Page};
use super::*;

/// Goes on until the request is gone, like rest.rs
fn program(w: &World) {
    let dir = w.0.join("vendor/tinkerglass/current/mods/home/bin");
    fs::create_dir_all(&dir).unwrap();
    let root = w.0.display();
    let text = format!(
        "#!/bin/sh\ncd '{root}'\necho \"$1 $2\" >> rests\n[ $2 = back ] && rm -f {NOTE} && exit 0\n[ -e refuse ] && exit 2\n\
         echo {BOOT} > {NOTE}\nwhile [ -e {REQUEST} ]; do sleep 0.01; done\nrm -f {NOTE}\nexit 0\n"
    );
    fs::write(dir.join("home"), text).unwrap();
    fs::set_permissions(dir.join("home"), fs::Permissions::from_mode(0o755)).unwrap();
}

fn rests(w: &World) -> String {
    fs::read_to_string(w.0.join("rests")).unwrap_or_default()
}

fn until(app: &mut App, what: &str, is: impl Fn(&App) -> bool) {
    for _ in 0..500 {
        if is(app) {
            return;
        }
        sleep(Duration::from_millis(10));
        app.tick();
    }
    panic!("never: {what}");
}

fn ready(w: &World) -> App {
    ["rests", "refuse", REQUEST, NOTE].iter().for_each(|f| w.away(f));
    let mut app = w.calm(Air::StateUnknown);
    app.screen = Screen::unseen(c"home");
    app
}

fn off(w: &World) -> App {
    let mut app = ready(w);
    app.dji_off_begins(0);
    until(&mut app, "it is off", |_| w.0.join(NOTE).exists());
    assert!(app.receive.link_end.is_off && rests(w) == "--rest off\n");
    app
}

pub fn all(w: &World) {
    program(w);
    let mut app = ready(w);
    later(&mut app, 1500);
    assert!(!app.receive.link_end.may && rests(w).is_empty(), "off as delivered");
    w.put(SWITCH, "on\n");
    later(&mut app, 1500);
    assert!(app.receive.link_end.may && rests(w).is_empty());
    w.away(SWITCH);

    let mut app = off(w);
    later(&mut app, 3000);
    assert!(app.receive.link_end.is_off, "it stays off");
    app.place = Place::Dji;
    until(&mut app, "DJI's page has its radio", |a| !a.receive.link_end.is_off);
    assert!(!w.0.join(NOTE).exists());

    from_a_browser(w);
    still_answered_for(w);

    // a receiver waits for it
    let mut app = off(w);
    w.air(Air::Nothing);
    app.start(r5());
    assert!(!w.want().contains("source=analog"), "not while DJI's radio is off");
    until(&mut app, "it is back, and then the receiver", |a| !a.receive.link_end.is_off);
    later(&mut app, 500);
    assert!(w.want().contains("source=analog"), "{}", w.want());

    // Home ends
    let mut app = off(w);
    app.dji_off_ends();
    until(&mut app, "back", |a| !a.receive.link_end.is_off);

    let mut app = ready(w);
    w.put("refuse", "");
    app.dji_off_begins(0);
    until(&mut app, "refused", |a| !a.receive.link_end.is_off);
    assert_eq!(app.notice, "Link not ended: drone state changed");

    // the program and the Home before this one were killed
    let mut app = ready(w);
    w.put(NOTE, &format!("{BOOT}\n"));
    later(&mut app, 1100);
    until(&mut app, "put back", |_| rests(w) == "--rest back\n" && !w.0.join(NOTE).exists());
    until(&mut app, "seen", |a| !a.receive.link_end.is_off);
    ["rests", "refuse", REQUEST, NOTE].iter().for_each(|f| w.away(f));
    fs::remove_file(w.0.join("vendor/tinkerglass/current/mods/home/bin/home")).unwrap();
}

/// The question whether the link ends, by the wearer
fn asked(w: &World) -> App {
    ["rests", "refuse", REQUEST, NOTE].iter().for_each(|f| w.away(f));
    let mut app = w.fresh(Air::StateUnknown);
    let dji = fs::read_to_string(w.0.join("run/radio/dji")).unwrap();
    w.put("run/radio/dji", &dji.replace("lost=0\n", "lost=0\nlosses=0\n"));
    app.screen = Screen::unseen(c"home");
    w.put(SWITCH, "on\n");
    later(&mut app, 1500);
    w.away(SWITCH);
    assert!(app.receive.link_end.may && app.search.is_open());
    press(&mut app, Key::Down);
    press(&mut app, Key::Ok);
    assert_eq!((app.place, app.receive.asking.about, app.sel), (Place::Ground, About::EndLink, 0), "{}", app.notice);
    app
}

/// With the login or on the cable it answers like the wearer, "Keep link" in focus for both. A guest never does
fn from_a_browser(w: &World) {
    let mut app = asked(w);
    let mut guest = Page { is_guest: true, ..Page::default() };
    for key in ["right", "ok", "back"] {
        guest.tap(w, &mut app, key);
        assert_eq!((app.place, app.sel), (Place::Ground, 0), "{key}");
    }
    for spot in seen(&mut app) {
        guest.click(w, &mut app, center(&spot));
        assert_eq!((app.place, app.sel), (Place::Ground, 0), "{spot:?}");
    }
    let mut app = asked(w);
    Page::default().tap(w, &mut app, "ok");
    assert_ne!(app.place, Place::Ground);
    assert!(!w.0.join(REQUEST).exists() && rests(w).is_empty(), "the first press keeps the link");
    let (mut app, mut known) = (asked(w), Page::default());
    known.tap(w, &mut app, "right");
    known.tap(w, &mut app, "ok");
    until(&mut app, "the known one ends it", |_| w.0.join(NOTE).exists() && rests(w) == "--rest off\n");
    app.dji_off_ends();
    until(&mut app, "back", |a| !a.receive.link_end.is_off);
}

/// DJI's user interface says "lost", and then nothing of the link until its radio is there: a receiver is not asked about again
fn still_answered_for(w: &World) {
    let mut app = asked(w);
    press(&mut app, Key::Right);
    press(&mut app, Key::Ok);
    until(&mut app, "it is off", |_| w.0.join(NOTE).exists());
    says_lost(w);
    later(&mut app, 500);
    assert!(!app.receive.lost_one(), "it was answered for");
    app.start(r5());
    assert_ne!(app.place, Place::Ground, "asked again");
    until(&mut app, "back", |a| !a.receive.link_end.is_off);
    says_lost(w);
    later(&mut app, 1000);
    assert!(w.want().contains("source=analog") && app.place != Place::Ground, "{:?} {} {}", app.place, app.notice, w.want());
    // the next loss of this made-up world is another one
    w.away("run/radio/answered");
}

fn says_lost(w: &World) {
    let (pid, at) = (std::process::id(), tg::since_power_on());
    let text = format!("boot={BOOT}\npid={pid}\nlinked=-1\narmed=-1\nlost=1\nlosses=1\nunit=0\nowes=0\ntype=126\naircraft=\nat={at}\n");
    w.put("run/radio/dji", &text);
}
