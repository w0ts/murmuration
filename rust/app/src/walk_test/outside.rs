//! Files on the card come and go without Home, by the web page, the share or a cable: what is on the screen follows by itself.

use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::sync::atomic::Ordering;
use std::thread::sleep;
use std::time::Instant;

use home_pages::clips::Clip;
use home_pages::home::Ground;
use home_pages::previews;
use home_pages::slot::CARD;

use super::*;
use crate::card_look::SLEEPS_MS;

fn path(w: &World, name: &str) -> PathBuf {
    w.0.join("DCIM/100MEDIA").join(name)
}

pub(super) fn put(w: &World, name: &str, ago: u64) {
    fs::copy(path(w, "DJI_0101.MOV"), path(w, name)).unwrap();
    File::options().write(true).open(path(w, name)).unwrap().set_modified(SystemTime::now() - Duration::from_secs(ago)).unwrap();
}

/// So long it takes at most. The joystick may be pressed meanwhile: only the page is looked at
fn soon(app: &mut App) {
    for _ in 0..4000 / STEP_MS {
        app.now += STEP_MS;
        app.card_tick();
        looked(app);
    }
}

fn names(app: &App) -> Vec<String> {
    app.recordings.clips.list.iter().map(|c| c.title().into_owned()).collect()
}

fn picture(app: &App, clip: &Clip) -> PathBuf {
    previews::file(&app.places.previews(), clip)
}

fn open(w: &World, place: Place) -> App {
    [("DJI_0991.MOV", 90), ("DJI_0992.MOV", 80), ("DJI_0993.MOV", 70)].iter().for_each(|(name, ago)| put(w, name, *ago));
    let mut app = w.calm(Air::Nothing);
    app.screen = Screen::unseen(c"home");
    app.go(place, 0);
    app.recordings.shown.seen = 0..3;
    assert_eq!(names(&app)[..3], ["DJI_0993", "DJI_0992", "DJI_0991"]);
    fs::create_dir_all(app.places.previews()).unwrap();
    app.recordings.clips.list[..3].iter().for_each(|c| fs::write(picture(&app, c), "x").unwrap());
    app
}

pub(super) fn files_come_and_go(w: &World) {
    fs::create_dir_all(w.0.join("proc")).unwrap();
    w.put("proc/mounts", &format!("x {CARD} exfat rw 0 0\n"));
    for place in [Place::Home, Place::Clips] {
        let mut app = open(w, place);
        let was = app.recordings.clips.clone();
        // on the second one, by the joystick
        (app.focus.line, app.focus.at) = (Line::Clip, 2);
        app.sel = if place == Place::Clips { 1 } else { 0 };
        app.recordings.shown.pressed_at = Some(app.now);
        fs::remove_file(path(w, "DJI_0993.MOV")).unwrap();
        soon(&mut app);
        assert_eq!((names(&app)[0].as_str(), app.recordings.clips.total), ("DJI_0992", was.total - 1), "{place:?}");
        assert_eq!([0, 1, 2].map(|i| picture(&app, &was.list[i]).exists()), [false, true, true], "{place:?}: the small pictures");
        if place == Place::Clips {
            assert_eq!((app.sel, app.recordings.shown.pressed_at.is_some()), (0, true), "the joystick stays on its recording");
        } else {
            assert_eq!(app.focus.at, 1, "the joystick stays on its recording");
        }
        // that one goes, too: nothing plays that was not pressed
        fs::remove_file(path(w, "DJI_0992.MOV")).unwrap();
        soon(&mut app);
        assert_eq!(names(&app)[0], "DJI_0991");
        assert!(place == Place::Home || app.recordings.shown.pressed_at.is_none());
        // one comes; it takes a few seconds, no longer
        app.recordings.shown.pressed_at = None;
        put(w, "DJI_0994.MOV", 20);
        soon(&mut app);
        assert_eq!(names(&app)[..2], ["DJI_0994", "DJI_0991"], "{place:?}");
        ["DJI_0991.MOV", "DJI_0994.MOV"].iter().for_each(|name| fs::remove_file(path(w, name)).unwrap());
    }
    last_ones(w);
    not_now(w);
    no_press_waits(w);
    small_pictures_stay(w);
    looked_at_meanwhile(w);
    the_web_page_asks(w);
    another_is_not_opened(w);
    nobody_knows_the_link(w);
    w.away("proc/mounts");
}

