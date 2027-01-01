//! A DJI drone that was lost, as one that is switched off beside the goggles: the front camera has to come
//! back by itself, unless the drone was surely armed when it was lost. Then the page says so, and asks.

use home_pages::behind::ROOM;

use super::*;

const WHY: &str = "DJI drone lost while armed. OK: answer";
const UNSURE: &str = "DJI link unknown. OK: answer";
const ANSWERED: &str = "run/radio/answered";

fn camera(app: &mut App, value: &str) {
    let home = app.parts.place(home_pages::parts::HOME).unwrap();
    let fields = &mut app.parts.list[home].fields;
    fields.retain(|f| f.key != ROOM);
    fields.push(Field { key: ROOM.into(), value: value.into(), ..Field::default() });
}

/// As Home's icon does it
fn press(app: &mut App) {
    let home = app.parts.place(home_pages::parts::HOME).unwrap();
    let next = if app.wants_room() { "off" } else { "on" };
    app.grant(Wish::Set(home, vec![(ROOM.into(), next.into())]));
}

fn on_home(w: &World, air: Air) -> App {
    let mut app = w.calm(air);
    camera(&mut app, "on");
    app.places.hides = true;
    app.screen = Screen::unseen(c"home");
    app.go(Place::Home, 0);
    app.now += 100;
    app.tick();
    app.room_step();
    app
}

