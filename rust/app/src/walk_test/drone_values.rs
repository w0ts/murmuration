//! What a drone keeps for itself, through the whole of Home: who is on, what is laid over, where a change goes, and that nothing of it stays
//! for the next drone.

use home_pages::osd_set::{OsdSet, When};
use home_pages::own_name::OwnName;
use home_pages::own_set::What;
use home_pages::tones::Tones;

use super::drones::{backpack_on, drone_says};
use super::web::{ask, row};
use super::*;

const LIST: &str = "craft=analog|R5|Kestrel 5\nown_name=KESTREL\nown=1\ncraft=analog|R5|whoop\nown=2\ncraft=analog|F4|plain\ncraft=fpvos|CH 15|Martin\nown=3\n";
const OWN: &str = "own=1\nof=analog|Kestrel 5\nbandwidth=1\nbandwidth.bandwidth=10 MHz\npicture=1\npicture.tones=0 2 -1\npicture.sharpness=4\npicture.noise_level=nonsense\nosd=1\nosd.battery=off\nown=2\nof=analog|whoop\npicture=1\npicture.tones=5 0 0\nown=3\nof=fpvos|Martin\nbandwidth=1\nbandwidth.max_bandwidth=10 MHz\n";

fn drone_file(w: &World) -> String {
    fs::read_to_string(w.0.join("run/radio/drone")).unwrap_or_default()
}

/// The files with the values of all drones
fn common(w: &World) -> [String; 3] {
    ["data/tinkerglass/config/analog.conf", "data/home/osd", "data/analog/picture.conf"].map(|f| fs::read_to_string(w.0.join(f)).unwrap_or_default())
}

fn with_list(w: &World) -> App {
    let mut app = w.calm(Air::Nothing);
    w.put("data/home/aircraft", LIST);
    w.put("data/home/aircraft.own", OWN);
    app.fleet = home_pages::fleet::load(&app.places.fleet());
    app
}

/// Started from the tile of this drone. The lock is the receiver's
fn on(w: &World, at: usize) -> (App, File) {
    let app = with_list(w);
    let craft = app.fleet.crafts[at].clone();
    w.receives(app, craft, "analog", "data/analog/service.lock")
}

fn analog(app: &App, key: &str) -> String {
    app.parts.find("analog").unwrap().value(key, false).unwrap()
}

fn kept(app: &App, at: usize, what: What, key: &str) -> Option<String> {
    app.fleet.crafts[at].own.get(what)?.get(key).map(str::to_owned)
}

fn battery(app: &App) -> When {
    app.osd_now().of(Source::Analog).when[home_pages::osd_set::Sign::Battery as usize]
}

pub fn all(w: &World) {
    // the values of all drones are there, and others than a drone's
    let mut app = with_list(w);
    ["bandwidth", "sharpness"].iter().zip(["20 MHz", "2"]).for_each(|(k, v)| app.parts.list.iter_mut().find(|p| p.id == "analog").unwrap().set(k, v).unwrap());
    app.osd.store(&app.places.osd()).unwrap();
    Tones::default().store(&w.0).unwrap();
    assert!(common(w).iter().all(|text| !text.is_empty()), "{:?}", common(w));
    drop(app);
    started_from_its_tile(w);
    nothing_is_left_for_the_next(w);
    recognised_after_the_start(w);
    two_that_take_turns(w);
    where_a_change_goes(w);
    home_restarts(w);
    a_change_in_the_list(w);
    from_the_web(w);
    let bad: Vec<_> = [
        ("a guest whose name nobody knows, on the channel of one of the list", guest_on_a_known_channel as fn(&World) -> bool),
        ("one of two is deleted in flight", deleted_beside_another),
        ("the common bandwidth pressed while an unknown drone is on", common_band_for_a_guest),
        ("the file cannot be written as the drone changes", not_written_in_flight),
        ("the look of the HUD on the page of a drone", hud_on_the_page_of_a_drone),
        ("the values cannot be read once", own_file_not_read),
        ("the panel shows what the receiver has", the_panel_shows_what_runs),
        ("the picture did not hear it", the_picture_hears_it_later),
        ("the file could not be taken away at the stop", not_taken_away_at_the_stop),
        ("the values can be read again", own_file_read_later),
        ("silent, then one without a name on another channel is added", next_one_without_a_name),
    ]
    .into_iter()
    .filter(|(_, is_right)| !is_right(w))
    .map(|(what, _)| what)
    .collect();
    assert!(bad.is_empty(), "{bad:#?}");
    w.away("data/home/aircraft.own");
}

