//! A photo for a drone's tile: with the front camera, and from a browser. No camera is in here, but what it leaves in the display's files

use std::io::Write;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;

use home_pages::previews::Picture;
use home_pages::services::ServiceRow;

use super::drones::choose;
use super::remote::Page as Browser;
use super::*;
use crate::Camera;

pub fn all(w: &World) {
    what_is_left_over(w);
    by_camera(w);
    let cases = [
        (None, "Password", true, true),
        (Some("camera_share=0\n"), "Password", true, false),
        (Some("camera_share=1\n"), "Open", true, true),
        // the pilot's room is not for a TV that gets the goggles' screen only as it did before
        (None, "Off", true, false),
        (None, "", true, false),
        // memory is low: who watches gets DJI's video again
        (None, "Password", false, false),
    ];
    for (set, view, has_video, stays) in cases {
        if let Some(set) = set {
            fs::create_dir_all(w.0.join("config")).unwrap();
            w.put(tg_panel::camera_share::FILE, set);
        }
        nobody_else_sees_the_room(w, (view, has_video), stays);
        w.away(tg_panel::camera_share::FILE);
    }
    the_camera_of_the_goggles(w);
    from_the_browser(w);
}

fn round(app: &mut App) {
    app.now += STEP_MS;
    app.room_step();
    app.shoot_step();
}

fn page_of_the_photo(app: &mut App) {
    app.craft = Some(1);
    app.go(Place::Craft, 0);
    choose(app, "Photo");
    assert_eq!(app.place, Place::Picture);
}

/// Bright and dark, as a room is
fn room() -> Vec<u8> {
    let pixels: Vec<u16> = (0..1280 * 720).map(|i| ((i % 1280 / 20) as u16) << 5).collect();
    Picture::of(1280, 720, &pixels).unwrap().bytes()
}

fn photos(w: &World) -> usize {
    fs::read_dir(w.0.join("data/home/pictures")).map_or(0, Iterator::count)
}

fn is_told(app: &mut App) {
    app.lets_go[1].pressed(Key::Ok);
}

/// Pressed and let go
fn uses(app: &mut App) {
    press(app, Key::Ok);
    for _ in 0..20 {
        app.now += STEP_MS;
        app.press_tick(false);
    }
}

/// After a power cut a photo may be there that no drone has. Without a list nobody knows that
fn what_is_left_over(w: &World) {
    let folder = w.0.join("data/home/pictures");
    fs::create_dir_all(&folder).unwrap();
    let (own, left) = (folder.join("0123456789abcdef.tgp"), folder.join("00000000000000aa.tgp"));
    let mut app = w.calm(Air::Nothing);
    let mut start = |fleet: home_pages::fleet::Fleet| {
        [&own, &left].iter().for_each(|f| fs::write(f, "x").unwrap());
        app.fleet = fleet;
        app.begin();
        [&own, &left].map(|f| f.exists())
    };
    assert_eq!(start(home_pages::fleet::parse("craft=analog|R5|a\npicture=0123456789abcdef\n")), [true, false]);
    assert_eq!(start(home_pages::fleet::Fleet::default()), [true, true], "the list could not be read");
    drop(app);
    fs::remove_dir_all(folder).unwrap();
}

