//! A drone's radio wants a channel or a recording: what is done at once, what is asked, and what never happens.

use std::fs;

use home_pages::services::BACKPACK;

use super::*;

const STATUS: &str = "source=analog\nchannel=R5\nmhz=5806\nvideo=1\nsignal=3\n";

/// Every wish has a higher number, over all the tests here
pub(super) struct Radio<'w>(pub &'w World, pub u32);

impl Radio<'_> {
    pub fn channel(&mut self, mhz: i32, name: &str, receiver: &str, ask: i32) {
        self.wish("channel", &format!("mhz={mhz}\nname={name}\nreceiver={receiver}\nask={ask}\n"));
    }
    fn wish(&mut self, what: &str, lines: &str) {
        self.1 += 1;
        let text = format!("boot={BOOT}\npid={}\nseq={}\n{lines}end=1\n", std::process::id(), self.1);
        self.0.put(&format!("run/radio/backpack.{what}"), &text);
    }
    pub fn said(&self, what: &str) -> String {
        let text = fs::read_to_string(self.0 .0.join(format!("run/radio/backpack.{what}.said"))).unwrap_or_default();
        assert!(text.contains(&format!("seq={}\n", self.1)), "no answer: {text}");
        text.lines().find_map(|l| l.strip_prefix("said=")).unwrap().into()
    }
}

pub(super) fn all(w: &World) {
    let mut r = Radio(w, 0);
    at_once(w, &mut r);
    asked(w, &mut r);
    none_runs(w, &mut r);
    never(w, &mut r);
    armed(w, &mut r);
    recording(w, &mut r);
    ["channel", "channel.said", "record", "record.said"].iter().for_each(|f| w.away(&format!("run/radio/backpack.{f}")));
    ["run/radio/recording", "run/radio/record"].iter().for_each(|f| w.away(f));
}

fn at_once(w: &World, r: &mut Radio) {
    let (mut app, lock) = w.analog();
    r.channel(5658, "R1", "analog", 0);
    later(&mut app, 300);
    assert!(w.want().contains("R1") && app.place == Place::Live, "{} {:?}", w.want(), app.place);
    assert_eq!(r.said("channel"), "R1 set, was R5");
    drop((app, lock));
    // said for another receiver than the one that runs: a question
    let (mut app, _lock) = w.analog();
    let was = w.want();
    r.channel(5658, "R1", "", 0);
    later(&mut app, 300);
    assert_eq!((app.place, w.want()), (Place::VtxAsk, was));
}

fn asked(w: &World, r: &mut Radio) {
    let (mut app, _lock) = w.analog();
    let was = w.want();
    r.channel(5658, "R1", "analog", 1);
    later(&mut app, 300);
    assert_eq!((app.place, app.sel, r.said("channel")), (Place::VtxAsk, 0, "R1: question on goggles".into()));
    app.key(Key::Right);
    app.key(Key::Ok);
    assert_eq!((app.place, w.want()), (Place::VtxAsk, was.clone()), "a press for what was there before");
    later(&mut app, 900);
    app.key(Key::Ok);
    assert_eq!((app.place, w.want(), r.said("channel")), (Place::Live, was.clone(), "R1 not set".into()), "No is first");
    // no answer, and a newer one in the place of the first
    r.channel(5658, "R1", "analog", 1);
    later(&mut app, 300);
    r.channel(5800, "F4", "analog", 1);
    later(&mut app, 19_000);
    assert_eq!((app.place, r.said("channel")), (Place::VtxAsk, "F4: question on goggles".into()));
    later(&mut app, 2000);
    assert_eq!((app.place, w.want(), r.said("channel")), (Place::Live, was.clone(), "F4 not set".into()));
    // not over a page that is used, and only for a while
    app.open_settings();
    let there = app.place;
    r.channel(5658, "R1", "analog", 1);
    later(&mut app, 5000);
    assert_eq!(app.place, there);
    later(&mut app, 6000);
    assert_eq!((app.place, r.said("channel")), (there, "R1 not set".into()));
    app.go(Place::Live, 0);
    // yes
    r.channel(5658, "R1", "analog", 1);
    later(&mut app, 1200);
    app.key(Key::Right);
    app.key(Key::Ok);
    assert!(w.want().contains("R1") && app.place == Place::Live, "{}", w.want());
    assert_eq!(r.said("channel"), "R1 set, was R5");
}

fn none_runs(w: &World, r: &mut Radio) {
    let free = |w: &World| {
        w.put("run/radio/dji", &format!("boot={BOOT}\npid={}\nlinked=0\narmed=-1\nlost=0\nheard=1\nat={}\n", std::process::id(), tg::since_power_on()))
    };
    let mut app = w.calm(Air::Nothing);
    free(w);
    app.place = Place::Home;
    later(&mut app, 300);
    let was = w.want();
    // the program that would receive it is named
    r.channel(5333, "L1", "", 0);
    later(&mut app, 300);
    assert_eq!((r.said("channel").as_str(), app.place), ("Analog: no channel L1", Place::Home));
    r.channel(5658, "R1", "", 0);
    later(&mut app, 1200);
    assert_eq!((app.place, w.want()), (Place::VtxAsk, was), "always a question");
    app.key(Key::Right);
    app.key(Key::Ok);
    later(&mut app, 300);
    assert!(app.place == Place::Starting && w.want().contains("source=analog") && w.want().contains("R1"), "{:?} {}", app.place, w.want());
    // a DJI drone comes while the question is there
    let mut app = w.calm(Air::Nothing);
    free(w);
    app.place = Place::Home;
    let was = w.want();
    r.channel(5658, "R1", "", 1);
    later(&mut app, 1200);
    assert_eq!(app.place, Place::VtxAsk);
    app.key(Key::Right);
    w.air(Air::Armed);
    app.key(Key::Ok);
    later(&mut app, 300);
    assert!(app.place != Place::VtxAsk && w.want() == was);
}