#[test]
fn only_one_that_was_armed_keeps_the_front_camera_closed() {
    let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let w = World::new();
    std::env::set_var("TG_ROOT", &w.0);
    std::env::set_var("TG_UI_FONTS", Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
    fs::create_dir_all(w.0.join("run/display")).unwrap();
    comes_back(&w);
    asks_on_home(&w);
    linked_again(&w);
    one_more_is_lost(&w);
    asks_for_a_photo(&w);
    who_takes_the_radio_asks(&w);
    no_answer(&w);
    no_word_at_all(&w);
    from_the_web_page(&w);
    a_section_out_of_the_panel(&w);
}

fn comes_back(w: &World) {
    let mut app = on_home(w, Air::Gone);
    assert!(app.room_comes(true), "nobody knows whether it was armed: it opens");
    assert_ne!(app.with_home(|h| h.room_why.clone()), WHY);
    assert!(!app.asks_for_camera() && app.place == Place::Home);
    app.take_photo();
    assert!(app.notice != "Not available: DJI drone on" && app.place != Place::Ground, "{}", app.notice);
}

fn asks_on_home(w: &World) {
    let mut app = on_home(w, Air::Lost);
    assert!(!app.room_comes(true));
    assert_eq!((app.with_home(|h| h.room_why.clone()), &*app.notice), (WHY.into(), ""));
    let was = w.want();
    press(&mut app);
    assert!(app.place == Place::Ground && app.wants_room(), "the press asks, and switches nothing off");
    app.key(Key::Ok);
    assert!(app.place == Place::Home && !w.0.join(ANSWERED).exists(), "Cancel is in focus");
    press(&mut app);
    app.key(Key::Right);
    app.key(Key::Ok);
    app.now += 100;
    app.tick();
    app.room_step();
    assert_eq!((app.place, w.want()), (Place::Home, was), "no receiver is started");
    assert!(fs::read_to_string(w.0.join(ANSWERED)).unwrap().contains("lost=1\n"));
    assert!(app.room_comes(true) && app.with_home(|h| h.room_why.clone()) != WHY);
    w.away(ANSWERED);
}

/// The link is back while the question stands: there is nothing to be said about it, and DJI's picture is not covered
fn linked_again(w: &World) {
    let mut app = on_home(w, Air::Lost);
    press(&mut app);
    w.air(Air::StateUnknown);
    app.key(Key::Right);
    app.key(Key::Ok);
    app.tick();
    app.room_step();
    assert!(!w.0.join(ANSWERED).exists() && !app.room_comes(true));
}

/// The answer is good for the loss that was asked about
fn one_more_is_lost(w: &World) {
    let mut app = on_home(w, Air::Lost);
    press(&mut app);
    let dji = fs::read_to_string(w.0.join("run/radio/dji")).unwrap();
    w.put("run/radio/dji", &dji.replace("lost=1\naloft=1\n", "lost=2\naloft=2\nlosses=2\n"));
    app.key(Key::Right);
    app.key(Key::Ok);
    assert!(app.place == Place::Ground && !w.0.join(ANSWERED).exists(), "asked again");
}

fn asks_for_a_photo(w: &World) {
    let mut app = on_home(w, Air::Lost);
    app.go(Place::Picture, 0);
    app.take_photo();
    assert_eq!(app.place, Place::Ground);
    app.draw();
    app.key(Key::Back);
    assert_eq!(app.place, Place::Picture);
}

fn who_takes_the_radio_asks(w: &World) {
    let mut app = on_home(w, Air::Gone);
    let was = w.want();
    let analog = app.stands();
    assert_eq!(analog.why, home_pages::home::Ground::Lost);
    assert_eq!(app.ground_now(), home_pages::home::Ground::Free);
    assert_eq!(w.want(), was);
}

/// DJI's screen program gives no answer: its last sure word counts
fn no_answer(w: &World) {
    w.away(ANSWERED);
    // linked, and then no answer
    let mut app = on_home(w, Air::Silent);
    assert_eq!((app.with_home(|h| h.room_why.clone()), &*app.notice), (UNSURE.into(), ""));
    assert!(!app.room_comes(true) && app.why_no_setting().is_some());
    press(&mut app);
    assert!(app.place == Place::Ground && app.wants_room(), "a question, not a block");
    app.draw();
    app.key(Key::Ok);
    assert!(app.place == Place::Home && !w.0.join(ANSWERED).exists(), "Cancel is in focus");
    press(&mut app);
    app.key(Key::Right);
    app.key(Key::Ok);
    app.now += 100;
    app.tick();
    app.room_step();
    assert!(app.place == Place::Home && app.room_comes(true) && app.with_home(|h| h.room_why.clone()) != UNSURE);
    assert!(fs::read_to_string(w.0.join(ANSWERED)).unwrap().contains("lost=1\n"));
    w.away(ANSWERED);
    // the same with a word that is only old
    w.air(Air::StateUnknown);
    let dji = fs::read_to_string(w.0.join("run/radio/dji")).unwrap();
    let old = tg::since_power_on() - 60_000;
    let said = dji.lines().map(|l| if l.starts_with("at=") { format!("at={old}\n") } else { format!("{l}\n") }).collect::<String>();
    let mut app = on_home(w, Air::Nothing);
    w.put("run/radio/dji", &said);
    app.now += 2000;
    app.tick();
    app.take_photo();
    assert_eq!(app.place, Place::Ground);
    app.key(Key::Right);
    app.key(Key::Ok);
    assert!(fs::read_to_string(w.0.join(ANSWERED)).unwrap().contains(&format!("unsure={old}\n")));
    assert!(!app.asks_for_camera());
    // it answers again, linked: DJI's picture is not covered
    w.air(Air::StateUnknown);
    app.now += 2000;
    app.tick();
    assert!(!app.asks_for_camera() && app.ground_now() == home_pages::home::Ground::Linked);
    w.away(ANSWERED);
}

/// Our part in DJI's screen program does not run: there is no file. One question per power-on
fn no_word_at_all(w: &World) {
    w.away(ANSWERED);
    let mut app = on_home(w, Air::NobodyKnows);
    assert_eq!(app.with_home(|h| h.room_why.clone()), UNSURE);
    assert!(!app.room_comes(true) && !app.no_settings());
    press(&mut app);
    assert!(app.place == Place::Ground && app.wants_room(), "a question, not a block");
    app.key(Key::Ok);
    assert!(app.place == Place::Home && !w.0.join(ANSWERED).exists(), "Cancel is in focus");
    press(&mut app);
    app.key(Key::Right);
    app.key(Key::Ok);
    assert!(fs::read_to_string(w.0.join(ANSWERED)).unwrap().contains("unsure=0\n"));
    app.now += 100;
    app.tick();
    app.room_step();
    assert!(app.place == Place::Home && app.room_comes(true) && !app.asks_for_camera() && !app.no_settings());
    // Home starts again, and it is not asked again
    let mut app = on_home(w, Air::NobodyKnows);
    assert!(!app.asks_for_camera());
    // it is no answer to one that is linked since, or was
    w.air(Air::Silent);
    app.now += 2000;
    app.tick();
    assert!(app.asks_for_camera() && app.place == Place::Ground);
    w.away(ANSWERED);
}

/// Logged in, or on the cable: no setting is refused, before the answer or after it. What needs the front camera asks the same question
fn from_the_web_page(w: &World) {
    for air in [Air::Silent, Air::NobodyKnows] {
        w.away(ANSWERED);
        let mut app = on_home(w, air);
        let part = app.parts.place(home_pages::parts::HOME).unwrap();
        let set = || vec![Wish::Set(part, vec![("darkness".into(), "40".into())])];
        assert_eq!(app.web_guard(Place::Group, 0, &set(), ""), Ok(()), "{air:?}: not asked yet");
        app.web.is_guest = true;
        let guest = app.web_guard(Place::Group, 0, &set(), "");
        app.web.is_guest = false;
        let photo = app.web_grant(Place::Picture, 0, vec![Wish::TakePhoto], "");
        assert!(app.place == Place::Ground && photo == Err("Opened on goggles".into()), "{air:?}: {photo:?}, on {:?}", app.place);
        app.key(Key::Right);
        app.key(Key::Ok);
        assert_eq!(app.web_guard(Place::Group, 0, &set(), ""), Ok(()), "{air:?}: answered");
        app.web.is_guest = true;
        assert_eq!(app.web_guard(Place::Group, 0, &set(), ""), guest, "{air:?}: the answer is not a guest's");
        app.web.is_guest = false;
    }
    w.away(ANSWERED);
}

/// OK in our left panel over DJI's picture, on a row that waits only for the user's word
fn a_section_out_of_the_panel(w: &World) {
    let section = || Wish::Section(Place::Receivers, 0);
    let chosen = |air| {
        w.away(ANSWERED);
        let mut app = w.calm(air);
        app.act(|r, _, t, _| r.show_hidden(t));
        app.after_dji_panel(section());
        app
    };
    for air in [Air::Silent, Air::NobodyKnows] {
        let mut app = chosen(air);
        assert_eq!((app.place, app.sel), (Place::Ground, 0), "{air:?}: Cancel is in focus");
        app.key(Key::Right);
        app.key(Key::Ok);
        assert_eq!((app.place, app.is_section()), (Place::Receivers, true), "{air:?}");
        app.after_dji_panel(section());
        assert_eq!(app.place, Place::Receivers, "{air:?}: asked twice");
        let mut app = chosen(air);
        app.key(Key::Ok);
        assert!(app.quit && !w.0.join(ANSWERED).exists(), "{air:?}: Cancel does not lead to the picture");
    }
    let mut app = chosen(Air::Nothing);
    assert_eq!(app.place, Place::Receivers);
    app.key(Key::Back);
    app.key(Key::Back);
    assert!(app.quit);
    for air in [Air::Armed, Air::ArmedUnknown, Air::StateUnknown, Air::Lost] {
        assert_eq!(chosen(air).place, Place::Live, "{air:?}: it came after the panel had looked");
    }
    w.away(ANSWERED);
}