/// The room of the wearer: not for a guest, and not for who has a link
/// `stays`: also while somebody watches
fn nobody_else_sees_the_room(w: &World, (view, has_video): (&str, bool), stays: bool) {
    let secret = w.0.join("run/home/secret");
    let mut app = w.calm(Air::Nothing);
    app.places.camera = Some(Camera::File(w.0.join("camera.tgp")));
    fs::write(w.0.join("camera.tgp"), room()).unwrap();
    app.screen = Screen::unseen(c"home");
    page_of_the_photo(&mut app);
    app.draw();
    for _ in 0..30 {
        app.now += STEP_MS;
        app.secret_step();
    }
    assert!(!secret.exists());
    let is_secret = |app: &mut App| {
        app.secret_step();
        secret.exists()
    };
    choose(&mut app, "Take photo");
    assert!(is_secret(&mut app), "before the first picture of it");
    round(&mut app);
    press(&mut app, Key::Ok);
    assert!(app.place == Place::Crop && is_secret(&mut app));
    press(&mut app, Key::Back);
    app.room.is_shown_in_test(true);
    press(&mut app, Key::Back);
    app.now += 5000;
    assert!(app.place == Place::Picture && is_secret(&mut app), "the view closes a moment later");
    app.room.is_shown_in_test(false);
    app.now += 5000;
    assert!(!is_secret(&mut app));

    // somebody watches. When it closes for them: a photo is no switch, it stays closed, and the setting is as it was
    app.places.hides = true;
    let field = Field { key: "view".into(), value: view.into(), ..Field::default() };
    let row = ServiceRow { id: "no-room".into(), ..ServiceRow::default() };
    let rows = if has_video { vec![] } else { vec![row] };
    app.core.now.list = vec![
        Service { id: "share".into(), phase: Phase::On, fields: vec![field], rows, ..Service::default() },
        Service { id: "screencast".into(), phase: Phase::On, tone: Tone::Good, ..Service::default() },
    ];
    round(&mut app);
    choose(&mut app, "Take photo");
    for _ in 0..3 {
        round(&mut app);
        assert_eq!(app.room_since.is_some(), stays, "{}", app.notice);
    }
    assert_eq!(app.shoot.waits, if stays { "" } else { "Screen shared" });
    app.core.now.list = vec![];
    round(&mut app);
    assert!(app.room_since.is_some());
    app.places.hides = false;
    drop(app);
    fs::remove_file(w.0.join("camera.tgp")).unwrap();
}

fn by_camera(w: &World) {
    let file = w.0.join("camera.tgp");
    let mut app = w.calm(Air::Nothing);
    page_of_the_photo(&mut app);
    choose(&mut app, "Take photo");
    assert_eq!((app.place, &*app.notice), (Place::Picture, "Front camera not available"));

    app.places.camera = Some(Camera::File(file.clone()));
    choose(&mut app, "Take photo");
    assert!(app.place == Place::Shoot && app.wants_room(), "also with the setting off");
    round(&mut app);
    // nothing there yet: a press takes nothing
    press(&mut app, Key::Ok);
    assert_eq!(app.place, Place::Shoot);
    app.draw();
    fs::write(&file, Picture::of(16, 9, &[0; 144]).unwrap().bytes()).unwrap();
    round(&mut app);
    press(&mut app, Key::Ok);
    assert_eq!(app.place, Place::Shoot, "all black is no photo");
    fs::write(&file, room()).unwrap();
    round(&mut app);
    press(&mut app, Key::Ok);
    assert!(app.place == Place::Crop && app.wants_room() && photos(w) == 0);
    app.draw();
    // Back: another one. And Back again: none
    press(&mut app, Key::Back);
    assert_eq!(app.place, Place::Shoot);
    press(&mut app, Key::Back);
    assert!(app.place == Place::Picture && !app.wants_room() && app.notice.is_empty());
    for n in 0..2 {
        choose(&mut app, if n == 0 { "Take photo" } else { "Retake photo" });
        round(&mut app);
        press(&mut app, Key::Ok);
        press(&mut app, Key::Left);
        is_told(&mut app);
        let before = app.fleet.crafts[1].picture.clone();
        uses(&mut app);
        let now = &app.fleet.crafts[1].picture;
        assert!(app.place == Place::Picture && !now.is_empty() && *now != before && photos(w) == 1, "the one before goes");
        assert_eq!(home_pages::fleet::load(&app.places.fleet()).crafts[1].picture, *now, "it is kept");
        app.draw();
    }
    // Remove asks nothing
    choose(&mut app, "Remove photo");
    assert_eq!((app.place, &*app.fleet.crafts[1].picture, photos(w)), (Place::Picture, "", 0));

    // a drone or a receiver comes while the camera is open, and before
    choose(&mut app, "Take photo");
    round(&mut app);
    w.air(Air::StateUnknown);
    round(&mut app);
    assert_eq!((app.place, &*app.notice, app.wants_room()), (Place::Picture, "Not available: DJI drone on", false));
    choose(&mut app, "Take photo");
    assert_eq!((app.place, &*app.notice), (Place::Picture, "Not available: DJI drone on"));
    drop(app);
    fs::remove_file(file).unwrap();
}