/// The last of the list goes while the joystick is on it, and on Home it is on "All recordings"
fn last_ones(w: &World) {
    let mut app = open(w, Place::Clips);
    put(w, "DJI_0001.MOV", 100_000_000);
    soon(&mut app);
    app.sel = app.recordings.clips.list.len() as i32 - 1;
    fs::remove_file(path(w, "DJI_0001.MOV")).unwrap();
    soon(&mut app);
    assert_eq!(app.sel, app.recordings.clips.list.len() as i32 - 1);
    app.sel = gallery::SETTING;
    fs::remove_file(path(w, "DJI_0993.MOV")).unwrap();
    soon(&mut app);
    assert_eq!((app.sel, names(&app)[0].as_str()), (gallery::SETTING, "DJI_0992"));
}

/// A receiver has the goggles for itself, and what is not on the screen can wait
fn not_now(w: &World) {
    let mut app = open(w, Place::Home);
    app.screen = None;
    fs::remove_file(path(w, "DJI_0993.MOV")).unwrap();
    soon(&mut app);
    assert_eq!(names(&app)[0], "DJI_0993", "nobody sees it");
    ["DJI_0991.MOV", "DJI_0992.MOV"].iter().for_each(|name| fs::remove_file(path(w, name)).unwrap());

    put(w, "DJI_0993.MOV", 70);
    let (mut app, lock) = w.analog();
    app.screen = Screen::unseen(c"home");
    app.go(Place::Home, 0);
    assert!(app.has_radio() && names(&app)[0] == "DJI_0993");
    fs::remove_file(path(w, "DJI_0993.MOV")).unwrap();
    soon(&mut app);
    assert_eq!(names(&app)[0], "DJI_0993", "a receiver runs");
    // neither when one that was being recorded is gone
    app.recordings.movies.borrow_mut()[0].state = movie::State::Recording;
    soon(&mut app);
    assert_eq!(names(&app)[0], "DJI_0993", "a receiver runs");
    drop(lock);
    w.away("run/radio/status");
}

fn clear(w: &World) {
    ["DJI_0991.MOV", "DJI_0992.MOV", "DJI_0993.MOV", "DJI_0994.MOV"].iter().for_each(|name| w.away(&format!("DCIM/100MEDIA/{name}")));
}

fn has_length(app: &mut App, i: usize) -> bool {
    app.with_home(|h| gallery::length(h, i)).is_some_and(|(text, _)| text.contains(':'))
}

/// The card sleeps, or somebody writes to it: listing it, and reading what is new, takes long
fn no_press_waits(w: &World) {
    const SLEEPS: u64 = 200;
    let mut app = open(w, Place::Clips);
    let whole = fs::read(path(w, "DJI_0101.MOV")).unwrap();
    SLEEPS_MS.store(SLEEPS, Ordering::Relaxed);
    let mut longest = Duration::ZERO;
    let mut until = |app: &mut App, is: &dyn Fn(&mut App) -> bool| {
        for _ in 0..500 {
            app.now += STEP_MS;
            let began = Instant::now();
            app.card_tick();
            longest = longest.max(began.elapsed());
            if is(app) {
                return;
            }
            sleep(Duration::from_millis(10));
        }
        panic!("it does not come: {:?}", &names(app)[..3]);
    };
    fs::remove_file(path(w, "DJI_0993.MOV")).unwrap();
    fs::write(path(w, "DJI_0994.MOV"), &whole[..4096]).unwrap();
    until(&mut app, &|app| names(app)[..2] == ["DJI_0994", "DJI_0992"] && app.recordings.movies.borrow()[0].state == movie::State::Recording);
    fs::write(path(w, "DJI_0994.MOV"), &whole).unwrap();
    until(&mut app, &|app| has_length(app, 0));
    SLEEPS_MS.store(0, Ordering::Relaxed);
    assert!(longest < Duration::from_millis(SLEEPS / 2), "a press waits {longest:?}");
    clear(w);
}

