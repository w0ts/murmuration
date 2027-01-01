//! Settings in a browser while a receiver of ours runs: what the wearer can change then, row by row. And the sliders of the panels,
//! which are seen while they move.

use home_pages::behind::{BLUR, DARKNESS, THROUGH};
use home_pages::field::{Field, Kind};
use home_pages::fleet::Fleet;
use home_pages::osd_set::{OsdSet, Sign, When};
use home_pages::parts::HOME;
use home_pages::tones;

use super::web::{ask, row};
use super::*;

const DISPLAY: usize = 0;
const NOT_YET: &str = "\"said\":\"Not now";
const LIVE: [(&str, &str); 3] = [("Blur", BLUR), ("Panel darkness", DARKNESS), ("Panel transparency", THROUGH)];

fn page(w: &World, app: &mut App, may: &str, place: Place, at: usize) -> String {
    ask(w, app, &format!("{may}\npage\n{}\n{at}", place as i32))
}

/// What the page says of each row, a text for each
fn rows(page: &str) -> Vec<&str> {
    let all = page.split("\"rows\":[").nth(1).unwrap_or_default();
    all.split("{\"id\":").skip(1).collect()
}

fn name(row: &str) -> &str {
    row.split("\"label\":\"").nth(1).and_then(|t| t.split('"').next()).unwrap()
}

fn on_disk(key: &str) -> String {
    tg::setting(HOME, key).unwrap()
}

fn slide(w: &World, app: &mut App, may: &str, label: &str, to: i32) -> String {
    let now = page(w, app, may, Place::Group, DISPLAY);
    ask(w, app, &format!("{may}\nslide\n{}\n{DISPLAY}\n{}\n{to}", Place::Group as i32, row(&now, label)))
}

/// On the pages Display and Sound these are refused to a guest without the password; and so is each one that comes tomorrow
const WAIT: [&str; 7] =
    ["Button sounds", "Front camera", "Double tap: front camera", "Joystick Left shortcut", "DVR beep", "Warning and DVR sounds", "GPS in recordings"];

/// Each one on Display and Sound, for a guest with the password, too; and the same as on the ground. None is locked
fn every_look(w: &World) {
    let calm = page(w, &mut w.calm(Air::Nothing), "change", Place::Group, DISPLAY);
    let (mut app, _lock) = w.analog();
    LIVE.iter().for_each(|(label, _)| assert!(calm.contains(&format!("\"label\":\"{label}\"")), "{calm}"));
    for at in [DISPLAY, 1] {
        let all = page(w, &mut app, "beside\nguest", Place::Group, at);
        assert!(all.contains("\"beside\":true"), "{all}");
        let turns: Vec<_> = rows(&all).into_iter().filter(|r| r.contains("\"turn\":1")).map(|r| name(r).to_owned()).collect();
        assert!(turns.len() > 1, "{all}");
        for now in rows(&all).into_iter().filter(|r| r.contains("\"turn\":1")) {
            assert!(now.contains("\"sure\":1") && !now.contains("\"off\""), "{now}");
            if WAIT.contains(&name(now)) {
                let said = ask(w, &mut app, &format!("beside\nguest\nright\n{}\n{at}\n{}", Place::Group as i32, row(&all, name(now))));
                assert!(said.contains("\"said\":\"Receiver on\"") || said.contains("Password required"), "{said}");
            }
        }
        for label in turns {
            let mut now = all.clone();
            let was = row(&now, &label);
            // at an end one of them does nothing
            for key in ["right", "left"] {
                now = ask(w, &mut app, &format!("beside proven\nguest\n{key}\n{}\n{at}\n{}", Place::Group as i32, row(&now, &label)));
                if row(&now, &label) != was {
                    break;
                }
            }
            assert!(row(&now, &label) != was && !now.contains(NOT_YET), "{label}: {now}");
        }
    }
    let beside = page(w, &mut app, "beside", Place::Group, DISPLAY);
    assert_eq!(rows(&calm).into_iter().map(name).collect::<Vec<_>>(), rows(&beside).into_iter().map(name).collect::<Vec<_>>());
    assert!(app.place == Place::Live && app.is_running(), "the picture stays");
}

