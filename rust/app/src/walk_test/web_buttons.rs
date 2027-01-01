//! What the goggles' buttons do, asked for from the web page's Settings, over the socket.

use home_pages::field::{Field, Kind};
use home_pages::services::{Phase, Service};

use super::web::{ask, row};
use super::*;

/// The words of a page that is about one of many: with what it said that it is
pub(super) fn at(page: &str) -> String {
    let of = |name: &str| page.split(&format!("\"{name}\":\"")).nth(1).map(|t| t.split('"').next().unwrap());
    let here = of("here").unwrap().replace('/', "\n");
    of("mark").map_or(here.clone(), |mark| format!("{here}.{mark}"))
}

fn press(w: &World, app: &mut App, may: &str, page: &str, label: &str) -> String {
    ask(w, app, &format!("{may}\nok\n{}\n{}", at(page), row(page, label)))
}

fn open(w: &World, app: &mut App, place: Place, at: usize) -> String {
    ask(w, app, &format!("change\npage\n{}\n{at}", place as i32))
}

fn said(page: &str) -> &str {
    page.split("\"said\":\"").nth(1).unwrap().split('"').next().unwrap()
}

/// With "Remote control" on, or off
pub(super) fn with_remote(app: &mut App, on: &str) {
    let field = Field { kind: Kind::Switch, key: "remote".into(), label: "Remote control".into(), value: on.into(), ..Field::default() };
    let page = Service { id: "airdrop".into(), name: "Web page".into(), phase: Phase::On, fields: vec![field], ..Service::default() };
    let psk = Field { kind: Kind::Secret, key: "psk_2".into(), label: "Wi-Fi password".into(), value: "set".into(), ..Field::default() };
    let network = Service { id: "network".into(), name: "Network".into(), phase: Phase::On, fields: vec![psk], ..Service::default() };
    let backpack = Service { id: "backpack".into(), name: "ELRS Backpack".into(), phase: Phase::On, power_on: Some(true), ..Service::default() };
    app.core.now.list = vec![page, backpack, network];
}

/// All that the goggles' buttons do, from the web page's own settings. Who holds the goggles stays where that one is
pub(super) fn as_the_buttons(w: &World) {
    let mut app = w.calm(Air::Nothing);
    app.now += 5000;
    with_remote(&mut app, "on");
    app.go(Place::Home, 0);
    app.enter(Place::Tile, 1);
    let stands = |app: &App| (app.place, app.trail.len(), app.craft, app.typed.is_none());
    let (was, n, second) = (stands(&app), app.fleet.crafts.len(), app.fleet.crafts[1].clone());
    // a drone gets another name, and is moved
    let page = open(w, &mut app, Place::Craft, 0);
    let named = ask(w, &mut app, &format!("sure\ntype\n{}\n{}\nMade up", at(&page), row(&page, "Name")));
    assert_eq!((&*app.fleet.crafts[0].name, stands(&app)), ("Made up", was), "{named}");
    app.web_rests();
    assert_eq!(home_pages::fleet::load(&app.places.fleet()).crafts[0].name, "Made up", "it is kept");
    // it is another page now: the one from before does not count
    assert_eq!(said(&press(w, &mut app, "sure", &page, "Auto-connect")), "Changed meanwhile. Try again");
    // removed, after the question; the goggles are still on the second one, which is the first now
    let sure = open(w, &mut app, Place::Delete, 0);
    assert!(at(&press(w, &mut app, "sure", &sure, "Cancel")).starts_with("0\n") && app.fleet.crafts.len() == n);
    let gone = press(w, &mut app, "sure", &sure, "Remove");
    assert_eq!((app.fleet.crafts.len(), at(&gone).split('\n').next()), (n - 1, Some("0")), "{gone}");
    assert_eq!((app.place, app.at), (Place::Tile, 0));
    assert!(app.fleet.crafts[0] == second);
    assert_eq!(said(&press(w, &mut app, "sure", &sure, "Remove")), "Changed meanwhile. Try again");
    // and when that one goes, too, they are on no other one
    let sure = open(w, &mut app, Place::Delete, 0);
    press(w, &mut app, "sure", &sure, "Remove");
    assert_eq!((app.place, app.fleet.crafts.len()), (Place::Home, n - 2));
    // a new one: its page opens there
    let add = open(w, &mut app, Place::Add, 0);
    let new = press(w, &mut app, "sure", &add, "Analog");
    assert_eq!(at(&new).split('.').next().unwrap(), format!("{}\n{}", Place::Craft as i32, n - 2), "{new}");
    // a radio is paired with the key that it has, and deleted
    let page = open(w, &mut app, Place::Service, 1);
    let key = "0a".repeat(32);
    let paired = ask(w, &mut app, &format!("sure\ntype\n{}\n{}\n{key}", at(&page), row(&page, "Pair radio")));
    assert!(said(&paired) == "Radio 1 paired" && !paired.contains(&key), "{paired}");
    assert_eq!((app.calls.lend().radios, app.calls.new.is_none()), (vec![1], true));
    let sure = open(w, &mut app, Place::RadioDelete, 1);
    let gone = press(w, &mut app, "sure", &sure, "Delete");
    assert_eq!((said(&gone), app.calls.lend().radios), ("Radio 1 deleted", vec![]));
    assert!(at(&gone).starts_with(&format!("{}\n1", Place::Service as i32)), "{gone}");
    // the power, after its question
    let page = open(w, &mut app, Place::Power, 0);
    let sure = press(w, &mut app, "sure", &page, "Restart");
    assert!(at(&sure).starts_with(&format!("{}\n", Place::Sure as i32)) && app.place == Place::Home, "{sure}");
    let done = press(w, &mut app, "sure", &sure, "Restart");
    assert_eq!(said(&done), "Restart failed", "nobody restarts the made-up goggles");
    never_dji_for_ever(w, &mut app);
    a_recording(w, &mut app);
    who_may_not(w, &mut app);
    a_drone_comes(w, &mut app);
}