/// Somebody else has looked at the card since the thread has: what is newer stays
fn looked_at_meanwhile(w: &World) {
    let mut app = open(w, Place::Clips);
    /// The whole card is listed in this look: the next one is so far away
    const WATCHED_MS: i64 = 2900;
    SLEEPS_MS.store(100, Ordering::Relaxed);
    fs::remove_file(path(w, "DJI_0993.MOV")).unwrap();
    while app.recordings.looking.is_none() || app.next.watch - app.now < WATCHED_MS {
        app.now += STEP_MS;
        app.card_tick();
    }
    sleep(Duration::from_millis(50));
    put(w, "DJI_0994.MOV", 20);
    app.look_at_card();
    looked(&app);
    app.card_tick();
    SLEEPS_MS.store(0, Ordering::Relaxed);
    assert_eq!(names(&app)[..2], ["DJI_0994", "DJI_0992"]);
    clear(w);
}

fn browser(w: &World) -> UnixStream {
    let mut line = UnixStream::connect(w.0.join("run/home/web.sock")).unwrap();
    line.write_all(b"change\nclips").unwrap();
    line.shutdown(Shutdown::Write).unwrap();
    line.set_nonblocking(true).unwrap();
    line
}

/// The answer, and the longest that a press waited for it. Each round takes `ms`
fn answered(app: &mut App, mut line: UnixStream, ms: i64) -> (String, Duration) {
    let (mut got, mut longest) = (Vec::new(), Duration::ZERO);
    for _ in 0..500 {
        app.now += ms;
        let began = Instant::now();
        app.card_tick();
        app.web_step();
        longest = longest.max(began.elapsed());
        if line.read_to_end(&mut got).is_ok() && !got.is_empty() {
            return (String::from_utf8(got).unwrap(), longest);
        }
        sleep(Duration::from_millis(5));
    }
    panic!("no answer");
}

/// The page asks again and again: no press waits, and it is shown what is on the card then
fn the_web_page_asks(w: &World) {
    const SLEEPS: u64 = 200;
    let mut app = open(w, Place::Home);
    app.screen = None;
    fs::remove_file(path(w, "DJI_0993.MOV")).unwrap();
    put(w, "DJI_0994.MOV", 20);
    SLEEPS_MS.store(SLEEPS, Ordering::Relaxed);
    let (page, longest) = answered(&mut app, browser(w), 5);
    assert!(longest < Duration::from_millis(SLEEPS / 2), "a press waits {longest:?}");
    assert!(!page.contains("DJI_0993") && page.contains("DJI_0994") && page.contains("DJI_0992"), "{page}");
    // it deletes one while the card is still looked at for the page: that one is not shown again
    let line = browser(w);
    app.web_step();
    sleep(Duration::from_millis(50));
    SLEEPS_MS.store(0, Ordering::Relaxed);
    fs::remove_file(path(w, "DJI_0992.MOV")).unwrap();
    app.look_at_card();
    let (page, _) = answered(&mut app, line, 5);
    assert!(!page.contains("DJI_0992") && page.contains("DJI_0994"), "{page}");
    // the card does not come for long: what is known is shown, and the page asks again
    SLEEPS_MS.store(SLEEPS, Ordering::Relaxed);
    let (page, longest) = answered(&mut app, browser(w), 1000);
    assert!(longest < Duration::from_millis(SLEEPS / 2) && page.contains("DJI_0994") && page.contains("\"more\":true"), "{longest:?} {page}");
    SLEEPS_MS.store(0, Ordering::Relaxed);
    clear(w);
}