/// It is not known whether an Analog drone is armed. A look costs it nothing; what restarts its picture is not for a guest without the
/// password. With DJI's drone, and armed: nothing. Who is logged in, or gives the password, changes it then, too
fn not_with_a_drone(w: &World) {
    let (mut app, _lock) = w.analog();
    assert_eq!(app.why_not_now(), None);
    let other = |app: &App| if app.own_setting(DARKNESS) == "30" { 40 } else { 30 };
    let to = other(&app);
    let said = slide(w, &mut app, "beside sure", "Panel darkness", to);
    assert!(app.own_setting(DARKNESS) == to.to_string() && !said.contains(NOT_YET), "{said}");
    for air in [Air::Armed, Air::ArmedUnknown, Air::StateUnknown, Air::Lost, Air::Silent] {
        w.air(air);
        later(&mut app, 100);
        let (was, to) = (app.own_setting(DARKNESS).to_owned(), other(&app));
        let said = slide(w, &mut app, "read\nguest", "Panel darkness", to);
        assert!(app.own_setting(DARKNESS) == was && said.contains(NOT_YET), "{air:?} {said}");
        for who in ["beside sure", "beside kept\nguest", "beside proven\nguest"] {
            let to = other(&app);
            let said = slide(w, &mut app, who, "Panel darkness", to);
            assert!(app.own_setting(DARKNESS) == to.to_string() && !said.contains(NOT_YET), "{air:?} {who} {said}");
        }
    }
    w.air(Air::Nothing);
}

/// What would need the goggles' screen or the radio is refused to a guest without the password. No row is locked, to nobody
fn refused_by_the_row(w: &World) {
    let (mut app, _lock) = w.analog();
    let part = app.parts.place("home").unwrap();
    let all: Vec<_> = [(Place::Receivers, 0), (Place::Craft, 0), (Place::Channel, 0), (Place::Home, 0), (Place::Part, part), (Place::Power, 0)]
        .into_iter()
        .map(|(place, at)| {
            let known = page(w, &mut app, "beside sure", place, at);
            assert!(
                known.contains("\"beside\":true") && !known.contains("\"off\":\"Receiver on\"") && !known.contains("Remote control off"),
                "{place:?} {known}"
            );
            (place, page(w, &mut app, "beside\nguest", place, at))
        })
        .collect();
    for (place, page) in &all {
        assert!(page.contains("\"beside\":true"), "{place:?} {page}");
        assert!(!page.contains("\"off\""), "{place:?} {page}");
    }
    // whatever a browser sends: neither its page nor another channel comes over the picture
    let wanted = w.want();
    app.web.is_guest = true;
    for wish in [Wish::Look, Wish::Start(r5()), Wish::Pair, Wish::Channels(Source::Analog)] {
        assert_eq!(app.web_grant(Place::Home, 0, vec![wish.clone()], ""), Err("Receiver on".into()), "{wish:?}");
    }
    app.web.is_guest = false;
    assert!(app.place == Place::Live && w.want() == wanted);
    // the recordings' files are not read then
    assert!(!ask(w, &mut app, "beside sure\nclips").contains("\"more\":true"));
}

/// Nobody knows whether the drone is armed: a guest neither restarts its picture nor touches a service
fn nothing_else(w: &World) {
    let (mut app, _lock) = w.analog();
    assert_eq!(app.why_not_now(), None);
    let part = |app: &App, id: &str| app.parts.place(id).unwrap();
    let (analog, home) = (part(&app, "analog"), part(&app, HOME));
    let set = |at: usize, key: &str| Wish::Set(at, vec![(key.into(), "1".into())]);
    let longer = Wish::Keep(Box::new(Fleet { hold: app.fleet.hold + 1, ..app.fleet.clone() }));
    let mut signs = app.osd;
    signs.all.when[Sign::Battery as usize] = When::Off;
    let all = [
        set(analog, "bandwidth"),
        set(analog, "antennas"),
        set(analog, "tomorrow"),
        set(home, "sound"),
        longer,
        Wish::KeepOsd(Box::new(signs)),
        Wish::Ask { what: "set", a: "power_on".into(), b: "0".into() },
        Wish::Clear(true),
    ];
    let (fleet, osd) = (app.fleet.clone(), app.osd);
    for wish in all {
        app.web.is_guest = true;
        assert_eq!(app.web_grant(Place::Part, analog, vec![wish.clone()], ""), Err("Receiver on".into()), "{wish:?}");
        assert_eq!(app.web_slid(Place::Part, analog, vec![wish.clone()]), Err("Receiver on".into()), "{wish:?}");
    }
    app.web.is_guest = false;
    assert!(app.fleet == fleet && app.osd == osd && app.place == Place::Live && app.is_running());
}