fn started_from_its_tile(w: &World) {
    let was = common(w);
    let (app, lock) = on(w, 0);
    assert_eq!(
        drone_file(w),
        format!("boot={BOOT}\nsource=analog\nchannel=R5\ndrone=1\nbandwidth=10 MHz\nsharpness=4\ntones=0 2 -1\nend=1\n"),
        "one bad value is left out alone"
    );
    assert_eq!((analog(&app, "bandwidth"), analog(&app, "sharpness"), app.bar.tones.now()), ("10 MHz".into(), "4".into(), [0, 2, -1]));
    let part = app.parts.find("analog").unwrap();
    assert_eq!((part.value("noise_level", false), part.value("bandwidth", true)), (part.value("noise_level", true), Some("20 MHz".into())));
    assert_eq!((battery(&app), app.osd), (When::Off, OsdSet::load(&app.places.osd())), "the common OSD is as it is");
    let on = app.drone.on.as_ref().unwrap();
    assert_eq!((on.at, on.has, on.waits), (0, [true; 3], false));
    assert_eq!(common(w), was, "nothing of it is in the files of all drones");
    drop(lock);
}

/// The receiver stops, another drone, another channel, a receiver that crashed
fn nothing_is_left_for_the_next(w: &World) {
    let (mut app, lock) = on(w, 0);
    // it crashed, and Home brings the same drone back
    drop(lock);
    later(&mut app, 3000);
    assert!(matches!(app.receive.doing, Doing::Starting { .. }), "{:?}", app.receive.doing);
    assert!(drone_file(w).contains("drone=1\nbandwidth=10 MHz\n"));
    app.stop();
    later(&mut app, 1000);
    assert_eq!(
        (drone_file(w), analog(&app, "bandwidth"), app.bar.tones.own, battery(&app)),
        (String::new(), "20 MHz".into(), None, app.osd.of(Source::Analog).when[0])
    );
    // the next one keeps its picture only
    let (mut app, lock) = on(w, 1);
    assert_eq!((app.bar.tones.now(), analog(&app, "bandwidth"), analog(&app, "sharpness")), ([5, 0, 0], "20 MHz".into(), "2".into()));
    assert!(!drone_file(w).contains("bandwidth"), "{}", drone_file(w));
    // on to a drone without anything, on another channel, while it runs
    let plain = app.fleet.crafts[2].clone();
    app.start(plain);
    assert!(!drone_file(w).contains("tones"), "before the receiver can read it: {}", drone_file(w));
    later(&mut app, 500);
    assert_eq!((app.bar.tones.own, app.drone.on.as_ref().map(|on| on.has)), (None, Some([false; 3])));
    drop(lock);
}

/// Started by a channel: that is no drone. Then it says its name
fn recognised_after_the_start(w: &World) {
    let was = common(w);
    let (mut app, lock) = w.receives(with_list(w), r5(), "analog", "data/analog/service.lock");
    assert_eq!((app.drone.on.as_ref(), drone_file(w)), (None, String::new()));
    backpack_on(&mut app);
    let starts = app.receive.starts;
    let picture = w.0.join(home_pages::tones::SOCKET);
    fs::create_dir_all(picture.parent().unwrap()).unwrap();
    let _ = fs::remove_file(&picture);
    let hears = std::os::unix::net::UnixDatagram::bind(&picture).unwrap();
    hears.set_nonblocking(true).unwrap();
    drone_says(w, &mut app, b"KESTREL", 2000);
    let mut word = [0; 8];
    assert_eq!((hears.recv(&mut word).unwrap(), &word[..4]), (4, &[0, 2, 255, 0x54][..]), "the picture that runs is told");
    assert!(hears.recv(&mut word).is_err(), "once");
    drop(hears);
    fs::remove_file(&picture).unwrap();
    // picture and OSD at once, the bandwidth of the run is as it is
    assert_eq!((app.bar.tones.now(), analog(&app, "sharpness"), battery(&app)), ([0, 2, -1], "4".into(), When::Off));
    assert!(drone_file(w).contains("tones=0 2 -1\n") && !drone_file(w).contains("bandwidth="), "{}", drone_file(w));
    assert!(app.drone.on.as_ref().unwrap().waits);
    assert_eq!(app.notice, "Kestrel 5: Picture, OSD, bandwidth at next start from tile");
    assert_eq!((app.receive.starts, common(w)), (starts, was));
    // by its channel nobody knows which one it is, from its tile it has all of its own
    app.stop();
    drop(lock);
    drone_says(w, &mut app, b"KESTREL", 1000);
    assert_eq!(drone_file(w), "");
    app.start(r5());
    assert_eq!(drone_file(w), "");
    app.stop();
    later(&mut app, 1000);
    let tile = app.fleet.crafts[0].clone();
    app.start(tile);
    assert!(drone_file(w).contains("bandwidth=10 MHz\n"), "{:?} {}", app.receive.doing, drone_file(w));
}

