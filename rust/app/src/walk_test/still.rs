//! The recording that is being made has no index yet: it is not a broken one, and its length comes by itself when it has ended.

use home_pages::web;

use super::*;

fn write(file: &Path, bytes: &[u8], ago: u64) {
    fs::write(file, bytes).unwrap();
    File::options().write(true).open(file).unwrap().set_modified(SystemTime::now() - Duration::from_secs(ago)).unwrap();
}

/// What the first tile of the recordings says
fn said(app: &mut App) -> String {
    app.with_home(|h| gallery::length(h, 0)).map_or(String::new(), |(text, _)| text)
}

pub(super) fn a_recording_that_is_being_made(w: &World) {
    let folder = w.0.join("DCIM/100MEDIA");
    let (whole, new) = (fs::read(folder.join("DJI_0101.MOV")).unwrap(), folder.join("DJI_0997.MOV"));
    let length = movie::time(movie::read(&folder.join("DJI_0101.MOV")).ms);
    for place in [Place::Home, Place::Clips] {
        write(&new, &whole[..4096], 0);
        let mut app = w.calm(Air::Nothing);
        app.go(place, 0);
        app.look_at_card();
        app.recordings.shown.seen = 0..1; // as drawing the page says it
        later(&mut app, 500);
        assert_eq!(said(&mut app), "Recording", "{place:?} {:?}", app.place);
        // it grows
        write(&new, &whole[..8192], 1);
        later(&mut app, 3000);
        assert_eq!(said(&mut app), "Recording", "{place:?} {:?}", app.place);
        app.with_home(|h| assert!(web::show_clips(h, web::May::Change, "", false).contains("\"long\":\"Recording\"")));
        // it has ended, and nobody has pressed anything
        write(&new, &whole, 0);
        later(&mut app, 3000);
        assert_eq!(said(&mut app), length, "{place:?} {:?}", app.place);
        // the power went in the middle: no index, and nobody writes to it
        write(&new, &whole[..4096], 60);
        app.look_at_card();
        later(&mut app, 500);
        assert_eq!(said(&mut app), "Not playable", "{place:?} {:?}", app.place);
        // it was looked at while it was new, and nothing has come since
        app.recordings.movies.borrow_mut()[0].state = movie::State::Recording;
        later(&mut app, 3000);
        assert_eq!(said(&mut app), "Not playable", "{place:?} {:?}", app.place);
    }
    fs::remove_file(new).unwrap();
}

/// On its own page, which has only the one: its length comes there, too, and the page stays open on it
pub(super) fn on_its_own_page(w: &World) {
    let folder = w.0.join("DCIM/100MEDIA");
    let (whole, new) = (fs::read(folder.join("DJI_0101.MOV")).unwrap(), folder.join("DJI_0997.MOV"));
    write(&new, &whole[..4096], 0);
    let mut app = w.calm(Air::Nothing);
    app.enter(Place::Clips, 0);
    app.look_at_card();
    app.recordings.shown.seen = 0..1;
    later(&mut app, 200);
    app.enter(Place::Clip, 0);
    assert_eq!(said(&mut app), "Recording");
    write(&new, &whole, 0);
    later(&mut app, 3000);
    assert_eq!((app.place, app.at, &*app.notice), (Place::Clip, 0, ""));
    assert!(said(&mut app).contains(':'), "{}", said(&mut app));
    assert_eq!(app.recordings.clips.list[0].bytes, whole.len() as i64);
    assert_eq!(app.recordings.open.as_ref(), app.recordings.clips.list.first());

    // and when somebody else looks at the card meanwhile, as a browser does
    write(&new, &whole[..4096], 0);
    let mut app = w.calm(Air::Nothing);
    app.enter(Place::Clips, 0);
    app.look_at_card();
    app.recordings.shown.seen = 0..1;
    later(&mut app, 200);
    app.enter(Place::Clip, 0);
    write(&new, &whole[..8192], 0);
    app.look_at_card();
    assert_eq!((app.place, app.at, &*app.notice), (Place::Clip, 0, ""), "it is the same recording");
    fs::remove_file(new).unwrap();
}

pub(super) fn two_at_once(w: &World) {
    let folder = w.0.join("DCIM/100MEDIA");
    let whole = fs::read(folder.join("DJI_0101.MOV")).unwrap();
    let [goes_on, ends] = ["DJI_0997.MOV", "DJI_0996.MOV"].map(|name| folder.join(name));
    write(&goes_on, &whole[..4096], 0);
    write(&ends, &whole[..4096], 1);
    let mut app = w.calm(Air::Nothing);
    app.go(Place::Home, 0);
    later(&mut app, 500);
    let says = |app: &mut App| [0, 1].map(|i| app.with_home(|h| gallery::length(h, i)).map_or(String::new(), |(text, _)| text));
    assert_eq!(says(&mut app), ["Recording", "Recording"]);
    write(&ends, &whole, 1);
    write(&goes_on, &whole[..8192], 0);
    later(&mut app, 3000);
    let now = says(&mut app);
    assert!(now[0] == "Recording" && now[1].contains(':'), "{now:?}");
    [goes_on, ends].iter().for_each(|f| fs::remove_file(f).unwrap());
}

/// The clock was set while it recorded: its last time says nothing, but it grows
pub(super) fn the_clock_jumps(w: &World) {
    let folder = w.0.join("DCIM/100MEDIA");
    let (whole, new) = (fs::read(folder.join("DJI_0101.MOV")).unwrap(), folder.join("DJI_0997.MOV"));
    const HOUR: u64 = 3600;
    write(&new, &whole[..4096], HOUR);
    let mut app = w.calm(Air::Nothing);
    app.go(Place::Home, 0);
    later(&mut app, 500);
    assert_eq!(said(&mut app), "Not playable");
    write(&new, &whole[..8192], HOUR - 1);
    later(&mut app, 2100);
    assert_eq!(said(&mut app), "Recording");
    write(&new, &whole[..9000], HOUR - 2);
    app.look_at_card();
    assert_eq!(said(&mut app), "Recording", "also after a look at the whole card");
    later(&mut app, 5000);
    assert_eq!(said(&mut app), "Not playable", "nobody writes to it any more");
    write(&new, &whole, HOUR - 3);
    later(&mut app, 3000);
    assert!(said(&mut app).contains(':'), "it has ended whole");
    fs::remove_file(new).unwrap();
}