/// Who is logged in, or on the cable, changes every setting, always. Whatever the receiver and DJI's link say
fn who_is_known(w: &World) {
    let (mut app, _lock) = w.analog();
    let part = app.parts.place("analog").unwrap();
    let value = |app: &App, key: &str| app.parts.list[part].field(key).unwrap().value.clone();
    for air in FLIES.into_iter().chain([Air::Nothing]) {
        w.air(air);
        for armed in ["", "armed=1\n", "armed=0\n"] {
            w.put("run/radio/status", &format!("source=analog\nchannel=R5\nvideo=1\nsignal=3\n{armed}at={}\n", app.now));
            for may in ["beside sure", "sure", "beside proven", "beside proven\nguest", "beside kept\nguest"] {
                for (label, key) in [("Bandwidth", "bandwidth"), ("Antennas", "antennas")] {
                    let how = format!("{air:?} {armed:?} {may} {label}");
                    let now = page(w, &mut app, may, Place::Part, part);
                    assert!(!now.contains("\"off\"") && now.contains("\"beside\":true"), "{how}: {now}");
                    let was = value(&app, key);
                    let done = ["right", "left"].map(|turn| ask(w, &mut app, &format!("{may}\n{turn}\n{}\n{part}\n{}", Place::Part as i32, row(&now, label))));
                    assert!(value(&app, key) != was, "{how}: {done:?}");
                    app.web_rests();
                    assert_eq!(tg::setting("analog", key).unwrap(), value(&app, key), "{how}");
                }
            }
            // and a guest without the password none of it
            let now = page(w, &mut app, "beside\nguest", Place::Part, part);
            let was = value(&app, "bandwidth");
            for (may, turn) in [("read", "right"), ("read", "left"), ("beside", "right"), ("beside", "left"), ("beside sure", "right")] {
                ask(w, &mut app, &format!("{may}\nguest\n{turn}\n{}\n{part}\n{}", Place::Part as i32, row(&now, "Bandwidth")));
            }
            assert_eq!(value(&app, "bandwidth"), was, "{air:?} {armed:?}: a guest");
        }
    }
    w.air(Air::Nothing);
    assert!(app.place == Place::Live, "the picture stays");
}

/// The browser has the page from before it: the next press counts all the same
fn it_starts_meanwhile(w: &World) {
    let before = page(w, &mut w.calm(Air::Nothing), "sure", Place::Group, DISPLAY);
    let (mut app, _lock) = w.analog();
    for may in ["sure", "beside sure"] {
        let now = page(w, &mut app, may, Place::Group, DISPLAY);
        assert_eq!(row(&now, "Status icons").split('\n').next(), row(&before, "Status icons").split('\n').next());
        let next = ask(w, &mut app, &format!("{may}\nright\n{}\n{DISPLAY}\n{}", Place::Group as i32, row(&now, "Status icons")));
        assert_ne!(row(&next, "Status icons"), row(&now, "Status icons"), "{may}: {next}");
    }
}

