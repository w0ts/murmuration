//! The goggles' web page asks for Settings, over the socket.

use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;

use home_pages::field::{Field, Kind};
use home_pages::services::{Phase, Service, ServiceRow};

use super::*;

/// The page with the joystick and Back, as in its address
const CONTROLS: i32 = Place::General as i32;

/// As the web server does, and Home goes on meanwhile
pub(super) fn ask(w: &World, app: &mut App, what: &str) -> String {
    let mut line = UnixStream::connect(w.0.join("run/home/web.sock")).unwrap();
    line.write_all(what.as_bytes()).unwrap();
    line.shutdown(Shutdown::Write).unwrap();
    line.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
    for _ in 0..3 {
        app.web_step();
        looked(app);
    }
    let mut got = String::new();
    line.read_to_string(&mut got).unwrap();
    got
}

/// The words that press this row, as it is now
pub(super) fn row(page: &str, label: &str) -> String {
    let at = page.find(&format!("\"label\":\"{label}\"")).unwrap_or_else(|| panic!("no {label} in {page}"));
    let id = page[..at].rsplit("\"id\":").next().unwrap().trim_end_matches(',');
    let value = page[at..].split("\"value\":\"").nth(1).unwrap().split('"').next().unwrap();
    format!("{id}\n{label}\n{value}")
}

/// Home sleeps, and somebody asks: it does not sleep on
fn wakes_home(w: &World) {
    let mut app = w.calm(Air::Nothing);
    let now = app.now;
    let late = |ms| std::time::Instant::now() + std::time::Duration::from_millis(ms);
    let before = late(40);
    app.web.wait(now, 50);
    assert!(std::time::Instant::now() >= before && !app.web.is_rung(now), "nobody asks");
    let path = w.0.join("run/home/web.sock");
    let door = path.clone();
    let asks = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(30));
        UnixStream::connect(door).unwrap()
    });
    let before = late(3000);
    app.web.wait(now, 5000);
    let is_open = |app: &App, now| app.web.bell(now, 100).1.is_some();
    assert!(std::time::Instant::now() < before && app.web.is_rung(now) && is_open(&app, now));
    // that one says only a part of it: the next one is heard all the same, and the rest soon
    let mut slow = asks.join().unwrap();
    slow.write_all(b"change\n").unwrap();
    app.web_step();
    assert!(!app.web.is_rung(now) && is_open(&app, now) && app.web.bell(now, 100).0 == 20);
    let next = UnixStream::connect(&path).unwrap();
    assert!(app.web.is_rung(now), "the first one hides the door");
    drop((slow, next));
    app.web_step();
    // who asks again and again gets one round in 20 ms
    ask(w, &mut app, "read\nkeys\n7\n1\n");
    let _again = UnixStream::connect(&path).unwrap();
    assert!(!app.web.is_rung(now) && !is_open(&app, now) && app.web.bell(now, 100).0 == 20);
    assert!(app.web.bell(now, 5).0 == 5 && !is_open(&app, now + 19) && app.web.is_rung(now + 20));
    app.web_step();
}

