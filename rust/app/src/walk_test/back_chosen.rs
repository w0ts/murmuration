//! Another receiver, a drone or DJI is chosen on Home while a receiver runs. Of a drone that is surely armed it is asked first, as Back held over
//! its picture asks. Of any other it is done with the one press.

use home_pages::fleet::parse;

use super::super::remote::{rounds, Page};
use super::*;

const CALM: [Situation; 4] = [
    A_PICTURE,
    of("disarmed", "video=1\nsignal=3\narmed=0\n", Word::Now, Held::Stops, Air::Nothing),
    of("disarmed, says the radio", "video=1\nsignal=3\n", Word::RadioDown, Held::Stops, Air::Nothing),
    of("an old word: armed", "video=1\nsignal=3\n", Word::RadioOld, Held::Stops, Air::Nothing),
];
/// What nobody knows of DJI's drones asks nothing more: the receiver has the radio
const ARMED_BESIDE: [Situation; 3] = [ARMED, Situation { air: Air::NobodyKnows, ..ARMED }, Situation { air: Air::Lost, ..ARMED }];
/// A receiver's tile, a drone's, DJI's
const TILES: [(Line, Source); 3] = [(Line::Receiver, Source::Fpvos), (Line::Craft, Source::Fpvos), (Line::Receiver, Source::Dji)];

/// Every receiver was used before: its tile starts it
fn home<'a>(w: &'a World, says: &'a Situation) -> Flight<'a> {
    let mut f = Flight::new(w, says);
    f.app.fleet = parse(&format!("{FLEET}receiver=analog|R5|used\nreceiver=fpvos|CH 15|used\n"));
    f.begin(Place::Home);
    f
}

/// On Home, with that tile in focus
fn at<'a>(w: &'a World, says: &'a Situation, (line, source): (Line, Source)) -> Flight<'a> {
    let mut f = home(w, says);
    let starts = |app: &mut App, at: usize| {
        let wish = app.with_home(|h| home_pages::first::open(h, Focus { line, at, ..Focus::default() }));
        matches!(wish, Wish::Start(craft) if craft.source == source)
    };
    let found = (0..8).find(|at| starts(&mut f.app, *at));
    let at = found.unwrap_or_else(|| panic!("no tile of {source:?} in {line:?}"));
    f.app.focus = Focus { line, at, ..Focus::default() };
    f
}

fn press(f: &mut Flight) {
    f.app.key(Key::Ok);
    f.app.tile_let_go();
}

fn keys(f: &mut Flight, keys: &[Key]) {
    for key in keys {
        f.app.key(*key);
        f.rounds(200);
    }
}

/// The receiver is to go, and nothing more is asked
fn goes(f: &mut Flight, source: Source, how: &str) {
    for _ in 0..30 {
        f.rounds(100);
        assert!(!matches!(f.app.place, Place::Stop | Place::Ground), "{how}: asked on {:?}", f.app.place);
    }
    let wants = f.w.want().contains("source=fpvos\n");
    assert!(!f.goes_on() && wants == (source == Source::Fpvos), "{how}: on {:?}, {}: {}", f.app.place, f.w.want(), f.app.notice);
}

fn asked(f: &Flight, want: &str, how: &str) {
    assert_eq!((f.app.place, f.app.sel), (Place::Stop, 0), "{how}: {}", f.app.notice);
    assert_eq!(f.app.receive.why_it_asks(f.app.says_armed(), f.app.now), "Drone armed", "{how}");
    assert_eq!(f.w.want(), want, "{how}: something was done already");
}

fn with_one_press(w: &World) {
    for says in &CALM {
        for tile in TILES {
            let mut f = at(w, says, tile);
            press(&mut f);
            goes(&mut f, tile.1, &format!("{}, {tile:?}", says.is));
        }
    }
}

fn of_an_armed_one(w: &World) {
    for says in &ARMED_BESIDE {
        for tile in TILES {
            let how = format!("{:?}, {tile:?}", says.air);
            for no in [&[Key::Ok][..], &[Key::Back], &[Key::Right, Key::Left, Key::Ok]] {
                let mut f = at(w, says, tile);
                let want = w.want();
                press(&mut f);
                asked(&f, &want, &how);
                f.rounds(3000);
                asked(&f, &want, &how);
                keys(&mut f, no);
                for _ in 0..30 {
                    f.rounds(100);
                    assert!(w.want() == want && f.app.is_running() && f.app.place == Place::Live, "{how}, {no:?}: on {:?}", f.app.place);
                }
            }
            let mut f = at(w, says, tile);
            press(&mut f);
            keys(&mut f, &[Key::Right, Key::Ok]);
            goes(&mut f, tile.1, &how);
        }
    }
}

/// The No is forgotten: Back held asks about the stop alone, and its Yes starts nothing
fn a_no_is_over(w: &World) {
    let mut f = at(w, &ARMED, TILES[0]);
    press(&mut f);
    keys(&mut f, &[Key::Back]);
    f.rounds(1000);
    f.back_for(4000, 30);
    f.rounds(3000);
    assert_eq!(f.app.place, Place::Stop);
    keys(&mut f, &[Key::Right, Key::Ok]);
    f.rounds(5000);
    assert!(!f.goes_on() && !w.want().contains("source=fpvos\n") && f.app.place == Place::Home, "on {:?}: {}", f.app.place, w.want());
}

/// The receiver ends by itself under the question: that is no Yes
fn it_ends_meanwhile(w: &World) {
    let mut f = at(w, &ARMED, TILES[0]);
    press(&mut f);
    f.app.receive.doing = home_pages::receive::Doing::Idle;
    f.rounds(300);
    assert!(f.app.place == Place::Home && !w.want().contains("source=fpvos\n"), "on {:?}: {}", f.app.place, w.want());
}

