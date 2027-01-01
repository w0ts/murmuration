//! Drawing a page changes nothing, whatever the joystick is on: the foot of a page asks what a press would do (press_word.rs). A
//! recording went that way, by a look at "Delete".

use std::collections::BTreeMap;

use super::*;

/// More rows, tiles or answers than any page of the made-up goggles has
const ROWS: i32 = 40;
/// What a press could change. In run/home Home itself says which page is open
const KEPT: [&str; 4] = ["DCIM", "data", "run/radio", "vendor"];

/// The made-up recordings are as large as real ones, with nothing in them
const WHOLE: u64 = 1 << 20;

pub(super) type Files = BTreeMap<PathBuf, (Vec<u8>, u64, SystemTime)>;

fn read(folder: &Path, all: &mut Files) {
    for entry in fs::read_dir(folder).unwrap().map(Result::unwrap) {
        let path = entry.path();
        if path.is_dir() {
            read(&path, all);
        } else if path.is_file() {
            let is = entry.metadata().unwrap();
            let text = if is.len() < WHOLE { fs::read(&path).unwrap() } else { vec![] };
            all.insert(path, (text, is.len(), is.modified().unwrap()));
        }
    }
}

pub(super) fn kept(w: &World) -> Files {
    let mut all = Files::new();
    KEPT.iter().for_each(|folder| read(&w.0.join(folder), &mut all));
    all
}

/// As it was, after a test that changes and deletes. A large file has nothing in it
pub(super) fn put_back(w: &World, was: &Files) {
    let now = kept(w);
    now.keys().filter(|name| !was.contains_key(*name)).for_each(|name| fs::remove_file(name).unwrap());
    for (name, (text, n, at)) in was.iter().filter(|(name, is)| now.get(*name) != Some(is)) {
        fs::write(name, text).unwrap();
        let file = File::options().write(true).open(name).unwrap();
        file.set_len(*n).unwrap();
        file.set_modified(*at).unwrap();
    }
}

fn names(files: &Files) -> Vec<&PathBuf> {
    files.keys().collect()
}

fn open(w: &World, place: Place, at: usize) -> App {
    let mut app = w.calm(Air::Nothing);
    app.go(Place::Home, 0);
    app.screen = Screen::unseen(c"home");
    let on = |id: &str| Service { id: id.into(), name: id.into(), phase: Phase::On, power_on: Some(true), ..Service::default() };
    app.core.now.list = ["backpack", "network"].map(on).into();
    put_on(&mut app, place, at);
    app.craft = Some(at);
    app
}

/// Every page that is drawn, with the focus on each of its rows
pub(super) fn change_nothing(w: &World) {
    w.put("data/home/radios", &format!("radio=1|0|{}\n", "5a".repeat(32)));
    let mut looks = 0;
    for place in PAGES {
        for at in 0..3 {
            let mut app = open(w, place, at);
            app.draw();
            let (was, state) = (kept(w), (app.fleet.clone(), app.is_busy(), app.receive.wanted.clone()));
            for sel in 0..ROWS {
                (app.place, app.at, app.sel, app.held, app.rail) = (place, at, sel, None, false);
                app.draw();
                looks += 1;
                // the row that it went to: the last one from then on
                if Place::list(place as i32).is_some() && app.sel < sel {
                    break;
                }
            }
            let now = kept(w);
            assert_eq!(names(&was), names(&now), "{place:?} {at}: drawing it changed which files there are");
            assert!(was == now, "{place:?} {at}: drawing it wrote into a file");
            assert_eq!((app.fleet.clone(), app.is_busy(), app.receive.wanted.clone()), state, "{place:?} {at}");
            assert!(app.program.is_none() && !app.quit);
        }
    }
    assert!(looks > 300, "{looks}");
    w.away("data/home/radios");
}

/// The way of the User: onto Delete, away again, and then a press
pub(super) fn a_recording_goes_by_a_press(w: &World) {
    let folder = w.0.join("DCIM/100MEDIA");
    let extra = folder.join("DJI_0998.MOV");
    fs::copy(folder.join("DJI_0101.MOV"), &extra).unwrap();
    File::options().write(true).open(&extra).unwrap().set_modified(SystemTime::now() - Duration::from_secs(60)).unwrap();
    let mut app = open(w, Place::Home, 0);
    app.look_at_card();
    let nth = |app: &App| app.recordings.clips.list.iter().position(|c| c.name.ends_with("DJI_0998.MOV"));
    let at = nth(&app).unwrap();
    app.enter(Place::Clip, at);
    app.enter(Place::ClipDelete, at);
    app.draw();
    for key in [Key::Down, Key::Up, Key::Down] {
        app.key_down(key);
        app.draw();
        assert!(extra.exists(), "{key:?}: nobody has pressed OK");
    }
    app.now += 500;
    app.key_down(Key::Ok);
    assert!(!extra.exists() && nth(&app).is_none(), "{}", app.notice);
    assert_eq!((app.place, &*app.notice), (Place::Home, "Recording deleted"));
}