/// Another name while the link goes on turns nothing. After it has ended, and the other one is linked, once
fn two_that_take_turns(w: &World) {
    let (mut app, lock) = on(w, 1);
    app.fleet.crafts[1].own_name = OwnName::new(b"WHOOP");
    backpack_on(&mut app);
    drone_says(w, &mut app, b"WHOOP", 2000);
    for _ in 0..3 {
        drone_says(w, &mut app, b"KESTREL", 1000);
        assert_eq!(app.bar.tones.now(), [5, 0, 0]);
        drone_says(w, &mut app, b"WHOOP", 1000);
    }
    later(&mut app, 6000);
    assert_eq!(app.bar.tones.now(), [5, 0, 0], "silence is no other drone");
    drone_says(w, &mut app, b"KESTREL", 1000);
    assert_eq!(app.bar.tones.now(), [0, 2, -1], "the craft name wins over the tile");
    assert!(!drone_file(w).contains("bandwidth="), "but the bandwidth stays");
    drop(lock);
}

/// As in the loop of Home: what was changed is written when it rests
fn rests(app: &mut App, ms: i64) {
    for _ in 0..ms / STEP_MS {
        later(app, STEP_MS);
        app.web_step();
    }
}

fn where_a_change_goes(w: &World) {
    let (mut app, lock) = on(w, 1);
    let was = common(w);
    // its picture is its own: the panel's brightness
    let tones = app.bar.tones;
    app.bar.tones = Tones { own: Some([6, 0, 0]), ..tones };
    rests(&mut app, 2000);
    assert_eq!((kept(&app, 1, What::Picture, "tones"), common(w)), (Some("6 0 0".into()), was.clone()));
    assert!(fs::read_to_string(w.0.join("data/home/aircraft.own")).unwrap().contains("picture.tones=6 0 0\n"), "it is kept");
    assert!(drone_file(w).contains("tones=6 0 0\n"));
    // its bandwidth is not: that is for all, and counts for this run
    app.parts.list.iter_mut().find(|p| p.id == "analog").unwrap().set("bandwidth", "10 MHz").unwrap();
    rests(&mut app, 500);
    assert_eq!((kept(&app, 1, What::Bandwidth, "bandwidth"), app.fleet.crafts[0].own.get(What::Bandwidth).unwrap().get("bandwidth")), (None, Some("10 MHz")));
    assert!(common(w)[0].contains("10 MHz") && !drone_file(w).contains("bandwidth="));
    app.parts.list.iter_mut().find(|p| p.id == "analog").unwrap().set("bandwidth", "20 MHz").unwrap();
    rests(&mut app, 500);
    drop((app, lock));
    // the one that keeps it: a press counts at once, and only for that one
    let (mut app, lock) = on(w, 0);
    let was = common(w);
    app.parts.list.iter_mut().find(|p| p.id == "analog").unwrap().set("bandwidth", "20 MHz").unwrap();
    rests(&mut app, 1000);
    assert_eq!((kept(&app, 0, What::Bandwidth, "bandwidth"), common(w)), (Some("20 MHz".into()), was.clone()));
    assert!(drone_file(w).contains("bandwidth=20 MHz\n") && !app.drone.on.as_ref().unwrap().waits);
    // another value than the common one, and than its own
    app.parts.list.iter_mut().find(|p| p.id == "analog").unwrap().set("sharpness", "3").unwrap();
    rests(&mut app, 1000);
    assert_eq!((kept(&app, 0, What::Picture, "sharpness"), common(w)), (Some("3".into()), was.clone()));
    assert!(drone_file(w).contains("sharpness=3\n"));
    // the OSD page of its receiver
    let mut set = app.osd_now();
    set.own[0].when[home_pages::osd_set::Sign::Battery as usize] = Some(When::Always);
    app.keep_osd(set);
    rests(&mut app, 1000);
    assert_eq!((kept(&app, 0, What::Osd, "battery"), battery(&app), common(w)), (Some("always".into()), When::Always, was));
    drop(lock);
}