/// Nobody knows about what cannot be read, nor about what is on another card
fn small_pictures_stay(w: &World) {
    let mut app = open(w, Place::Clips);
    let was = app.recordings.clips.list.clone();
    let there = |app: &App| [0, 1, 2].map(|i| picture(app, &was[i]).exists());
    let folder = w.0.join("DCIM/100MEDIA");
    let may = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
    may(0o000);
    soon(&mut app);
    app.look_at_card();
    soon(&mut app);
    may(0o755);
    assert_eq!(there(&app), [true; 3], "the folder cannot be read");
    app.look_at_card();
    // another card is in, and nobody has seen that there was none
    let moved = ["DCIM", "OpenOFDM"].map(|dir| (w.0.join(dir), w.0.join(format!("{dir}.first"))));
    moved.iter().filter(|(from, _)| from.exists()).for_each(|(from, to)| fs::rename(from, to).unwrap());
    fs::create_dir_all(&folder).unwrap();
    fs::copy(w.0.join("DCIM.first/100MEDIA/DJI_0101.MOV"), folder.join("DJI_0991.MOV")).unwrap();
    soon(&mut app);
    soon(&mut app);
    assert_eq!((names(&app), there(&app)), (vec!["DJI_0991".to_string()], [true; 3]), "another card");
    fs::remove_dir_all(w.0.join("DCIM")).unwrap();
    moved.iter().filter(|(_, to)| to.exists()).for_each(|(from, to)| fs::rename(to, from).unwrap());
    // one that went while another page was open, and somebody looked at the card before
    app.look_at_card();
    fs::remove_file(path(w, "DJI_0992.MOV")).unwrap();
    app.look_at_card();
    soon(&mut app);
    assert_eq!(there(&app), [true, false, true], "that one is gone");
    clear(w);
}

/// The joystick is held on one, and the list becomes another one by any look at the card
fn another_is_not_opened(w: &World) {
    let mut app = open(w, Place::Clips);
    (app.sel, app.recordings.shown.pressed_at) = (1, Some(app.now));
    put(w, "DJI_0994.MOV", 20);
    app.look_at_card();
    assert_eq!((app.sel, app.recordings.shown.pressed_at.is_some()), (2, true), "still on the same one");
    fs::remove_file(path(w, "DJI_0992.MOV")).unwrap();
    app.look_at_card();
    assert_eq!(app.recordings.shown.pressed_at, None, "it is on another one now");
    clear(w);
}

/// A drone may be flying: only what is on the screen is looked at, and the card is not listed
fn nobody_knows_the_link(w: &World) {
    let whole = fs::read(path(w, "DJI_0101.MOV")).unwrap();
    let mut app = open(w, Place::Clips);
    fs::write(path(w, "DJI_0994.MOV"), &whole[..4096]).unwrap();
    app.look_at_card();
    w.air(Air::Silent);
    later(&mut app, 1000);
    assert_eq!((app.ground_now(), app.has_radio()), (Ground::Unknown, false));
    app.recordings.shown.seen = 0..4;
    fs::remove_file(path(w, "DJI_0992.MOV")).unwrap();
    soon(&mut app);
    assert_eq!(names(&app)[..3], ["DJI_0994", "DJI_0993", "DJI_0992"], "the card is listed");
    fs::write(path(w, "DJI_0994.MOV"), &whole).unwrap();
    soon(&mut app);
    assert!(has_length(&mut app, 0), "the recording has ended");
    assert_eq!(names(&app)[..3], ["DJI_0994", "DJI_0993", "DJI_0992"], "the card is listed at its end");
    // gone in the middle of it
    app.recordings.movies.borrow_mut()[0].state = movie::State::Recording;
    fs::remove_file(path(w, "DJI_0994.MOV")).unwrap();
    soon(&mut app);
    assert_eq!(names(&app)[..3], ["DJI_0994", "DJI_0993", "DJI_0992"], "the card is listed for one that is gone");
    w.air(Air::Nothing);
    later(&mut app, 1000);
    soon(&mut app);
    assert_eq!(names(&app)[..2], ["DJI_0993", "DJI_0991"], "nothing flies");
    clear(w);
}