/// Seen at once, ten times a second at most, and kept when it rests
fn live(w: &World) {
    let (mut app, _lock) = w.analog();
    app.open_settings();
    app.screen = Screen::unseen(c"home");
    for (label, key) in LIVE {
        let [first, one, other] = if key == BLUR { [7, 13, 24] } else { [50, 60, 70] };
        slide(w, &mut app, "beside sure", label, first);
        app.now += 1000;
        app.web_step();
        let kept = on_disk(key);
        assert_eq!((&*kept, app.own_setting(key)), (&*first.to_string(), &*first.to_string()), "{label}");
        let mut drawn = 0;
        app.dirty = false;
        // 20 steps in 400 ms
        for step in 0..20 {
            app.now += 20;
            let to = if step % 2 == 0 { one } else { other };
            let said = slide(w, &mut app, "beside sure", label, to);
            assert!(said.contains(&format!("\"now\":{to},")) && app.own_setting(key) == to.to_string(), "{label} {said}");
            assert_eq!(on_disk(key), kept, "{label}: it still moves");
            drawn += i32::from(std::mem::take(&mut app.dirty));
        }
        assert!((3..=5).contains(&drawn), "{label}: drawn {drawn} times");
        // the last one is drawn, too
        app.now += 100;
        app.web_step();
        assert!(app.dirty && on_disk(key) == kept, "{label}");
        app.now += 400;
        app.web_step();
        assert_eq!((&*on_disk(key), app.own_setting(key)), (&*other.to_string(), &*other.to_string()), "{label}");
    }
}

/// What Analog's picture and the signs are is written when they rest, too. Until then a page that is opened does not undo it
fn others_rest(w: &World) {
    let (mut app, _lock) = w.analog();
    let part = app.parts.place("analog").unwrap();
    let file = |app: &App, name: &str| fs::read_to_string(app.places.root.join(name)).unwrap_or_default();
    let osd = |app: &App| fs::read_to_string(app.places.osd()).unwrap_or_default();
    let (tones_before, osd_before) = (file(&app, tones::CONF), osd(&app));
    let by = |app: &mut App, wish: Wish| app.web_grant(Place::Part, part, vec![wish], "").unwrap();
    for _ in 0..3 {
        let next = app.bar.tones.step(0, 1);
        by(&mut app, Wish::Tones(next));
        let mut set = app.osd;
        set.all.down += 1;
        by(&mut app, Wish::KeepOsd(Box::new(set)));
        app.now += 100;
        app.web_step();
        app.look_at_picture();
        assert_eq!((app.bar.tones, app.osd), (next, set));
        assert_eq!((file(&app, tones::CONF), osd(&app)), (tones_before.clone(), osd_before.clone()), "they still move");
    }
    app.now += 500;
    app.web_step();
    let is_kept = |app: &App| (file(app, tones::CONF) == app.bar.tones.text(), OsdSet::load(&app.places.osd()) == app.osd);
    assert_eq!(is_kept(&app), (true, false), "one after the other");
    app.now += 100;
    app.web_step();
    assert_eq!(is_kept(&app), (true, true));
    // the wearer's own is written at once, and nothing comes after it
    let mine = app.bar.tones.step(1, 1);
    let theirs = app.bar.tones.step(0, 1);
    by(&mut app, Wish::Tones(theirs));
    app.grant(Wish::Tones(mine));
    assert_eq!(file(&app, tones::CONF), mine.text());
    app.now += 1000;
    app.web_step();
    assert_eq!((file(&app, tones::CONF), app.bar.tones), (mine.text(), mine));
}

/// Analog's own bar is writing its file: Home goes on, and its change comes when the file is free
fn the_picture_file_is_taken(w: &World) {
    let (mut app, _lock) = w.analog();
    let part = app.parts.place("analog").unwrap();
    let root = app.places.root.clone();
    let file = || fs::read_to_string(root.join(tones::CONF)).unwrap_or_default();
    let before = file();
    let round = |app: &mut App, ms: i64| {
        for _ in 0..ms / 100 {
            app.now += 100;
            app.web_step();
        }
    };
    fs::create_dir_all(root.join("run/analog")).unwrap();
    let held = fs::File::create(root.join("run/analog/picture.lock")).unwrap();
    held.try_lock().unwrap();
    app.open_part(part);
    app.notice.clear();
    let by = app.bar.tones.now()[0].signum().max(0) * -2 + 1;
    let next = app.bar.tones.step(0, by);
    app.grant(Wish::Tones(next));
    round(&mut app, 2000);
    assert_eq!((file(), app.bar.tones.now(), &*app.notice), (before.clone(), next.now(), ""));
    // a page that is opened does not undo it
    app.open_part(part);
    assert_eq!(app.bar.tones.now(), next.now());
    round(&mut app, 2000);
    assert_eq!(&*app.notice, "Not saved: file in use");
    app.notice.clear();
    round(&mut app, 4000);
    assert_eq!((file(), &*app.notice), (before, ""), "that is said once");
    drop(held);
    round(&mut app, 1000);
    assert_eq!((file(), app.bar.tones.now()), (next.text(), next.now()));
    // the bar's change, which has no page to say it: the same way
    held_once(&mut app, &root, round);
}