/// Nothing leads to it, but an address can be made up
fn never_dji_for_ever(w: &World, app: &mut App) {
    let last = home_pages::power::Do::DjiAlways as usize;
    let page = open(w, app, Place::Sure, last);
    assert!(!page.contains("Turn off") && !page.contains("permanently"), "{page}");
    let was = draws::kept(w);
    let said = ask(w, app, &format!("proven\nok\n{}\n{last}\n2\nTurn off\n", Place::Sure as i32));
    assert!(!said.contains("Starting DJI") && !app.notice.contains("Off after"), "{said}");
    assert!(draws::kept(w) == was, "something was written");
}

/// Between the web server's look and the change: a guest does not make a plain setting then. Who is logged in does, and who gives the
/// password with it
fn a_drone_comes(w: &World, app: &mut App) {
    for air in FLIES {
        w.air(Air::Nothing);
        app.now += 5000;
        app.tick();
        let page = open(w, app, Place::General, 0);
        let was = app.fleet.hold;
        w.air(air);
        let press = format!("sure\nright\n{}\n{}", at(&page), row(&page, "Hold Back: stop receiver"));
        let refused = ask(w, app, &press.replacen("sure", "change\nguest", 1));
        assert!(app.fleet.hold == was && ["Not now", "Password required"].contains(&said(&refused)), "{air:?}: {refused}");
        for who in ["sure", "kept\nguest", "proven\nguest"] {
            let now = open(w, app, Place::General, 0);
            let was = app.fleet.hold;
            let done = ask(w, app, &format!("{who}\nright\n{}\n{}", at(&now), row(&now, "Hold Back: stop receiver")));
            assert!(app.fleet.hold != was && said(&done).is_empty(), "{air:?} {who}: {done}");
        }
    }
}