/// What the page says until DJI's camera view is there: a display's files, made up
fn the_camera_of_the_goggles(w: &World) {
    let (display, run) = (w.0.join("panel"), w.0.join("run/display"));
    fs::create_dir_all(display.join("proc/display")).unwrap();
    fs::create_dir_all(&run).unwrap();
    let shows = |at: i64| {
        let text = format!("VOP 0 - vop_lcdc0:\n\tplane 4 - video:\n\t\tstatus   : user enabled, actually enabled, src: offline\n\t\tframe    : res: 1280x720, fmt: yuv420sp-8, idx: 1, phy: {at:#x}\n");
        fs::write(display.join("proc/display/plane"), text).unwrap();
    };
    let mut app = w.calm(Air::Nothing);
    app.places.camera = Some(Camera::Panel(display.clone()));
    app.screen = Screen::unseen(c"home");
    page_of_the_photo(&mut app);
    choose(&mut app, "Take photo");
    let says = |app: &mut App, wanted: &str| {
        shows(0x1000 * (1 + app.now / STEP_MS % 3));
        round(app);
        assert_eq!(app.shoot.waits, wanted);
    };
    says(&mut app, "Front camera starting");
    fs::write(run.join("cameras.why"), "not worn\n").unwrap();
    says(&mut app, "Goggles not worn");
    // however long that was: the camera begins only now
    app.now += 60_000;
    says(&mut app, "Goggles not worn");
    fs::remove_file(run.join("cameras.why")).unwrap();
    says(&mut app, "Front camera starting");
    // another picture is in that layer: the view is not open, or Home not over it
    app.room.is_shown_in_test(true);
    app.shoot_step();
    assert_eq!(app.shoot.waits, "Front camera starting");
    fs::write(run.join("cameras"), "open\n").unwrap();
    for (shown, wanted) in [(false, "Front camera starting"), (true, "")] {
        for at in [0x5000, 0x6000] {
            shows(at);
            app.now += STEP_MS;
            app.room.is_shown_in_test(shown);
            app.shoot_step();
        }
        assert_eq!(app.shoot.waits, wanted);
    }
    app.draw();
    // it stands still, or its memory cannot be read
    press(&mut app, Key::Ok);
    assert_eq!((app.place, &*app.shoot.waits), (Place::Shoot, "No camera picture"));
    app.now += 20_000;
    app.shoot_step();
    assert_eq!(app.shoot.waits, "No camera picture");
    drop(app);
    fs::remove_dir_all(display).unwrap();
    fs::remove_file(run.join("cameras")).unwrap();
}

/// As the web server does, and Home goes on meanwhile
fn send(w: &World, app: &mut App, what: &[u8]) -> String {
    let mut line = UnixStream::connect(w.0.join("run/home/web.sock")).unwrap();
    line.set_nonblocking(true).unwrap();
    let mut left = what;
    for _ in 0..1000 {
        match line.write(left) {
            Ok(n) => left = &left[n..],
            Err(why) if why.kind() == std::io::ErrorKind::WouldBlock => app.web_step(),
            Err(_) => return String::new(),
        }
        if left.is_empty() {
            break;
        }
    }
    line.set_nonblocking(false).unwrap();
    line.shutdown(Shutdown::Write).unwrap();
    line.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    (0..3).for_each(|_| app.web_step());
    std::io::read_to_string(line).unwrap_or_default()
}