pub(super) fn from_the_browser(w: &World) {
    wakes_home(w);
    let mut app = w.calm(Air::Nothing);
    let mark = w.0.join("run/home/secret");
    // a test before this one may have ended on a page with a password
    let _ = fs::remove_file(&mark);
    let was = app.place;
    app.secret_step();
    assert!(!mark.exists());
    app.go(Place::System, 0);
    app.draw();
    assert!(mark.exists(), "before the user name is in the picture");
    app.go(was, 0);
    app.draw();
    assert!(mark.exists(), "the picture before is still on its way");
    app.now += 2000;
    app.secret_step();
    assert!(!mark.exists());
    stars_until_pressed(w, &mut app);
    let place = app.place;
    let all = ask(w, &mut app, &format!("change\npage\n{CONTROLS}\n0"));
    let hold = row(&all, "Hold Back: stop receiver");
    let (before, press) = (app.fleet.hold, format!("right\n{CONTROLS}\n0\n{hold}"));
    let after = ask(w, &mut app, &format!("sure\n{press}"));
    assert!(app.fleet.hold != before && row(&after, "Hold Back: stop receiver") != hold, "{after}");
    app.web_rests();
    assert_eq!(home_pages::fleet::load(&app.places.fleet()).hold, app.fleet.hold, "it is kept");
    let now = app.fleet.hold;
    assert!(ask(w, &mut app, &format!("sure\n{press}")).contains("Changed meanwhile"));
    let fresh = format!("right\n{CONTROLS}\n0\n{}", row(&after, "Hold Back: stop receiver"));
    assert!(ask(w, &mut app, &format!("read\n{fresh}")).contains("Not now"));
    assert_eq!((app.fleet.hold, app.place), (now, place), "nothing else, and Home stays where it is");
    assert_eq!(ask(w, &mut app, "nonsense"), "{}");
    assert!(ask(w, &mut app, "read\nlog\n0\n0\n").contains("\"logs\":[\"All logs\""));
    let list = ask(w, &mut app, "change\nclips");
    let n = app.recordings.clips.list.len();
    assert!(n > 0 && list.matches("\"who\"").count() == n && list.contains("100MEDIA/DJI_0101.MOV"), "{list}");
    for _ in 0..n {
        ask(w, &mut app, "change\nclips");
    }
    let last = ask(w, &mut app, "change\nclips");
    assert!(last.contains("\"more\":false") && last.contains("\"long\":"), "{last}");
    assert_eq!(app.place, place);
    // what is open here keeps its place in the list
    let new = w.0.join("DCIM/100MEDIA/DJI_0999.MOV");
    fs::copy(w.0.join("DCIM/100MEDIA/DJI_0101.MOV"), &new).unwrap();
    app.place = Place::ClipDelete;
    ask(w, &mut app, "change\nclips");
    assert_eq!(app.recordings.clips.list.len(), n);
    app.place = place;
    ask(w, &mut app, "change\nclips");
    assert_eq!(app.recordings.clips.list.len(), n + 1);
    fs::remove_file(new).unwrap();
    drop(app);

    let mut app = w.calm(Air::Lost);
    let before = app.fleet.hold;
    let page = ask(w, &mut app, &format!("change\npage\n{CONTROLS}\n0"));
    let press = format!("sure\nright\n{CONTROLS}\n0\n{}", row(&page, "Hold Back: stop receiver"));
    let guest = press.replacen("sure", "read\nguest", 1);
    assert!(ask(w, &mut app, &guest).contains("Not now"), "a drone may be in the air");
    assert_eq!(app.fleet.hold, before);
    ask(w, &mut app, &press);
    assert_ne!(app.fleet.hold, before, "who is logged in does it all the same");
}

/// Beside a receiver: who may watch, as the web page "Streaming" asks. Not with a DJI drone
/// Sharing's page opened, a link shown, the page left and opened again: for others the picture stops only while the link is in it
fn stars_until_pressed(w: &World, app: &mut App) {
    let mark = w.0.join("run/home/secret");
    let (was, before) = (app.place, app.core.now.list.clone());
    let link = ServiceRow { id: "link".into(), label: "VLC, OBS link".into(), value: "http://made.up/live/word.mp4".into(), ..ServiceRow::default() };
    app.core.now.list = vec![Service { id: "share".into(), name: "Sharing".into(), rows: vec![link], ..Service::default() }];
    let shows = |app: &mut App| {
        app.draw();
        app.with_home(|h| home_pages::service_page::covered(h.services.list.first(), &h.uncovered).rows.iter().any(|r| r.value.contains("word")))
    };
    app.at = 0;
    app.go(Place::Service, 0);
    assert!(!shows(app) && !mark.exists(), "stars are no login data");
    app.grant(Wish::Uncover("link".into()));
    app.draw();
    assert!(mark.exists(), "before the link is in the picture");
    assert!(shows(app));
    app.grant(Wish::Uncover("link".into()));
    assert!(!shows(app) && mark.exists(), "the picture before is still on its way");
    app.now += 2000;
    app.draw();
    assert!(!mark.exists());
    app.grant(Wish::Uncover("link".into()));
    app.draw();
    app.go(was, 0);
    app.draw();
    app.go(Place::Service, 0);
    assert!(!shows(app), "who comes back finds stars");
    app.now += 2000;
    app.go(was, 0);
    app.draw();
    app.core.now.list = before;
}

