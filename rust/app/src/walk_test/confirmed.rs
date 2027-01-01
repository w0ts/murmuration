//! What is deleted, exported or marked is the recording that the page was opened for, whatever the card has by now: its place in the
//! list is another one's as soon as a newer file is there.

use std::os::unix::fs::PermissionsExt;

use home_pages::recordings::MISSING;

use super::*;

const ASKED: &str = "DJI_0998.MOV";
const NEWER: &str = "DJI_0999.MOV";

fn path(w: &World, name: &str) -> PathBuf {
    w.0.join("DCIM/100MEDIA").join(name)
}

/// One that was recorded so long ago
fn record(w: &World, name: &str, seconds: u64) {
    fs::copy(path(w, "DJI_0101.MOV"), path(w, name)).unwrap();
    File::options().write(true).open(path(w, name)).unwrap().set_modified(SystemTime::now() - Duration::from_secs(seconds)).unwrap();
}

fn is_there(w: &World, name: &str) -> bool {
    path(w, name).exists()
}

fn nth(app: &App, name: &str) -> Option<usize> {
    app.recordings.clips.list.iter().position(|c| c.name.ends_with(name))
}

/// The recording's own page, from the list of them
fn page(w: &World) -> App {
    w.away(&format!("DCIM/100MEDIA/{NEWER}"));
    record(w, ASKED, 60);
    let mut app = w.calm(Air::Nothing);
    app.enter(Place::Clips, 0);
    let at = nth(&app, ASKED).unwrap();
    app.enter(Place::Clip, at);
    app
}

fn question(w: &World) -> App {
    let mut app = page(w);
    app.enter(Place::ClipDelete, app.at);
    app
}

/// Another card, or a computer had this one
fn newer(w: &World, app: &mut App) {
    record(w, NEWER, 30);
    app.look_at_card();
}

fn yes(app: &mut App) {
    app.key_down(Key::Down);
    app.now += 500;
    app.key_down(Key::Ok);
}

fn a_newer_one_stays(w: &World) {
    let mut app = question(w);
    newer(w, &mut app);
    assert_eq!((app.place, Some(app.at)), (Place::ClipDelete, nth(&app, ASKED)));
    yes(&mut app);
    assert_eq!((is_there(w, ASKED), is_there(w, NEWER)), (false, true), "{}", app.notice);
    assert_eq!((app.place, &*app.notice), (Place::Clips, "Recording deleted"));
}

fn one_that_is_gone(w: &World) {
    let mut app = question(w);
    fs::remove_file(path(w, ASKED)).unwrap();
    newer(w, &mut app);
    assert_eq!((app.place, &*app.notice), (Place::Clips, MISSING));
    assert!(is_there(w, NEWER));

    // nobody has looked at the card since: another recording has its name
    let mut app = question(w);
    record(w, ASKED, 4000);
    yes(&mut app);
    assert_eq!((app.place, &*app.notice, is_there(w, ASKED)), (Place::Clips, MISSING, true));
}

fn a_card_that_comes_back(w: &World) {
    let mut app = question(w);
    let folders = ["DCIM", "OpenOFDM"].map(|name| (w.0.join(name), w.0.join(format!("{name}.away"))));
    folders.iter().for_each(|(card, away)| fs::rename(card, away).unwrap());
    app.look_at_card();
    assert_eq!(app.place, Place::ClipDelete);
    yes(&mut app);
    folders.iter().for_each(|(card, away)| fs::rename(away, card).unwrap());
    assert!(is_there(w, ASKED));
    newer(w, &mut app);
    assert_eq!((app.place, Some(app.at)), (Place::ClipDelete, nth(&app, ASKED)));
    yes(&mut app);
    assert_eq!((is_there(w, ASKED), is_there(w, NEWER)), (false, true), "{}", app.notice);
}

fn cancel_deletes_nothing(w: &World) {
    let mut app = question(w);
    app.key_down(Key::Ok);
    assert_eq!((app.place, is_there(w, ASKED), &*app.notice), (Place::Clip, true, ""));
}

fn one_that_is_exported_stays(w: &World) {
    let mut app = question(w);
    let program = w.0.join("exports");
    fs::write(&program, "#!/bin/sh\nexec sleep 5\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let name = app.recordings.clips.list[app.at].name.clone();
    app.recordings.making.begin(&program, &path(w, ASKED), &name, false, app.now).unwrap();
    yes(&mut app);
    assert_eq!((app.place, &*app.notice, is_there(w, ASKED)), (Place::Clip, "Not deleted: export running", true));
}

fn the_mark_goes_with_it(w: &World) {
    let mut app = page(w);
    newer(w, &mut app);
    let before = app.recordings.favourites.count();
    app.turn_favourite(app.at);
    let marked = |app: &App, name: &str| app.recordings.favourites.has(&app.recordings.clips.list[nth(app, name).unwrap()]);
    assert_eq!((marked(&app, ASKED), marked(&app, NEWER)), (true, false), "{}", app.notice);
    app.enter(Place::ClipDelete, app.at);
    yes(&mut app);
    assert_eq!((is_there(w, ASKED), app.recordings.favourites.count()), (false, before));
}

/// "Drone off?" is asked before an export: the answer is for the same recording
fn the_question_before_an_export(w: &World) {
    let mut app = page(w);
    let at = app.at;
    let wishes = app.playing(false, |play, a| play.ask_make(a, at));
    app.grant_all(wishes);
    assert_eq!(app.place, Place::PlayAsk);
    newer(w, &mut app);
    let is = nth(&app, ASKED);
    assert_eq!((Some(app.at), Some(app.play.clip())), (is, is));
    app.key_down(Key::Back);
    assert_eq!((app.place, Some(app.at)), (Place::Clip, is));
}

pub(super) fn all(w: &World) {
    a_newer_one_stays(w);
    one_that_is_gone(w);
    a_card_that_comes_back(w);
    cancel_deletes_nothing(w);
    one_that_is_exported_stays(w);
    the_mark_goes_with_it(w);
    the_question_before_an_export(w);
    [ASKED, NEWER].iter().for_each(|name| w.away(&format!("DCIM/100MEDIA/{name}")));
}