fn from_the_browser(w: &World) {
    let mut app = w.calm(Air::Nothing);
    super::web_buttons::with_remote(&mut app, "on");
    let picture = |color: u16| Picture::of(417, 286, &[color; 417 * 286]).unwrap().bytes();
    let mark = |app: &mut App| {
        let page = super::web::ask(w, app, &format!("sure\npage\n{}\n1", Place::Picture as i32));
        page.split("\"mark\":\"").nth(1).and_then(|m| m.split('"').next()).unwrap_or_else(|| panic!("{page}")).to_owned()
    };
    let body = |may: &str, mark: &str, photo: &[u8]| [format!("{may}\nphoto\n1.{mark}\n").as_bytes(), photo].concat();
    let (place, of_now) = (app.place, mark(&mut app));
    let (one, two) = (picture(0x1234), picture(0x4321));
    for (bad, why) in [
        (body("read", &of_now, &one), "Not now"),
        (body("sure", "1", &one), "Changed meanwhile"),
        (body("sure", &of_now, &one[..one.len() - 1]), "Invalid image"),
        (body("change\nguest", &of_now, &one), "Log in to change"),
        (body("change", &of_now, &one), "Log in to change"),
        (body("beside sure", &of_now, &picture(1)[1..]), "Invalid image"),
    ] {
        let said = send(w, &mut app, &bad);
        assert!(said.contains(&format!("\"said\":\"{why}")), "{why}: {said}");
    }
    let [named, unnamed] = ["change\nguest", "change"].map(|may| send(w, &mut app, &body(may, &of_now, &one)));
    assert_eq!(named, unnamed, "a guest, also when nobody says so");
    assert_eq!((photos(w), &*app.fleet.crafts[1].picture), (0, ""));
    let said = send(w, &mut app, &body("sure", &of_now, &one));
    let first = app.fleet.crafts[1].picture.clone();
    assert!(!first.is_empty() && said.contains(&first) && said.contains("\"said\":\"\""), "{said}");
    assert_eq!(home_pages::fleet::load(&app.places.fleet()).crafts[1].picture, first, "it is kept");
    let long = [body("sure", &of_now, &one), vec![0; 2_000_000]].concat();
    assert_eq!(send(w, &mut app, &long), "", "Home does not take all of it");
    let of_now = mark(&mut app);
    send(w, &mut app, &body("sure", &of_now, &two));
    assert!(app.fleet.crafts[1].picture != first && photos(w) == 1, "the one before goes");
    assert_eq!(app.place, place, "Home stays as it is");
    app.draw();
    drop(app);
    the_buttons_of_a_guest(w, &first);
    let guest = |of_now: &str| body("change\nguest", of_now, &one);
    // nothing is closed to who is logged in, whatever flies; a guest changes no drone
    for air in [Some(Air::Lost), Some(Air::Armed), None] {
        // one after the other: the last Home that began has the line to the web server
        let (mut app, _lock) = match air {
            Some(a) => (w.calm(a), None),
            None => {
                let (app, lock) = w.analog();
                (app, Some(lock))
            }
        };
        let of_now = mark(&mut app);
        let was = app.fleet.crafts[1].picture.clone();
        assert!(!send(w, &mut app, &guest(&of_now)).contains("\"said\":\"\""));
        assert!(!send(w, &mut app, &body("beside", &of_now, &one)).contains("\"said\":\"\""), "who is not named a guest, and is not known");
        assert_eq!(app.fleet.crafts[1].picture, was);
        let said = send(w, &mut app, &body("beside sure", &of_now, &one));
        assert!(said.contains("\"said\":\"\"") && !said.contains("\"off\"") && app.fleet.crafts[1].picture != was, "{said}");
        // a guest with the password, typed for it: and the answer has no photo for him
        let was = app.fleet.crafts[1].picture.clone();
        for (who, is_kept) in [("beside kept\nguest", false), ("beside proven\nguest", true)] {
            let said = send(w, &mut app, &body(who, &of_now, &two));
            assert_eq!((said.contains("\"said\":\"\""), app.fleet.crafts[1].picture != was), (is_kept, is_kept), "{who}: {said}");
            assert!(!said.contains(&app.fleet.crafts[1].picture) && said.contains("\"sure\":1"), "{who}: {said}");
        }
    }
    fs::remove_dir_all(w.0.join("data/home/pictures")).unwrap();
}

/// The goggles' buttons on the page "Screen": a guest of a trusted network neither takes nor removes one
fn the_buttons_of_a_guest(w: &World, photo: &str) {
    for is_guest in [true, false] {
        for (sel, wanted) in [(1, Place::Shoot), (2, Place::Picture)] {
            let mut app = super::remote::shown(w, Air::Nothing);
            app.places.camera = Some(Camera::File(w.0.join("none")));
            app.fleet.crafts[1].picture = photo.into();
            app.craft = Some(1);
            app.go(Place::Picture, sel);
            app.draw();
            app.now += 5000;
            let mut browser = Browser { is_guest, ..Browser::default() };
            browser.tap(w, &mut app, "ok");
            let is_kept = app.fleet.crafts[1].picture == photo;
            if is_guest {
                assert_eq!((app.place, &*app.notice, is_kept), (Place::Picture, crate::remote::LOGIN, true));
            } else {
                assert_eq!((app.place, is_kept), (wanted, sel == 1), "{}", app.notice);
            }
        }
    }
}