fn held_once(app: &mut App, root: &std::path::Path, round: impl Fn(&mut App, i64)) {
    let held = fs::File::open(root.join("run/analog/picture.lock")).unwrap();
    held.try_lock().unwrap();
    app.bar.tones = app.bar.tones.step(1, 1);
    assert!(app.bar.tones.store(root).is_err() && app.bar.tones.waits());
    round(app, 1000);
    drop(held);
    round(app, 1000);
    assert_eq!(fs::read_to_string(root.join(tones::CONF)).unwrap(), app.bar.tones.text());
    assert!(!app.bar.tones.waits());
}

/// Many browsers move all that they can: ten are written in a second, and in the end each is as it was moved last
fn many_at_once(w: &World) {
    let (mut app, _lock) = w.analog();
    let part = app.parts.place(HOME).unwrap();
    let keys: Vec<String> = (0..25).map(|n| format!("many_{n}")).collect();
    let fields = keys.iter().map(|key| Field { key: key.clone(), kind: Kind::Number, max: 100, step: 10, ..Field::default() });
    app.parts.list[part].fields.extend(fields);
    for to in ["10", "20"] {
        keys.iter().for_each(|key| app.web_moves(part, key, to));
    }
    let waiting = |app: &App| app.parts.list[part].moved.len();
    assert_eq!(waiting(&app), 25);
    app.now += 500;
    for _ in 0..50 {
        app.web_step();
        app.now += 20;
    }
    assert!((14..=15).contains(&waiting(&app)), "{} wait after a second", waiting(&app));
    app.web_rests();
    assert_eq!(waiting(&app), 0);
}

/// No slider: the same row is pressed as fast as it goes, with a login or without. A setting, and "Show on Home", which is kept with the
/// drones
fn fast_presses(w: &World) {
    let (mut app, _lock) = w.analog();
    let part = app.parts.place("analog").unwrap();
    for may in ["beside proven\nguest", "beside sure"] {
        let drones = app.places.fleet();
        for (label, place) in [("Noise reduction", Place::Advanced), ("Show on Home", Place::Part)] {
            let text = || {
                if label == "Show on Home" {
                    fs::read_to_string(&drones).unwrap_or_default()
                } else {
                    ["temporal_filter", "noise_level"].map(|key| tg::setting("analog", key).unwrap_or_default()).join(" ")
                }
            };
            app.now += 1000;
            app.web_step();
            let (before, first) = (text(), page(w, &mut app, may, place, part));
            for _ in 0..37 {
                app.now += 20;
                let now = page(w, &mut app, may, place, part);
                ask(w, &mut app, &format!("{may}\nright\n{}\n{part}\n{}", place as i32, row(&now, label)));
                assert_eq!(text(), before, "{may} {label}: it still moves");
            }
            let last = page(w, &mut app, may, place, part);
            assert_ne!(row(&last, label), row(&first, label), "{may} {label}");
            app.now += 400;
            // a row may have more than one setting
            for _ in 0..5 {
                app.now += 100;
                app.web_step();
            }
            assert_ne!(text(), before, "{may} {label}: the last one is written");
            app.parts.list.iter_mut().for_each(|p| p.look_at_settings());
            app.fleet = home_pages::fleet::load(&app.places.fleet());
            assert_eq!(row(&page(w, &mut app, may, place, part), label), row(&last, label), "{may} {label}");
        }
    }
}

/// The wearer opens the bar with the picture's numbers right after a browser has moved one
fn the_bar_opens_meanwhile(w: &World) {
    let (mut app, _lock) = w.analog();
    let part = app.parts.place("analog").unwrap();
    app.look_at_picture(); // as its page does when it is opened
    let next = app.bar.tones.step(0, 1);
    app.web_grant(Place::Part, part, vec![Wish::Tones(next)], "").unwrap();
    app.now += 100;
    app.open_bar(Key::Down);
    assert_eq!((app.place, app.bar.tones), (Place::Bar, next));
    assert_eq!(tones::Tones::load(&app.places.root), next);
}