/// Two browsers at the same time: each has the drone on its page that it has seen
pub(super) fn a_draft_each(w: &World) {
    let (mut app, _lock) = w.analog();
    app.go(Place::Home, 0);
    app.search.put_away();
    app.core.now.list = vec![];
    let craft = |channel: &str| Craft { channel: channel.into(), name: format!("On {channel}"), ..r5() };
    let add = |app: &mut App, c: Craft| {
        let landed = app.browse(Place::New, 0, |app| {
            app.grant_all(vec![Wish::Draft(Box::new(c)), Wish::Go(Place::Current, 0)]);
            app.landed()
        });
        assert_eq!(landed.0, Place::Current);
        landed.1
    };
    let (one, two) = (add(&mut app, craft("R5")), add(&mut app, craft("F4")));
    assert_ne!(one, two);
    for (at, name) in [(one, "On R5"), (two, "On F4"), (one, "On R5")] {
        let page = open(w, &mut app, Place::Current, at);
        assert!(page.contains(name) && page.contains(&format!("\"here\":\"{}/{at}\"", Place::Current as i32)), "{page}");
    }
    assert!(app.draft.is_none(), "the goggles have none");
    // another one's number, or none: the page where it begins
    let page = open(w, &mut app, Place::Current, 0);
    assert!(page.contains("\"title\":\"Add drone\""), "{page}");
}

/// The same plus from a browser: the name that was on its page is saved, whatever is heard by then
pub(super) fn added_by_its_own_name(w: &World) {
    let (mut app, _lock) = w.analog();
    app.go(Place::Home, 0);
    app.search.put_away();
    app.now += 5000;
    with_remote(&mut app, "on");
    later(&mut app, 400);
    drones::drone_says(w, &mut app, b"<i>Kestrel</i>", 3000);
    let was = app.fleet.crafts.len();
    let plus = open(w, &mut app, Place::New, 0);
    assert!(plus.contains("<i>Kestrel</i>, Analog, R5"), "{plus}");
    let refused = press(w, &mut app, "change", &plus, "Current drone");
    assert!(!refused.contains("\"title\":\"Current drone\""), "{refused}");
    let page = press(w, &mut app, "sure", &plus, "Current drone");
    assert!(page.contains("\"value\":\"<i>Kestrel</i>\"") && app.draft.is_none(), "{page}");
    drones::drone_says(w, &mut app, b"Merlin", 2000);
    press(w, &mut app, "change", &page, "Save");
    assert_eq!(app.fleet.crafts.len(), was, "without a login");
    press(w, &mut app, "sure", &page, "Save");
    let c = app.fleet.crafts.last().unwrap();
    assert_eq!((app.fleet.crafts.len(), &*c.name, c.own_name.unwrap().to_string()), (was + 1, "<i>Kestrel</i>", "<i>Kestrel</i>".into()));
}

fn a_recording(w: &World, app: &mut App) {
    let file = w.0.join("DCIM/100MEDIA/DJI_0888.MOV");
    fs::copy(w.0.join("DCIM/100MEDIA/DJI_0101.MOV"), &file).unwrap();
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    File::options().write(true).open(&file).unwrap().set_modified(long_ago).unwrap();
    ask(w, app, "change\nclips");
    let i = app.recordings.clips.list.iter().position(|c| c.name.ends_with("DJI_0888.MOV")).unwrap();
    let page = open(w, app, Place::Clip, i);
    assert!(said(&press(w, app, "sure", &page, "Favourite")).starts_with("Favourite") && app.place == Place::Home);
    // the goggles are asked about another one meanwhile: that one stays, and so does their question
    let other = usize::from(i == 0);
    let kept = app.recordings.clips.list[other].clone();
    app.enter(Place::ClipDelete, other);
    let sure = open(w, app, Place::ClipDelete, i);
    let back = press(w, app, "sure", &sure, "Cancel");
    assert!(at(&back).starts_with(&format!("{}\n{i}", Place::Clip as i32)) && file.exists(), "{back}");
    let gone = press(w, app, "sure", &sure, "Delete");
    assert_eq!(gone, "{\"leave\":\"/\",\"said\":\"Recording deleted\"}");
    let on_it = app.recordings.clips.list.get(app.at);
    assert!(app.place == Place::ClipDelete && on_it == Some(&kept) && app.recordings.open.as_ref() == Some(&kept));
    assert!(w.0.join("DCIM").join(&kept.name).exists());
    app.go(Place::Home, 0);
    assert!(!file.exists() && app.recordings.clips.list.iter().all(|c| !c.name.ends_with("DJI_0888.MOV")));
}

