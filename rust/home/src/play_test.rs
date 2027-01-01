use super::*;
use crate::channels::Source;
use crate::testing::Folder;
use std::fs;

fn good(_: usize) -> Movie {
    Movie { state: State::Good, ms: 60_000, ..Movie::default() }
}

fn clips() -> Vec<Clip> {
    ["a.MOV", "b.MOV", "c.MOV"].map(|n| Clip { name: n.into(), when: 0, bytes: 1, parts: 0 }).into()
}

fn stands(why: Ground) -> Stands {
    Stands { why, losses: Some(1) }
}

fn around(clips: &[Clip]) -> Around<'_> {
    Around {
        now: 0,
        place: Place::Clips,
        sel: 1,
        clips,
        folder: Path::new("/nowhere"),
        movie: &good,
        ground: &|| stands(Ground::Free),
        taken: &|| false,
        camera: false,
        records: &|| false,
        dji: String::new(),
        receives: false,
        off: true,
        quiet: false,
        armed: false,
        drone_armed: false,
        craft: Craft::default(),
        making: false,
    }
}

fn analog() -> Craft {
    Craft { source: Source::Analog, channel: "R5".into(), ..Craft::default() }
}

/// One that says nothing until it is told something
fn with_player(name: &str) -> (Folder, Play) {
    let d = Folder::new(name);
    let program = d.program("player", "#!/bin/sh\nread -r x\n");
    (d, Play { program, ..Play::default() })
}

const TO_PLAY: Wish = Wish::Go(Place::Play, 0);
const TO_ASK: Wish = Wish::Go(Place::PlayAsk, 0);
const HOME: Wish = Wish::Go(Place::Clips, 1);
const HOME_2: Wish = Wish::Go(Place::Clips, 2);