fn never(w: &World, r: &mut Radio) {
    for air in FLIES {
        let mut app = w.calm(air);
        let was = w.want();
        for ask in [0, 1] {
            r.channel(5658, "R1", "", ask);
            later(&mut app, 1000);
            assert!(app.place != Place::VtxAsk && w.want() == was, "{air:?}");
            r.said("channel");
        }
    }
    let (mut app, _lock) = w.analog();
    let was = w.want();
    for (mhz, name, said) in [(5806, "R5", "R5 already set"), (5333, "L1", "Analog: no channel L1"), (5601, "", "Analog: no channel 5601 MHz")] {
        r.channel(mhz, name, "analog", 0);
        later(&mut app, 300);
        assert_eq!((r.said("channel").as_str(), app.place), (said, Place::Live));
    }
    w.put("run/radio/flying", "1\n");
    later(&mut app, 300);
    r.channel(5658, "R1", "analog", 0);
    later(&mut app, 300);
    assert_eq!((r.said("channel"), w.want()), ("Drone armed".into(), was));
    w.away("run/radio/flying");
}

/// "Armed" by the drone's own radio: no channel changes, whatever the setting says, and nothing is asked. Not known: as set
fn armed(w: &World, r: &mut Radio) {
    let is_on = |app: &mut App| app.core.now.list = vec![Service { id: BACKPACK.into(), phase: Phase::On, ..Service::default() }];
    let says = |app: &App, armed: i32, age: i64| {
        let text = format!("boot={BOOT}\npid={}\narmed={armed}\nat={}\nend=1\n", std::process::id(), app.now - age);
        w.put("run/radio/backpack.arm", &text);
    };
    // the word may have come just before the wish
    for (receiver, ask) in [("analog", 0), ("analog", 1), ("", 0)] {
        let (mut app, _lock) = w.analog();
        is_on(&mut app);
        later(&mut app, 1000);
        let was = w.want();
        says(&app, 1, 0);
        r.channel(5658, "R1", receiver, ask);
        later(&mut app, 300);
        assert_eq!((r.said("channel").as_str(), app.place, w.want()), ("Drone armed", Place::Live, was), "{receiver} {ask}");
        w.away("run/radio/backpack.arm");
    }
    // armed while the question is there: it goes, and nothing changes
    let (mut app, lock) = w.analog();
    is_on(&mut app);
    let was = w.want();
    r.channel(5658, "R1", "analog", 1);
    later(&mut app, 1200);
    assert_eq!(app.place, Place::VtxAsk);
    app.key(Key::Right);
    says(&app, 1, 0);
    app.key(Key::Ok);
    assert_eq!((r.said("channel").as_str(), app.place, w.want()), ("R1 not set", Place::Live, was), "also by a Yes in that moment");
    drop((app, lock));
    // disarmed, a word that got too old, none at all
    for (word, age) in [(Some(0), 0), (Some(1), 11_000), (None, 0)] {
        let (mut app, _lock) = w.analog();
        is_on(&mut app);
        w.away("run/radio/backpack.arm");
        word.iter().for_each(|armed| says(&app, *armed, age));
        r.channel(5658, "R1", "analog", 0);
        later(&mut app, 300);
        assert_eq!(r.said("channel"), "R1 set, was R5", "{word:?} {age}");
    }
    w.away("run/radio/backpack.arm");
}

fn recording(w: &World, r: &mut Radio) {
    let asked = || fs::read_to_string(w.0.join("run/radio/record")).unwrap_or_default();
    let records = |on: i32| w.put("run/radio/recording", &format!("boot={BOOT}\nsource=analog\non={on}\nsince=1\n"));
    w.away("run/radio/record");
    let mut app = w.calm(Air::Nothing);
    r.wish("record", "on=1\n");
    later(&mut app, 300);
    assert_eq!((r.said("record").as_str(), asked().as_str()), ("No receiver for recording", ""));
    let (mut app, _lock) = w.analog();
    w.put("run/radio/status", STATUS);
    records(0);
    r.wish("record", "on=1\n");
    later(&mut app, 300);
    assert!(asked().contains("source=analog\non=1\n"), "{} {}", asked(), r.said("record"));
    records(1);
    later(&mut app, 1000);
    // also with an armed drone: a recording changes nothing in the picture
    w.put("run/radio/flying", "1\n");
    r.wish("record", "on=0\n");
    later(&mut app, 300);
    assert!(asked().contains("source=analog\non=0\n"), "{} {}", asked(), r.said("record"));
    w.away("run/radio/flying");
}
