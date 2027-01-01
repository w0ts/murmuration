//! What the User has chosen counts from Home's first picture on, not only after a page or a button has looked at it.

use super::*;
use home_pages::parts::HOME;

const INSTALLED: &str = "vendor/tinkerglass/current/settings";
const KEPT: &str = "data/tinkerglass/config/home.conf";

pub(super) fn are_there_from_the_start(w: &World) {
    fs::create_dir_all(w.0.join("data/tinkerglass/config")).unwrap();
    let before = fs::read_to_string(w.0.join(KEPT)).ok();
    let app = w.fresh(Air::Nothing);
    let given = app.own_setting("background").to_owned();
    assert_ne!(given, "Stars", "the test needs a choice that is not the delivered one");
    let kept = "background=Stars\nup_down=Swapped everywhere\nflock=on\nflock_rate=60 fps\nvolume=20\n";
    w.put(KEPT, kept);
    let mut app = w.fresh(Air::Nothing);
    let now = |app: &App| ["background", "volume"].map(|key| app.own_setting(key).to_owned());
    assert_eq!(now(&app), ["Stars", "20"], "from the start");
    // a setting that is gone does nothing: no flock and no word of it, and Down is down in the menus, too
    assert!(app.parts.find(HOME).unwrap().fields.iter().all(|f| !f.key.starts_with("flock")) && app.notice.is_empty());
    app.enter(Place::General, 0);
    (app.rail, app.sel) = (false, 0);
    press(&mut app, Key::Down);
    assert_eq!((app.place, app.sel), (Place::General, 1));
    // a button looks at them again and writes its own one, as the front camera's does: nothing else changes, on the screen and in the file
    let own = app.parts.place(HOME).unwrap();
    app.parts.list[own].look_at_settings();
    assert!(app.set(own, "all", "on"));
    assert_eq!(now(&app), ["Stars", "20"], "after a button");
    assert_eq!(fs::read_to_string(w.0.join(KEPT)).unwrap(), format!("{kept}all=1\n"));
    // Settings opens at once: what a computer has changed meanwhile is read when its first picture is there, before any other key
    let both = redraw::Both::new(w);
    both.open(&mut app, false);
    app.go(Place::Home, 0);
    app.draw();
    w.put(KEPT, "background=Dusk\nvolume=40\n");
    app.open_settings();
    assert_eq!((app.place, now(&app)), (Place::Status, ["Stars", "20"].map(String::from)), "not read before the picture");
    app.draw();
    assert_eq!(now(&app), ["Dusk", "40"]);
    assert!(app.dirty, "and the page is looked at again");
    // hidden there is no picture to wait for
    app.screen = None;
    w.put(KEPT, "background=Stars\nvolume=20\n");
    app.open_settings();
    assert_eq!(now(&app), ["Stars", "20"]);
    match before {
        Some(text) => w.put(KEPT, &text),
        None => w.away(KEPT),
    }
    says_what_the_camera_is(w);
}

/// The row is what Home does: as long as nobody can say what was chosen that is off, and "on" can be chosen again
fn says_what_the_camera_is(w: &World) {
    let before = fs::read_to_string(w.0.join(KEPT)).ok();
    // as mods/home/mod.json has it
    let installed = fs::read_to_string(w.0.join(INSTALLED)).unwrap();
    w.put(INSTALLED, &format!("{installed}bool\thome\tsee_through\t1\tFront camera\nlive\thome\tsee_through\n"));
    let said = |app: &mut App, what: &str| {
        let page = web::ask(w, app, &format!("change\npage\n{}\n0", Place::Group as i32));
        let row = web::row(&page, "Front camera");
        assert_eq!(row.ends_with("\nOn"), app.wants_room(), "{what}: {row}");
        app.wants_room()
    };
    w.away(KEPT);
    let mut app = w.calm(Air::Nothing);
    assert!(said(&mut app, "as delivered"));
    fs::create_dir(w.0.join(KEPT)).unwrap();
    assert!(!said(&mut app, "not given") && !said(&mut w.calm(Air::Nothing), "not given, after a restart"));
    fs::remove_dir(w.0.join(KEPT)).unwrap();
    w.put(KEPT, "volume=20\nsee_thr");
    assert!(!said(&mut w.calm(Air::Nothing), "cut off") && !said(&mut w.calm(Air::Nothing), "after another restart"));
    let mut app = w.calm(Air::Nothing);
    let own = app.parts.place(HOME).unwrap();
    assert!(app.set(own, home_pages::behind::ROOM, "on") && said(&mut app, "turned on") && said(&mut w.calm(Air::Nothing), "turned on, after a restart"));
    w.away(&format!("{KEPT}.broken"));
    w.put(INSTALLED, &installed);
    match before {
        Some(text) => w.put(KEPT, &text),
        None => w.away(KEPT),
    }
}