fn who_may_not(w: &World, app: &mut App) {
    let page = open(w, app, Place::Power, 0);
    let place = app.place;
    // the wearer presses at the same time
    app.wearer_presses();
    assert_eq!(said(&press(w, app, "sure", &page, "Restart")), "Goggles in use");
    app.now += 5000;
    assert_eq!(said(&press(w, app, "read", &page, "Restart")), "Not now");
    assert_eq!(said(&press(w, app, "change\nguest", &page, "Restart")), "Log in to change");
    // the switch is for guests on the page "Screen"
    with_remote(app, "off");
    let backpack = ask(w, app, &format!("sure\npage\n{}\n1", Place::Service as i32));
    assert!(!said(&press(w, app, "sure", &backpack, "Auto-start")).contains("off") && !backpack.contains("\"off\""), "{backpack}");
    with_remote(app, "on");
    // the password wants the one before
    app.core.now.login = Some(home_pages::services::Login { user: "mia".into(), has_password: true });
    let device = open(w, app, Place::System, 0);
    let give = |may: &str| format!("{may}\ntype\n{}\n{}\nmade up 1", at(&device), row(&device, "Password"));
    for (may, why) in [("change", "Log in to change"), ("sure", "Password required")] {
        assert_eq!(said(&ask(w, app, &give(may))), why, "{may}");
    }
    assert!(!said(&ask(w, app, &give("proven"))).contains("required"));
    assert_eq!(app.place, place);
    // what needs the goggles' own screen opens there
    let tile = open(w, app, Place::Tile, home_pages::tile::number(Source::Analog));
    let list = press(w, app, "sure", &tile, "Channels");
    assert_eq!((said(&list), app.place), ("Not now: another app on screen", place), "{list}");
    for air in FLIES {
        w.air(air);
        // who is logged in is asked, and then it is done
        let sure = press(w, app, "sure", &page, "Restart");
        assert!(at(&sure).starts_with(&format!("{}\n", Place::Sure as i32)), "{air:?}: {sure}");
        let yes = if sure.contains("All disarmed. Restart") { "All disarmed. Restart" } else { "Restart" };
        assert_eq!(said(&press(w, app, "sure", &sure, yes)), "Restart failed", "{air:?}: nobody restarts the made-up goggles");
        for (who, label) in [("read", "Restart"), ("beside", "Power off"), ("beside kept", "Restart"), ("beside kept", "Power off")] {
            let refused = press(w, app, &format!("{who}\nguest"), &page, label);
            assert!(
                ["Not now", "Log in to change", "Password required"].iter().any(|why| said(&refused).starts_with(why))
                    && at(&refused).starts_with(&format!("{}\n", Place::Power as i32)),
                "{air:?}: {refused}"
            );
        }
        // with the password it is asked as somebody known is
        let sure = press(w, app, "beside proven\nguest", &page, "Restart");
        assert!(at(&sure).starts_with(&format!("{}\n", Place::Sure as i32)), "{air:?}: {sure}");
    }
}

/// A scan has to be seen: it opens there, and the browser stays on its page
pub(super) fn on_the_goggles(w: &World) {
    let mut app = super::remote::shown(w, Air::Nothing);
    app.now += 5000;
    with_remote(&mut app, "on");
    let tile = open(w, &mut app, Place::Tile, home_pages::tile::number(Source::Analog));
    let list = press(w, &mut app, "sure", &tile, "Channels");
    assert_eq!((said(&list), at(&list) == at(&tile)), ("Opened on goggles", true), "{list}");
    assert_ne!(app.place, Place::Home);
}

/// Others see the goggles' picture
pub(super) fn a_password_is_typed_hidden(w: &World) {
    let mut app = w.calm(Air::Nothing);
    with_remote(&mut app, "on");
    app.enter(Place::Service, 2);
    for (key, is_hidden) in [("psk_2", true), ("ssid_2", false)] {
        app.grant(Wish::Type { title: "Made up".into(), text: String::new(), key: key.into(), most: 63, typed: Typed::Service });
        assert_eq!((app.typing.secret, app.typing.least), (is_hidden, 0));
        app.now += 5000;
        app.secret_step();
        app.now += 5000;
        app.secret_step();
        assert!(w.0.join("run/home/secret").exists(), "{key}: any text of a service, see typed_text_is_hidden");
        app.leave();
    }
    app.now += 5000;
    app.draw();
    assert!(!w.0.join("run/home/secret").exists());
}