/// Home crashed or was replaced while the receiver goes on: the same drone, the same bandwidth of the run
fn home_restarts(w: &World) {
    let (app, lock) = on(w, 0);
    let file = drone_file(w);
    drop(app);
    let places = Places {
        root: w.0.clone(),
        boot: w.0.join("boot_id"),
        card: w.0.join("DCIM"),
        core: w.0.join("run/no-core"),
        player: w.0.join("no-player"),
        hides: false,
        camera: None,
    };
    let mut app = App::new(places, Life::begin(), tg::now() + 200_000);
    app.begin();
    for _ in 0..20 {
        later(&mut app, 100);
        assert_eq!(drone_file(w), file);
    }
    assert!(app.is_running() && !app.drone.on.as_ref().unwrap().waits);
    assert_eq!((analog(&app, "bandwidth"), app.bar.tones.now()), ("10 MHz".into(), [0, 2, -1]));
    drop((app, lock));
    // the receiver ended meanwhile, and the file is still there
    w.away("run/radio/want");
    let app = with_list(w);
    assert_eq!((drone_file(w), app.drone.on.as_ref()), (String::new(), None));
}

/// Its page while it is on: switched off, renamed, removed
fn a_change_in_the_list(w: &World) {
    let (mut app, lock) = on(w, 0);
    let c = app.fleet.crafts[0].clone();
    let off = app.fleet.with(0, Craft { own: c.own.with(What::Picture, None), ..c.clone() });
    app.grant(Wish::Keep(Box::new(off)));
    later(&mut app, 300);
    assert_eq!(
        (app.bar.tones.now(), analog(&app, "sharpness"), analog(&app, "bandwidth")),
        (Tones::load(&w.0).now(), "2".into(), "10 MHz".into()),
        "off: as for all"
    );
    let named = app.fleet.with(0, Craft { name: "K5".into(), ..app.fleet.crafts[0].clone() });
    app.grant(Wish::Keep(Box::new(named)));
    later(&mut app, 300);
    assert_eq!((app.drone.on.as_ref().map(|on| &*on.name), analog(&app, "bandwidth")), (Some("K5"), "10 MHz".into()));
    app.grant(Wish::Keep(Box::new(app.fleet.without(0))));
    later(&mut app, 1000);
    assert!(app.drone.on.as_ref().is_none_or(|on| on.has == [false; 3]) && !drone_file(w).contains("tones"), "{:?}", app.drone.on);
    assert_eq!(battery(&app), app.osd.of(Source::Analog).when[home_pages::osd_set::Sign::Battery as usize]);
    drop(lock);
}

/// The switches on the web page are those of the goggles, for who is logged in
fn from_the_web(w: &World) {
    let mut app = with_list(w);
    let page = |w: &World, app: &mut App, who: &str| ask(w, app, &format!("{who}\npage\n{}\n2", Place::Craft as i32));
    let shown = page(w, &mut app, "sure");
    let at = super::web_buttons::at(&shown);
    let press = |who: &str, page: &str, label: &str| format!("{who}\nok\n{at}\n{}", row(page, label));
    for who in ["change\nguest", "read", "beside\nguest"] {
        ask(w, &mut app, &press(who, &shown, "Picture"));
        assert!(app.fleet.crafts[2].own.get(What::Picture).is_none(), "{who}");
    }
    for label in ["Bandwidth", "Picture", "OSD"] {
        let shown = page(w, &mut app, "sure");
        ask(w, &mut app, &press("sure", &shown, label));
    }
    assert!(What::ALL.iter().all(|what| app.fleet.crafts[2].own.get(*what).is_some()));
    app.web_rests();
    assert_eq!(home_pages::fleet::load(&app.places.fleet()).crafts[2].own, app.fleet.crafts[2].own, "it is kept");
}

// ---- what must not go to a wrong drone, and not get lost: true when it is right ----

