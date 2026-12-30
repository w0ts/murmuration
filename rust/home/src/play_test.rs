use super::*;
use crate::channels::Source;
use crate::testing::Folder;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;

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
        records: &|| false,
        dji: String::new(),
        receives: false,
        off: true,
        quiet: false,
        armed: false,
        picture: Some(false),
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
    let program = d.path("player");
    fs::write(&program, "#!/bin/sh\nread -r x\n").unwrap();
    fs::set_permissions(&program, Permissions::from_mode(0o755)).unwrap();
    (d, Play { program, ..Play::default() })
}

const TO_PLAY: Wish = Wish::Go(Place::Play, 0);
const TO_ASK: Wish = Wish::Go(Place::PlayAsk, 0);
const HOME: Wish = Wish::Go(Place::Clips, 1);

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
    let runs = |picture, armed| Around { receives: true, picture, armed, craft: Craft { name: "Merlin".into(), ..Craft::default() }, ..around(&list) };
    for picture in [None, Some(true), Some(false)] {
        assert_eq!(said(&runs(picture, true), 0), "Not available: drone armed");
        assert_eq!(said(&Around { records: &|| true, ..runs(picture, false) }, 0), "Stop recording first");
        assert_eq!(said(&Around { quiet: true, ..runs(picture, false) }, 0), "Merlin is starting. Try again");
    }
    let broken = |_| Movie { state: State::Broken, ..Movie::default() };
    assert_eq!(said(&Around { movie: &broken, ..around(&list) }, 0), "Incomplete or not a video");
    let lossless = [Clip { parts: 1, ..list[0].clone() }];
    assert_eq!(said(&around(&lossless), 0), "Not supported");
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
    let came = Around { picture: Some(true), ..asked };
    assert_eq!((p.key_ask(&came, &mut sel, Key::Ok), sel), (vec![], 0)); // asked again: it says so now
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
    let bar = Around { place: Place::Bar, receives: true, off: false, picture: Some(true), craft: analog(), ..around(&list) };
    for (i, replay) in [(0, true), (1, false)] {
        assert_eq!(p.play(&bar, i, replay), [TO_ASK]);
        assert_eq!(p.leave(), Wish::Go(Place::Live, 1)); // it still runs
        let asked = Around { place: Place::PlayAsk, ..around(&list) };
        let runs = Around { receives: true, off: false, picture: Some(true), craft: analog(), ..asked };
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
    let said = [Some(true), Some(false), None].map(|picture| stop_text("Analog", picture));
    assert_eq!(
        said,
        ["Analog receives video. Confirm: no drone flying", "Analog active, no video. Confirm: no drone flying", "Analog active. Confirm: no drone flying"]
    );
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
    assert_eq!(p.tick(&at(Place::Play, &first)).1, [HOME, Wish::Say("Not available: DJI drone may be flying".into())]);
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
    assert_eq!(p.key_ask(&asked, &mut 1, Key::Ok), [TO_PLAY]);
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

#[test]
fn the_joystick_of_a_replay() {
    let (d, mut p) = with_player("play-jog");
    fs::write(&p.program, "#!/bin/sh\necho \"$2 $3\" >\"$0.told\"; while read -r w; do echo \"$w\" >>\"$0.told\"; done\n").unwrap();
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
    let (_d, mut p) = with_player("play-old");
    fs::write(&p.program, "#!/bin/sh\n[ $# = 2 ] && echo \"at $2 go\" && read -r x\n").unwrap();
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
}