#[test]
fn why_not() {
    let list = clips();
    let mut p = Play::default();
    let mut said = |a: &Around, i| match &p.play(a, i, false)[..] {
        [Wish::Say(why)] => why.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(said(&around(&list), 3), "No recordings");
    assert_eq!(said(&Around { making: true, ..around(&list) }, 0), "Export running. Wait or cancel");
    assert_eq!(said(&Around { taken: &|| true, ..around(&list) }, 0), "Screen in use by another program");
    assert_eq!(said(&Around { ground: &|| stands(Ground::Linked), dji: "Neo".into(), ..around(&list) }, 0), "Not available: Neo active");
    let runs = |drone_armed, armed| Around { receives: true, drone_armed, armed, craft: Craft { name: "Merlin".into(), ..Craft::default() }, ..around(&list) };
    for drone_armed in [false, true] {
        assert_eq!(said(&runs(drone_armed, true), 0), "Not available: drone armed");
        assert_eq!(said(&Around { records: &|| true, ..runs(drone_armed, false) }, 0), "Stop recording first");
        assert_eq!(said(&Around { quiet: true, ..runs(drone_armed, false) }, 0), "Merlin is starting. Try again");
    }
    let broken = |_| Movie { state: State::Broken, ..Movie::default() };
    assert_eq!(said(&Around { movie: &broken, ..around(&list) }, 0), "Incomplete or not a video");
    let lossless = [Clip { parts: 1, ..list[0].clone() }];
    assert_eq!(said(&around(&lossless), 0), "Not supported");
}

/// Started so often
fn starts(d: &Folder) -> usize {
    fs::read_to_string(d.path("starts")).map_or(0, |all| all.lines().count())
}

/// Ticks at this moment until it is so
fn comes(p: &mut Play, a: &Around, what: &str, done: impl Fn(&Play) -> bool) {
    let began = std::time::Instant::now();
    while !done(p) {
        assert!(began.elapsed().as_secs() < 10, "{what}: {p:?}");
        assert_eq!(p.tick(a).1, [], "{what}");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// One that says so each time it starts, and this
fn that_says(name: &str, says: &str) -> (Folder, Play) {
    let (d, p) = with_player(name);
    // as `with_player` has it: by another process
    let text = format!("#!/bin/sh\necho x >>'{}'\n{says}\nread -r x\n", d.path("starts").display());
    let made = std::process::Command::new("sh").args(["-c", r#"printf %s "$1" >"$0""#]).arg(d.path("player")).arg(text).status();
    assert!(made.unwrap().success());
    (d, p)
}

#[test]
fn the_front_camera_goes_first() {
    let (d, mut p) = that_says("play-camera", "echo at 5 go");
    let list = clips();
    // its own lease may be there, too, for a moment
    let open = Around { camera: true, taken: &|| true, ..around(&list) };
    assert_eq!(p.play(&open, 0, false), [TO_PLAY]);
    let on = |now, camera| Around { place: Place::Play, now, camera, ..around(&list) };
    for now in [100, 1200, CLOSES_MS - 1] {
        assert_eq!(p.tick(&on(now, true)).1, []);
        assert_eq!((p.player.is, starts(&d)), (Is::Opens, 0), "{now}");
    }
    comes(&mut p, &on(CLOSES_MS - 1, false), "it is gone", |p| p.player.is == Is::Goes);
    assert_eq!(starts(&d), 1);
    p.player.close();
    // it stays: tried all the same, and the player says why not
    p.play(&open, 0, false);
    comes(&mut p, &on(CLOSES_MS, true), "it stays", |p| p.player.is == Is::Goes);
    assert_eq!(starts(&d), 2);
    p.player.close();
    // another program came meanwhile
    p.play(&open, 0, false);
    p.tick(&Around { taken: &|| true, ..on(CLOSES_MS, false) });
    assert_eq!((p.player.is, &*p.player.why, starts(&d)), (Is::Failed, TAKEN, 2));
    // both stay: said once, and not tried for ever
    p.play(&open, 0, false);
    p.tick(&Around { taken: &|| true, ..on(CLOSES_MS, true) });
    assert_eq!((p.player.is, &*p.player.why, starts(&d)), (Is::Failed, "Front camera on", 2));
}

#[test]
fn a_screen_that_is_not_free_is_tried_again() {
    let list = clips();
    for (says, times) in [("why Front camera on", 2), ("why The screen does not answer", 2), ("why The decoder is in use", 1)] {
        let (d, mut p) = that_says("play-again", &format!("echo {says}; exit 1"));
        assert_eq!(p.play(&around(&list), 0, false), [TO_PLAY]);
        comes(&mut p, &Around { place: Place::Play, ..around(&list) }, says, |p| p.player.is == Is::Failed);
        assert_eq!((format!("why {}", p.player.why).as_str(), starts(&d)), (says, times));
    }
}

#[test]
fn a_receiver_is_stopped_first() {
    let (_d, mut p) = with_player("play-stop");
    let list = clips();
    let runs = Around { receives: true, off: false, craft: analog(), ..around(&list) };
    assert_eq!(p.play(&runs, 0, false), [TO_ASK]);
    let asked = Around { place: Place::PlayAsk, ..runs };
    let mut sel = 0;
    assert_eq!(p.key_ask(&asked, &mut sel, Key::Ok), [HOME]); // Cancel is in focus
    assert_eq!((p.key_ask(&asked, &mut sel, Key::Right), sel), (vec![], 1));
    let came = Around { drone_armed: true, ..asked };
    assert_eq!((p.key_ask(&came, &mut sel, Key::Ok), sel), (vec![], 0)); // asked again: it says "Drone armed" now
    sel = 1;
    let armed = Around { armed: true, ..came };
    assert_eq!(p.key_ask(&armed, &mut sel, Key::Ok), [HOME, Wish::Say("Not available: drone armed".into())]);
    let asked = Around { armed: false, ..armed };
    assert_eq!((p.key_ask(&asked, &mut sel, Key::Ok), sel), (vec![Wish::StopToPlay(Place::Clips, 1)], 0));
    assert_eq!(p.tick(&asked).1, []);
    let late = Around { now: STOPS_MS, ..asked };
    assert_eq!(p.tick(&late).1, [HOME, Wish::Say("Playback failed: receiver not stopped".into())]);
    assert_eq!(p.tick(&Around { receives: false, off: true, ..late }).1, [TO_PLAY]);
    p.player.close();
}

#[test]
fn back_leads_to_what_was_stopped() {
    let (_d, mut p) = with_player("play-back");
    let list = clips();
    let bar = Around { place: Place::Bar, receives: true, off: false, drone_armed: true, craft: analog(), ..around(&list) };
    for (i, replay) in [(0, true), (1, false)] {
        assert_eq!(p.play(&bar, i, replay), [TO_ASK]);
        assert_eq!(p.leave(), Wish::Go(Place::Live, 1)); // it still runs
        let asked = Around { place: Place::PlayAsk, ..around(&list) };
        let runs = Around { receives: true, off: false, drone_armed: true, craft: analog(), ..asked };
        assert_eq!(p.key_ask(&runs, &mut 1, Key::Ok), [Wish::StopToPlay(Place::Live, 1)]);
        assert_eq!(p.tick(&Around { receives: false, off: true, ..runs }).1, [TO_PLAY]);
        assert_eq!(p.key(&Around { place: Place::Play, ..around(&list) }, Key::Back), [Wish::HomeAt(analog())]);
    }
    assert_eq!(p.play(&around(&list), 0, true), [TO_PLAY]);
    assert_eq!(p.leave(), HOME); // nothing was stopped for this one
    p.player.close();
}

/// Its radio and its picture come back a little later than it ends
#[test]
fn it_ended_while_the_question_stood() {
    let (_d, mut p) = with_player("play-ended");
    let list = clips();
    let bar = Around { place: Place::Bar, receives: true, off: false, craft: analog(), ..around(&list) };
    assert_eq!(p.play(&bar, 0, false), [TO_ASK]);
    let ends = Around { place: Place::PlayAsk, receives: false, ..bar };
    assert_eq!(p.key_ask(&ends, &mut 1, Key::Ok), []); // nothing is left to be stopped
    assert_eq!(p.tick(&ends).1, []);
    assert_eq!(p.tick(&Around { off: true, ..ends }).1, [TO_PLAY]);
    assert_eq!(p.key(&Around { place: Place::Play, ..around(&list) }, Key::Back), [Wish::HomeAt(analog())]);
    p.player.close();
}

#[test]
fn what_the_question_says() {
    assert_eq!([true, false].map(stop_text), ["Drone armed", ""]);
}

/// Armed while the question stands: it says so, with Cancel in focus again. Disarmed: it says nothing any more
#[test]
fn the_question_follows_the_drone() {
    let (_d, mut p) = with_player("play-armed");
    let list = clips();
    let runs = |drone_armed| Around { receives: true, off: false, drone_armed, craft: analog(), ..around(&list) };
    let asked = |drone_armed| Around { place: Place::PlayAsk, ..runs(drone_armed) };
    for armed in [false, true] {
        assert_eq!((p.play(&runs(armed), 0, false), p.told), (vec![TO_ASK], armed));
        assert_eq!(p.tick(&asked(armed)), (false, vec![]));
        assert_eq!(p.key_ask(&asked(armed), &mut 1, Key::Ok), [Wish::StopToPlay(Place::Clips, 1)]);
    }
    assert_eq!(p.play(&runs(false), 0, false), [TO_ASK]);
    assert_eq!((p.tick(&asked(true)), p.told), ((true, vec![TO_ASK]), true));
    assert_eq!((p.tick(&asked(false)), p.told), ((true, vec![]), false));
    assert_eq!(p.tick(&asked(false)), (false, vec![]));
}

/// Nobody is asked to say that nothing flies
#[test]
fn no_question_about_flying() {
    for (name, text) in [("play.rs", include_str!("play.rs"))] {
        let code = text.lines().filter(|l| !l.trim_start().starts_with("//"));
        assert_eq!(code.filter(|l| l.to_lowercase().contains("flying")).collect::<Vec<_>>(), [""; 0], "{name}");
    }
}

/// Perhaps it was only switched off
#[test]
fn a_lost_aircraft_is_asked_about() {
    let (_d, mut p) = with_player("play-lost");
    let list = clips();
    let lost = |losses| Stands { why: Ground::Lost, losses: Some(losses) };
    let (first, second) = (|| lost(1), || lost(2));
    let at = |place, ground| Around { place, ground, ..around(&list) };
    let (a, asked) = (at(Place::Clips, &first), at(Place::PlayAsk, &first));
    assert_eq!((p.play(&a, 0, false), p.ask), (vec![TO_ASK], Ask::Lost));
    assert_eq!(p.key_ask(&asked, &mut 1, Key::Ok), [Wish::Disarmed(lost(1)), Wish::PlayOn]);
    // another one was lost meanwhile: the same question again
    assert_eq!((p.ground_first(&at(Place::PlayAsk, &second)), p.asked), (vec![TO_ASK], lost(2)));
    assert_eq!(p.ground_first(&at(Place::PlayAsk, &|| stands(Ground::Free))), [TO_PLAY]);
    // and one that is lost while it plays ends it
    assert_eq!(p.tick(&at(Place::Play, &first)).1, [HOME, Wish::Say("Not available: DJI drone lost while armed".into())]);
    assert_eq!((p.ask_make(&a, 1), p.ask), (vec![TO_ASK], Ask::MakeLost));
    assert_eq!(p.key_ask(&asked, &mut 1, Key::Ok), [Wish::Disarmed(lost(1)), HOME, Wish::Make]);
    p.player.close();
}

#[test]
fn nobody_knows_of_the_aircraft() {
    let (_d, mut p) = with_player("play-unknown");
    let list = clips();
    let unknown = Around { ground: &|| stands(Ground::Unknown), ..around(&list) };
    assert_eq!(p.play(&unknown, 0, true), [TO_ASK]);
    let asked = Around { place: Place::PlayAsk, ..unknown };
    assert_eq!(p.key_ask(&asked, &mut 1, Key::Ok), [Wish::Disarmed(stands(Ground::Unknown)), TO_PLAY], "the answer is kept");
    assert_eq!(p.player.at, 60_000);
    let plays = |now, ground| Around { now, place: Place::Play, ground, ..around(&list) };
    assert_eq!(p.tick(&plays(1, &|| stands(Ground::Unknown))).1, []); // answered
    assert_eq!(p.tick(&plays(2, &|| stands(Ground::Free))).1, []); // and forgotten, once it is known
    assert_eq!(p.tick(&plays(3, &|| stands(Ground::Unknown))).1, []);
    assert_eq!(p.tick(&plays(3 + UNKNOWN_MS, &|| stands(Ground::Unknown))).1, [TO_ASK]);
    assert_eq!((p.ask, p.again), (Ask::Unknown, Some(60_000)));
    assert!(matches!(&p.tick(&plays(9, &|| stands(Ground::Linked))).1[..], [Wish::Go(Place::Clips, 1), Wish::Say(_)]));
    p.player.close();
}

#[test]
fn the_joystick() {
    let (_d, mut p) = with_player("play-keys");
    let list = clips();
    let mut a = around(&list);
    assert_eq!(p.play(&a, 1, false), [TO_PLAY]);
    a.place = Place::Play;
    p.player.is = Is::Goes;
    for (n, at, note) in [(0, 10_000, "10 s forward"), (1, 20_000, "10 s forward"), (2, 30_000, "10 s forward"), (3, 60_000, "30 s forward")] {
        p.repeats = n;
        assert_eq!((p.key(&a, Key::Right), p.player.at, &*p.note), (vec![], at, note));
    }
    p.repeats = 0;
    assert_eq!((p.key(&a, Key::Left), p.player.at, &*p.note), (vec![], 50_000, "10 s back"));
    assert_eq!((p.key(&a, Key::Ok), p.player.is), (vec![], Is::Paused));
    assert_eq!(p.key(&a, Key::Up), [TO_PLAY]);
    assert_eq!((p.key(&a, Key::Up), &*p.note), (vec![], "Newest recording"));
    assert_eq!(p.key(&a, Key::Back), [Wish::Go(Place::Clips, 0)]); // in the list on the one that played
    p.from.0 = Place::Clip;
    assert_eq!(p.key(&a, Key::Down), [Wish::About(1), TO_PLAY]);
    p.player.close();
}

/// A newer file came while it was asked: its place in the list is another one's now
#[test]
fn it_stays_the_same_recording() {
    let (d, mut p) = with_player("play-same");
    d.program("player", "#!/bin/sh\necho \"$1\" >\"$0.told\"; read -r x\n");
    let mut list = clips();
    assert_eq!(p.play(&Around { ground: &|| stands(Ground::Unknown), ..around(&list) }, 1, false), [TO_ASK]);
    list.insert(0, Clip { name: "newer.MOV".into(), ..Clip::default() });
    p.find_again(&list);
    assert_eq!((p.clip, p.from), (2, (Place::Clips, 2)));
    let asked = Around { place: Place::PlayAsk, ground: &|| stands(Ground::Unknown), ..around(&list) };
    assert_eq!(p.key_ask(&asked, &mut 1, Key::Ok), [Wish::Disarmed(stands(Ground::Unknown)), TO_PLAY]);
    let told = (0..200).find_map(|_| {
        std::thread::sleep(std::time::Duration::from_millis(10));
        fs::read_to_string(d.path("player.told")).ok().filter(|t| t.ends_with('\n'))
    });
    assert!(told.as_deref().is_some_and(|t| t.trim().ends_with("b.MOV")), "{told:?}");
    p.player.close();
    // the card is gone, and is there again
    p.find_again(&[]);
    assert_eq!(p.begin(&Around { clips: &[], ..asked }), [HOME_2, Wish::Say("Not on the SD card".into())]);
    p.find_again(&list);
    assert_eq!(p.clip, 2);
}

#[test]
fn the_joystick_of_a_replay() {
    let (d, mut p) = with_player("play-jog");
    d.program("player", "#!/bin/sh\necho \"$2 $3\" >\"$0.told\"; while read -r w; do echo \"$w\" >>\"$0.told\"; done\n");
    let list = clips();
    let runs = Around { receives: true, records: &|| true, ..around(&list) };
    assert_eq!(p.play(&runs, 0, true), [Wish::Say("Stop recording first".into())]);
    assert_eq!(p.play(&runs, 1, false), [Wish::Say("Stop recording first".into())]); // it would end with the receiver
    let mut a = around(&list);
    assert_eq!(p.play(&a, 0, true), [TO_PLAY]);
    a.place = Place::Play;
    p.key(&a, Key::Left); // it only opens
    p.player.is = Is::Goes;
    for (key, is) in [
        (Key::Left, Is::Goes),
        (Key::Up, Is::Goes),
        (Key::Right, Is::Goes),
        (Key::Right, Is::Paused),
        (Key::Right, Is::Goes),
        (Key::Ok, Is::Paused),
        (Key::Ok, Is::Goes),
    ] {
        assert_eq!((p.key(&a, key), p.player.is), (vec![], is));
    }
    assert_eq!(p.clip, 0);
    assert_eq!(p.key(&a, Key::Back), [HOME]);
    let told = "60000 -25\nspeed -50\ngo\nspeed -25\ngo\npause\nspeed 25\ngo\npause\nspeed 25\ngo\n";
    d.comes_to_read("player.told", told);
    p.player.close();
    assert_eq!(fs::read_to_string(d.path("player.told")).unwrap(), told); // and nothing after it
}

#[test]
fn a_program_that_knows_no_replay() {
    let (d, mut p) = with_player("play-old");
    d.program("player", "#!/bin/sh\n[ $# = 2 ] && echo \"at $2 go\" && read -r x\n");
    let list = clips();
    let mut a = around(&list);
    assert_eq!(p.play(&a, 0, true), [TO_PLAY]);
    a.place = Place::Play;
    let began = std::time::Instant::now();
    while p.player.is != Is::Goes {
        assert!(began.elapsed().as_secs() < 10 && p.player.is != Is::Failed, "{p:?}");
        p.tick(&a);
    }
    assert_eq!((p.player.at, p.jog, &*p.note), (45_000, None, "Forward only"));
    p.player.close();
}

#[test]
fn the_bar_goes_by_itself() {
    let (_d, mut p) = with_player("play-bar");
    let list = clips();
    let mut a = around(&list);
    p.play(&a, 1, false);
    a.place = Place::Play;
    (p.player.is, p.drawn, a.now) = (Is::Goes, true, SHOWN_MS - 1);
    assert_eq!(p.tick(&a), (false, vec![]));
    a.now = SHOWN_MS;
    assert_eq!(p.tick(&a), (true, vec![]));
    p.player.close();
}

#[test]
fn before_a_video_is_made() {
    let list = clips();
    let (mut p, a) = (Play::default(), Around { place: Place::Clip, sel: 2, ..around(&list) });
    assert_eq!(p.ask_make(&a, 1), [TO_ASK]);
    assert_eq!(p.key_ask(&a, &mut 1, Key::Ok), [Wish::Go(Place::Clip, 2), Wish::Make]);
    let unknown = Around { ground: &|| stands(Ground::Unknown), ..a };
    assert_eq!(p.ask_make(&unknown, 1), [TO_ASK]);
    assert_eq!(p.key_ask(&unknown, &mut 1, Key::Ok), [Wish::Disarmed(stands(Ground::Unknown)), Wish::Go(Place::Clip, 2), Wish::Make]);
}