/// Every kind of text but a name is for who has logged in only: as long as the keyboard is open, and a moment longer
fn typed_text_is_hidden(w: &World) {
    let mark = w.0.join("run/home/secret");
    for (typed, title, is_hidden) in [
        (Typed::Name, "Name", false),
        (Typed::RadioName, "Name on radio", false),
        (Typed::Goggles, "Goggles' name", false),
        (Typed::Part(0), "Bind phrase", true),
        (Typed::Service, "Wi-Fi password", true),
        (Typed::User, "User name", true),
        (Typed::Password, "Password", true),
    ] {
        let mut app = w.calm(Air::Nothing);
        app.draw();
        assert!(!mark.exists());
        app.grant(Wish::Type { title: title.into(), text: "made up".into(), key: "key".into(), most: 63, typed });
        app.draw();
        assert_eq!((app.place, mark.exists()), (Place::Name, is_hidden), "{typed:?}");
        app.leave();
        app.now += 2000;
        app.draw();
        assert!(!mark.exists(), "{typed:?}");
    }
    // nobody said what it is
    let mut app = w.calm(Air::Nothing);
    app.go(Place::Name, 0);
    app.draw();
    assert!(mark.exists());
    app.go(Place::Home, 0);
    app.now += 2000;
    app.draw();
    assert!(!mark.exists());
}

/// It ended with a password on the screen: that stays there until the next one has drawn
fn left_by_a_home_before(w: &World) {
    let mark = w.0.join("run/home/secret");
    let mut app = w.calm(Air::Nothing);
    app.go(Place::Home, 0);
    app.drew = false;
    app.secret = Default::default();
    app.screen = Screen::unseen(c"home");
    fs::write(&mark, "").unwrap();
    for _ in 0..3 {
        app.now += 5000;
        app.secret_step();
        assert!(mark.exists(), "nothing was drawn yet");
    }
    app.draw();
    app.secret_step();
    assert!(mark.exists(), "the picture before is still on its way");
    app.now += 2000;
    app.secret_step();
    assert!(!mark.exists());
    // another program has the screen, and Home may not draw for hours
    app.secret = Default::default();
    app.screen = None;
    fs::write(&mark, "").unwrap();
    app.secret_step();
    assert!(mark.exists());
    app.now += 2000;
    app.secret_step();
    assert!(!mark.exists());
}

/// Which TV shows the picture is not for a guest of a trusted network without the password
fn a_guest_chooses_no_tv(w: &World) {
    let den = ServiceRow { id: "tv:a".into(), label: "Den".into(), value: "Mac".into(), ..ServiceRow::default() };
    let tvs = Service { id: "airplaytv".into(), name: "TV".into(), phase: Phase::On, rows: vec![den], ..Service::default() };
    let mut app = w.calm(Air::Nothing);
    app.core.now.list = vec![tvs];
    let of = Place::Service as i32;
    for (who, is_guest) in [("", false), ("guest\n", true), ("", false)] {
        let page = ask(w, &mut app, &format!("sure\n{who}service\nairplaytv"));
        assert_eq!((page.contains("\"sure\":1"), page.contains("\"off\"")), (is_guest, false), "{page}");
        let said = ask(w, &mut app, &format!("sure\n{who}ok\n{of}\n0\n{}", row(&page, "Den")));
        assert_eq!(said.contains("\"said\":\"Log in to change\""), is_guest, "{said}");
        // whoever comes next, the wearer too, is no guest because this one was
        assert_eq!((app.web.is_guest, app.web.is_for_guest, app.with_home(|h| h.is_guest)), (false, false, false), "{who}");
    }
}

pub(super) fn sharing_beside_a_receiver(w: &World) {
    typed_text_is_hidden(w);
    left_by_a_home_before(w);
    a_guest_chooses_no_tv(w);
    let choices = ["Off", "Open"].map(String::from).to_vec();
    let view = Field { kind: Kind::Choice, live: true, key: "view".into(), label: "Goggles view".into(), value: "Off".into(), choices, ..Field::default() };
    let share = Service { id: "share".into(), name: "Sharing".into(), phase: Phase::On, fields: vec![view], ..Service::default() };
    let (mut app, lock) = w.analog();
    let try_it = |app: &mut App, may: &str| {
        app.core.now.list = vec![share.clone()];
        let page = ask(w, app, &format!("{may}\nservice\nshare"));
        assert!(page.contains("\"choices\":[\"Off\",\"Open\"]"), "{page}");
        let of = Place::Service as i32;
        ask(w, app, &format!("{may}\nchoose\n{of}\n0\n{}\nOpen", row(&page, "Goggles view")))
    };
    let not_now = "\"said\":\"Not now\"";
    for (may, is_open) in [("read", false), ("change", true), ("sure", true), ("beside", true), ("beside sure", true)] {
        assert_eq!(!try_it(&mut app, may).contains(not_now), is_open, "{may}");
    }
    assert_eq!(ask(w, &mut app, "beside\nservice\nnetwork"), "{}");
    drop((app, lock));
    let mut app = w.calm(Air::Lost);
    assert!(try_it(&mut app, "beside\nguest").contains(not_now), "a drone may be in the air");
    assert!(!try_it(&mut app, "beside sure").contains(not_now), "who is logged in changes it all the same");
}