fn guest_on_a_known_channel(w: &World) -> bool {
    let mut app = with_list(w);
    let c = app.fleet.crafts[2].clone();
    let picture = app.fleet.crafts[1].own.get(What::Picture).cloned();
    app.fleet = app.fleet.with(2, Craft { own: c.own.with(What::Picture, picture), ..c }).numbered();
    backpack_on(&mut app);
    let (mut app, lock) = w.receives(app, Craft { channel: "F4".into(), ..r5() }, "analog", "data/analog/service.lock");
    drone_says(w, &mut app, b"GUEST", 2000);
    let is_right = app.drone.on.is_none() && app.bar.tones.own.is_none();
    app.bar.tones = Tones { own: app.bar.tones.own.map(|_| [9, 9, 9]), ..app.bar.tones };
    later(&mut app, 500);
    drop(lock);
    is_right
}

fn deleted_beside_another(w: &World) -> bool {
    let (mut app, lock) = w.receives(with_list(w), r5(), "analog", "data/analog/service.lock");
    assert!(app.drone.on.is_none());
    app.grant(Wish::Keep(Box::new(app.fleet.without(0))));
    later(&mut app, 500);
    drop(lock);
    app.drone.on.is_none()
}

fn common_band_for_a_guest(w: &World) -> bool {
    let (mut app, lock) = on(w, 0);
    backpack_on(&mut app);
    drone_says(w, &mut app, b"GUEST", 2000);
    assert!(app.drone.on.is_none(), "{:?}", app.drone.on);
    for band in ["10 MHz", "20 MHz"] {
        app.parts.list.iter_mut().find(|p| p.id == "analog").unwrap().set("bandwidth", band).unwrap();
        rests(&mut app, 1000);
    }
    drop(lock);
    !drone_file(w).contains("bandwidth=10")
}

fn not_written_in_flight(w: &World) -> bool {
    let (mut app, lock) = on(w, 0);
    backpack_on(&mut app);
    fs::create_dir(w.0.join("run/radio/drone.tmp")).unwrap();
    drone_says(w, &mut app, b"GUEST", 2000);
    assert!(app.drone.on.is_none());
    let is_gone = drone_file(w).is_empty();
    fs::remove_dir(w.0.join("run/radio/drone.tmp")).unwrap();
    later(&mut app, 5000);
    drop(lock);
    is_gone && drone_file(w).contains("drone=0\n") && !drone_file(w).contains("sharpness=4")
}

fn hud_on_the_page_of_a_drone(w: &World) -> bool {
    let (mut app, lock) = on(w, 0);
    let was = app.osd;
    let wishes = app.with_home(|h| {
        let page = home_pages::osd_page::page(h, 1);
        let id = page.rows.iter().find(|r| r.label.as_deref() == Some("HUD")).unwrap().id;
        assert_eq!(page.note, "Kestrel 5 only");
        home_pages::osd_page::press(h, 1, id, Key::Right)
    });
    wishes.into_iter().for_each(|wish| app.grant(wish));
    let is_right = app.osd.hud == was.hud;
    app.osd = was;
    app.osd.store(&app.places.osd()).unwrap();
    drop(lock);
    is_right
}

fn own_file_not_read(w: &World) -> bool {
    drop(with_list(w));
    w.put("data/home/aircraft.own", &format!("{OWN}{}", "x=y\n".repeat(5000)));
    let f = home_pages::fleet::load(&w.0.join("data/home/aircraft"));
    let c = f.crafts[2].clone();
    let own = c.own.with(What::Picture, Some(home_pages::own_set::Values::default().with("tones", "1 1 1")));
    f.with(2, Craft { own, ..c }).numbered().store(&w.0.join("data/home/aircraft")).unwrap();
    let after = fs::read_to_string(w.0.join("data/home/aircraft.own")).unwrap();
    after.contains("picture.tones=0 2 -1")
}

fn next_one_without_a_name(w: &World) -> bool {
    let mut app = with_list(w);
    backpack_on(&mut app);
    let (mut app, lock) = w.receives(app, Craft { channel: "E8".into(), ..r5() }, "analog", "data/analog/service.lock");
    drone_says(w, &mut app, b"KESTREL", 2000);
    later(&mut app, 20_000);
    app.go(Place::Home, 0);
    app.search.put_away();
    super::drones::plus(&mut app);
    super::drones::choose(&mut app, "Current drone");
    let own = app.draft.as_ref().map(|d| d.own.get(What::Picture).cloned());
    drop(lock);
    !format!("{own:?}").contains("0 2 -1")
}