/// Another page reads the settings again, the wearer's own press comes later, or Home ends
fn before_it_rests(w: &World) {
    let (mut app, _lock) = w.analog();
    let part = app.parts.place(HOME).unwrap();
    let moved = |app: &mut App, to: i32| {
        slide(w, app, "beside sure", "Blur", to);
        assert_eq!(app.own_setting(BLUR), to.to_string());
    };
    moved(&mut app, 20);
    app.parts.list.iter_mut().for_each(|p| p.look_at_settings());
    assert_eq!(app.own_setting(BLUR), "20");
    app.grant(Wish::Set(part, vec![(BLUR.into(), "25".into())]));
    app.now += 1000;
    app.web_step();
    assert_eq!((&*on_disk(BLUR), app.own_setting(BLUR)), ("25", "25"), "the wearer's is the last one");
    moved(&mut app, 11);
    app.web_rests();
    assert_eq!(on_disk(BLUR), "11");
}

/// The joystick held Right: from one end to the other in less than two seconds, one step at a time, and no further
fn many_steps(w: &World) {
    let mut app = w.calm(Air::Nothing);
    let part = app.parts.place(HOME).unwrap();
    assert!(app.set(part, BLUR, "0"));
    app.key_down(Key::Right);
    app.key_held(None); // only then a number goes on
    app.go(Place::Part, 0);
    (app.at, app.rail) = (part, false);
    for n in 0.. {
        app.sel = n;
        let nav = app.nav();
        if app.with_home(|h| home_pages::list::tells(h, &nav)).1 == "Blur" {
            break;
        }
        assert!(n < 50, "no such row");
    }
    app.key_down(Key::Right);
    let (mut now, mut took) = (1, 0);
    assert_eq!(app.own_setting(BLUR), "1");
    while took < 1840 {
        app.now += 10;
        took += 10;
        app.key_held(Some(Key::Right));
        let is = app.own_setting(BLUR).parse::<i32>().unwrap();
        assert!(is - now <= 1, "{now} {is}");
        now = is;
    }
    assert_eq!((now, on_disk(BLUR)), (25, "25".into()));
}

const INSTALLED: &str = "vendor/tinkerglass/current/settings";
const CONFIG: &str = "data/tinkerglass/config";

/// As mods/home/mod.json has them
fn with_panels(before: &str) -> String {
    let one = |key: &str, label: &str, usual: i32, ends: &str| format!("int\thome\t{key}\t{usual}\t{label}\t{ends}\nlive\thome\t{key}\n");
    let all = [(BLUR, "Blur", 20, "0|25|1|px"), (DARKNESS, "Panel darkness", 80, "0|100|10|%"), (THROUGH, "Panel transparency", 60, "0|100|10|%")];
    all.iter().fold(before.to_owned(), |text, (key, label, usual, ends)| text + &one(key, label, *usual, ends))
}

/// The goggles have these settings, and are as before afterwards
pub(super) fn all(w: &World) {
    let kept = || fs::read_dir(w.0.join(CONFIG)).unwrap().map(|f| f.unwrap().path()).map(|f| (fs::read(&f).unwrap(), f)).collect::<Vec<_>>();
    let (installed, before) = (fs::read_to_string(w.0.join(INSTALLED)).unwrap(), kept());
    w.put(INSTALLED, &with_panels(&installed));
    each(w);
    w.put(INSTALLED, &installed);
    kept().iter().for_each(|(_, f)| fs::remove_file(f).unwrap());
    before.iter().for_each(|(text, f)| fs::write(f, text).unwrap());
}

fn each(w: &World) {
    every_look(w);
    not_with_a_drone(w);
    refused_by_the_row(w);
    nothing_else(w);
    who_is_known(w);
    it_starts_meanwhile(w);
    live(w);
    before_it_rests(w);
    many_steps(w);
    others_rest(w);
    the_picture_file_is_taken(w);
    many_at_once(w);
    fast_presses(w);
    the_bar_opens_meanwhile(w);
}