/// Its own tile leads to its picture, and Back held on Home stops at once, both as before
fn its_own(w: &World) {
    let mut f = home(w, &ARMED);
    let want = w.want();
    let at = f.app.with_home(|h| h.receivers().iter().position(|source| *source == Source::Analog)).unwrap();
    f.app.focus = Focus { line: Line::Receiver, at, ..Focus::default() };
    press(&mut f);
    f.rounds(300);
    assert!(f.app.place == Place::Live && w.want() == want, "on {:?}", f.app.place);
    drop(f);
    let mut f = Flight::new(w, &ARMED);
    f.begin(Place::Home);
    f.back_for(4000, 30);
    f.rounds(300);
    assert!(!f.goes_on() && f.app.place == Place::Home, "on {:?}", f.app.place);
}

/// With a DJI drone armed it is refused as before, without a question
fn refused(w: &World) {
    let says = Situation { air: Air::Armed, ..ARMED };
    let mut f = at(w, &says, TILES[0]);
    press(&mut f);
    f.rounds(300);
    assert!(f.goes_on() && f.app.place != Place::Stop, "on {:?}", f.app.place);
}

/// "Pair" among fpvOS's channels: of an armed drone it is asked first, and the Yes pairs
fn pairing(w: &World) {
    let pairs = |says: &'static Situation| {
        let mut f = home(w, says);
        f.app.grant(Wish::Pair);
        f
    };
    for says in &CALM {
        goes(&mut pairs(says), Source::Fpvos, &format!("pairing, {}", says.is));
    }
    for yes in [false, true] {
        let mut f = home(w, &ARMED);
        let want = w.want();
        f.app.grant(Wish::Pair);
        asked(&f, &want, "pairing");
        assert!(!f.app.pair);
        if yes {
            keys(&mut f, &[Key::Right, Key::Ok]);
            assert!(f.app.pair, "it starts, and does not pair");
            goes(&mut f, Source::Fpvos, "pairing");
        } else {
            keys(&mut f, &[Key::Ok]);
            f.rounds(3000);
            assert!(w.want() == want && f.app.place == Place::Live && !f.app.pair, "on {:?}", f.app.place);
        }
    }
}

/// fpvOS says itself whether its drone is armed. Pairing leaves that drone also on the channel that pairing takes
fn beside_fpvos(w: &World) {
    let on = |channel: &str, armed: &str| {
        let craft = Craft { source: Source::Fpvos, channel: channel.into(), ..Craft::default() };
        let (mut app, lock) = w.receives(w.fresh(Air::Nothing), craft, "fpvos", "run/fpvos/view.lock");
        app.fleet = parse(&format!("{FLEET}receiver=analog|R5|used\nreceiver=fpvos|{channel}|used\n"));
        app.go(Place::Home, 0);
        w.put("run/radio/status", &format!("source=fpvos\nchannel={channel}\nvideo=1\nsignal=3\n{armed}at={}\n", app.now));
        (app, lock)
    };
    let analog = Wish::Start(r5());
    let dji = Wish::Start(Craft { source: Source::Dji, ..Craft::default() });
    for (channel, wish) in [("CH 15", analog), ("CH 15", dji), ("CH 15", Wish::Pair), ("CH 23", Wish::Pair)] {
        for (armed, asks) in [("armed=1\n", true), ("armed=0\n", false), ("", false)] {
            let how = format!("{channel}, {armed:?}, {wish:?}");
            let (mut app, _lock) = on(channel, armed);
            let want = w.want();
            app.grant(wish.clone());
            assert_eq!((app.place == Place::Stop, w.want() == want || !asks), (asks, true), "{how}: on {:?}", app.place);
            if !asks {
                continue;
            }
            assert_eq!((app.receive.stoppable().receiver(), app.sel), ("fpvOS", 0), "{how}");
            assert_eq!(app.receive.why_it_asks(app.says_armed(), app.now), "Drone armed", "{how}");
            app.key(Key::Right);
            app.key(Key::Ok);
            assert!(app.place != Place::Stop && app.pair == (wish == Wish::Pair), "{how}: on {:?}", app.place);
        }
    }
}

/// The goggles' buttons on the web page: the same question, and it goes after ten seconds
fn from_the_page(w: &World) {
    for tile in TILES {
        for yes in [true, false] {
            let how = format!("{tile:?}, {yes}");
            let mut f = at(w, &ARMED, tile);
            let (want, mut page) = (w.want(), Page::default());
            page.tap(w, &mut f.app, "ok");
            rounds(&mut f.app, 20);
            asked(&f, &want, &how);
            if yes {
                page.tap(w, &mut f.app, "right");
                page.tap(w, &mut f.app, "ok");
                rounds(&mut f.app, 20);
                goes(&mut f, tile.1, &how);
            } else {
                f.rounds(13_000);
                assert!(w.want() == want && f.app.place == Place::Live, "{how}: on {:?}", f.app.place);
            }
        }
    }
}

/// Before a recording plays instead: "Drone armed" stands in the question only when it is sure
fn a_recording_knows_it(w: &World) {
    for (says, is) in ARMED_BESIDE.iter().map(|s| (s, true)).chain(CALM.iter().map(|s| (s, false))) {
        let mut f = home(w, says);
        f.rounds(1000);
        assert_eq!(f.app.playing(true, |_, a| (a.receives, a.drone_armed)), (true, is), "{}, {:?}", says.is, says.air);
    }
}

pub fn all(w: &World) {
    a_recording_knows_it(w);
    with_one_press(w);
    of_an_armed_one(w);
    a_no_is_over(w);
    it_ends_meanwhile(w);
    its_own(w);
    refused(w);
    pairing(w);
    beside_fpvos(w);
    from_the_page(w);
}