/// The bandwidth on its tile in the panel, by one press to the other one and by OK
fn panel_band(app: &mut App, press: bool) -> String {
    let (shown, wishes) = app.with_bar(false, |f, b| {
        let tile = home_pages::bar_settings::row(f, b).tiles.into_iter().find(|t| t.label == "Bandwidth").unwrap();
        let mut wishes = vec![];
        if press {
            home_pages::bar_settings::step(f, b, &tile, true);
            wishes = home_pages::bar_settings::ok(f, b, &tile);
        }
        (tile.value, wishes)
    });
    wishes.into_iter().for_each(|w| app.grant(w));
    shown
}

fn the_panel_shows_what_runs(w: &World) -> bool {
    let was = common(w);
    // started with the 10 MHz of its tile, and then it is another drone
    let (mut app, lock) = on(w, 0);
    backpack_on(&mut app);
    drone_says(w, &mut app, b"GUEST", 2000);
    let guest = panel_band(&mut app, true);
    rests(&mut app, 1000);
    let is_right = guest.starts_with("10") && !drone_file(w).contains("bandwidth=") && panel_band(&mut app, false).starts_with("20") && common(w) == was;
    drop((app, lock));
    // recognised after the start: 10 MHz are set for it, the receiver has 20
    let (mut app, lock) = w.receives(with_list(w), r5(), "analog", "data/analog/service.lock");
    backpack_on(&mut app);
    drone_says(w, &mut app, b"KESTREL", 2000);
    let waits = app.drone.on.as_ref().unwrap().waits;
    let shown = panel_band(&mut app, true);
    rests(&mut app, 1000);
    let now = app.drone.on.as_ref().unwrap().waits;
    drop(lock);
    is_right && waits && shown.starts_with("20") && !now && drone_file(w).contains("bandwidth=10 MHz\n") && common(w) == was
}

/// Changed while the picture is not there yet: it hears it as soon as it is
fn the_picture_hears_it_later(w: &World) -> bool {
    let (mut app, lock) = on(w, 1);
    later(&mut app, 1000);
    app.bar.tones = Tones { own: Some([7, 0, 0]), ..app.bar.tones };
    later(&mut app, 2000);
    let picture = w.0.join(home_pages::tones::SOCKET);
    fs::create_dir_all(picture.parent().unwrap()).unwrap();
    let _ = fs::remove_file(&picture);
    let hears = std::os::unix::net::UnixDatagram::bind(&picture).unwrap();
    hears.set_nonblocking(true).unwrap();
    later(&mut app, 2000);
    let mut word = [0; 8];
    let heard = hears.recv(&mut word).is_ok() && word[..4] == [7, 0, 0, 0x54];
    let once = hears.recv(&mut word).is_err();
    fs::remove_file(&picture).unwrap();
    drop(lock);
    heard && once
}

fn not_taken_away_at_the_stop(w: &World) -> bool {
    let (mut app, lock) = on(w, 0);
    let file = w.0.join("run/radio/drone");
    fs::remove_file(&file).unwrap();
    // a folder with something in it is neither written nor removed
    fs::create_dir_all(file.join("in/it")).unwrap();
    drop(lock);
    app.stop();
    later(&mut app, 3000);
    let stays = file.exists();
    fs::remove_dir_all(&file).unwrap();
    fs::write(&file, "boot=x\n").unwrap();
    later(&mut app, 3000);
    stays && !file.exists()
}

/// Its page says so meanwhile, and nothing is lost
fn own_file_read_later(w: &World) -> bool {
    let mut app = with_list(w);
    let (file, away) = (w.0.join("data/home/aircraft.own"), w.0.join("data/home/away"));
    fs::rename(&file, &away).unwrap();
    fs::create_dir(&file).unwrap();
    app.fleet = home_pages::fleet::load(&app.places.fleet());
    let renamed = app.fleet.with(2, Craft { name: "other".into(), ..app.fleet.crafts[2].clone() });
    app.keep(renamed);
    let page = app.with_home(|h| home_pages::drone_rows::rows(h, &h.fleet.crafts[0], home_pages::drone_rows::Whose::Listed));
    let says = page.len() == 3 && page.iter().all(|r| r.is_off && r.state.contains("not readable"));
    later(&mut app, 3000);
    let waits = kept(&app, 0, What::Picture, "tones").is_none() && file.is_dir();
    fs::remove_dir(&file).unwrap();
    fs::rename(&away, &file).unwrap();
    later(&mut app, 3000);
    let f = home_pages::fleet::load(&app.places.fleet());
    says && waits
        && kept(&app, 0, What::Picture, "tones").as_deref() == Some("0 2 -1")
        && f.crafts[2].name == "other"
        && fs::read_to_string(&file).unwrap() == OWN
}