/// The app looks itself whether the warning was shown, whatever a browser sends
pub(super) fn the_region(w: &World) {
    use home_pages::fpvos::held::{Seen, State, Unit};
    use home_pages::fpvos::power::Shown;
    use home_pages::region::{Zone, CHOSEN};
    let (page, asks) = (Place::Region as i32, Place::RegionAsk as i32);
    let mut app = w.calm(Air::Nothing);
    let hand = |app: &App| app.parts.find("fpvos").and_then(|p| p.region.clone()).unwrap().hand;
    let power = |app: &App| app.parts.find("fpvos").and_then(|p| p.field("air_power").cloned()).unwrap();
    let is = |app: &App, zone: Option<Zone>| assert_eq!((hand(app), tg::path(CHOSEN).exists()), (zone, zone.is_some()));
    is(&app, None);
    // as fpvOS's session has it while it runs
    let state = State { unit: Unit::Linked, address: "0a1b2c3d".into(), mw: 201, mhz: 20, ..State::default() };
    app.parts.list.iter_mut().filter(|p| p.id == "fpvos").for_each(|p| p.holds(Shown { seen: Seen::Is(state.clone()), ..Shown::default() }));
    assert_eq!(&*power(&app).value, "25 mW");
    let yes = |at: i32, name: &str| format!("ok\n{asks}\n{at}\n2\nSet {name}\n");
    let usa = |word: &str| format!("sure\n{}\n{word}", yes(1, "USA and Canada"));
    let word = |page: &str| page.split("\"word\":\"").nth(1).map(|t| t.split('"').next().unwrap().to_owned());
    let refused = |app: &mut App, what: &str| {
        let said = ask(w, app, what);
        assert!(said.contains("Read the warning first") && word(&said).is_none(), "a refusal gives no word: {said}");
        is(app, None);
    };
    // blindly, then with the warning of another region
    let blind = format!("sure\n{}", yes(1, "USA and Canada"));
    refused(&mut app, &blind);
    refused(&mut app, &blind);
    let other = word(&ask(w, &mut app, &format!("sure\npage\n{asks}\n0"))).unwrap();
    refused(&mut app, &usa(&other));
    // another browser has the warning open: this one has not
    let warning = format!("sure\npage\n{asks}\n1");
    let old = word(&ask(w, &mut app, &warning)).unwrap();
    refused(&mut app, &blind);
    refused(&mut app, &usa(""));
    refused(&mut app, &usa(&"0".repeat(old.len())));
    // by no other way, whatever it brings with it
    let fresh = word(&ask(w, &mut app, &warning)).unwrap();
    let place = Place::RegionAsk;
    for (what, more) in [("choose", &*fresh), ("choose", "USA and Canada"), ("slide", "1"), ("type", &fresh), ("right", &fresh)] {
        let said = ask(w, &mut app, &format!("sure\n{what}\n{asks}\n1\n2\nSet USA and Canada\n\n{more}"));
        assert!(!said.contains("\"said\":\"\""), "{what}: {said}");
        is(&app, None);
    }
    for (place, at, word) in [(place, 1, ""), (place, 0, &*fresh), (Place::Region, 1, &fresh), (Place::Region, 0, "")] {
        let wishes = vec![Wish::Region(Some(Zone::Usa)), Wish::Leave];
        assert_eq!(app.web_grant(place, at, wishes, word), Err("Read the warning first".into()), "{place:?} {at}");
        assert!(app.web_typed(place, at, Wish::Region(Some(Zone::Usa)), &fresh).is_err());
        is(&app, None);
    }
    // a guest of a trusted network reads the warning, too, and chooses none without the password typed for it (web_password.rs)
    assert!(word(&ask(w, &mut app, &format!("change\nguest\npage\n{asks}\n1"))).is_some());
    for (may, why) in [("change", "Log in to change"), ("kept", "Password required")] {
        let said = ask(w, &mut app, &format!("{may}\nguest\n{}\n{fresh}", yes(1, "USA and Canada")));
        assert!(said.contains(&format!("\"said\":\"{why}\"")) && word(&said).is_none(), "{may}: {said}");
        is(&app, None);
    }
    // too long ago
    app.now += 121_000;
    refused(&mut app, &usa(&old));
    // as it is meant, whatever other browsers look at meanwhile. Then it shows the page before, with the region
    let shown = ask(w, &mut app, &warning);
    assert!(shown.contains("Local rules: pilot"));
    let mine = word(&shown).unwrap();
    let theirs = word(&ask(w, &mut app, &warning)).unwrap();
    assert!(mine != theirs && mine.len() == 32);
    assert!(word(&ask(w, &mut app, &format!("sure\npage\n{page}\n0"))).is_none());
    let after = ask(w, &mut app, &usa(&mine));
    assert!(after.contains(&format!("\"here\":\"{page}/0\"")) && after.contains("\"said\":\"\""), "{after}");
    is(&app, Some(Zone::Usa));
    assert_eq!((&*power(&app).value, power(&app).choices.len()), ("Up to 200 mW", 4), "up to what is allowed there");
    // back without a question, but not by a guest
    let djis = row(&after, "DJI region file: unknown");
    assert!(ask(w, &mut app, &format!("change\nguest\nok\n{page}\n0\n{djis}")).contains("\"said\":\"Log in to change\""));
    is(&app, Some(Zone::Usa));
    ask(w, &mut app, &format!("sure\nok\n{page}\n0\n{djis}"));
    is(&app, None);
    assert_eq!((&*power(&app).value, power(&app).choices.len()), ("25 mW", 1));
    // once, and after an answer the warning is to be read anew
    refused(&mut app, &usa(&mine));
    refused(&mut app, &usa(&theirs));
    // so many are open at once, the oldest is asked to look again
    let first = word(&ask(w, &mut app, &warning)).unwrap();
    (0..8).for_each(|_| drop(ask(w, &mut app, &warning)));
    refused(&mut app, &usa(&first));

    // on the goggles: Cancel changes nothing, the other answer does, and Back is where it was
    let fpvos = app.parts.place("fpvos").unwrap();
    app.open_settings();
    app.enter(Place::Part, fpvos);
    app.enter(Place::Region, 0);
    (app.rail, app.sel) = (false, 1);
    app.draw();
    press(&mut app, Key::Ok);
    assert_eq!((app.place, app.at, app.sel), (Place::RegionAsk, 0, 0), "on Cancel");
    press(&mut app, Key::Ok);
    assert_eq!((app.place, hand(&app)), (Place::Region, None));
    press(&mut app, Key::Ok);
    press(&mut app, Key::Down);
    press(&mut app, Key::Ok);
    assert_eq!(app.place, Place::Region);
    is(&app, Some(Zone::Europe));

    // it cannot be deleted: the old choice counts, and the log says that
    let folder = |mode| fs::set_permissions(tg::path(CHOSEN).parent().unwrap(), PermissionsExt::from_mode(mode)).unwrap();
    let log = tg::path("/data/tinkerglass/log/tinkerglass.log");
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    folder(0o500);
    // the log takes so many lines a second, and all that was walked before counts
    let said = (0..40).find_map(|_| {
        app.grant(Wish::Region(None));
        let line = fs::read_to_string(&log).unwrap_or_default().lines().rfind(|l| l.contains("cannot save fpvOS")).map(str::to_owned);
        line.or_else(|| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            None
        })
    });
    folder(0o700);
    is(&app, Some(Zone::Europe));
    assert_eq!(&*app.notice, crate::NOT_SAVED);
    assert!(said.as_ref().is_some_and(|l| l.contains("cannot save fpvOS region, now Europe: ")), "{said:?}");
    fs::remove_dir_all(log.parent().unwrap()).unwrap();

    // the User's files brought back from a copy: the same bytes
    let (file, kept) = (tg::path(CHOSEN), fs::read(tg::path(CHOSEN)).unwrap());
    fs::write(file.with_extension("copy"), &kept).unwrap();
    fs::rename(file.with_extension("copy"), &file).unwrap();
    drop(app);
    let mut app = w.calm(Air::Nothing);
    assert_eq!((hand(&app), fs::read(&file).unwrap()), (None, kept));
    let page = ask(w, &mut app, &format!("change\npage\n{page}\n0"));
    assert!(page.contains("Region file invalid: 25 mW, 5725-5850 MHz"), "{page}");
    app.grant(Wish::Region(None));
    is(&app, None);
    drop(app);

    // below a receiver, too: that one goes on with what it has read as it started
    let (mut app, _lock) = w.analog();
    app.grant(Wish::Region(Some(Zone::Usa)));
    assert_eq!((hand(&app), &*app.notice, app.is_running()), (Some(Zone::Usa), "", true));
    app.grant(Wish::Region(None));
    is(&app, None);
}
