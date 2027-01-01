//! "Auto-record" with Analog, as far as the request to its recorder. Its answers are made up here.

use std::fs;

use home_pages::auto_record::{Backpack, Choice, When};
use home_pages::channels::Source;
use home_pages::fleet::{self, Craft, Fleet};
use home_pages::services::{Phase, Service, BACKPACK};
use home_ui::tg;

use super::calls::{made, offered, send};
use super::{later, World, BOOT};
use crate::App;

const STATUS: &str = "source=analog\nchannel=R5\nmhz=5806\nvideo=1\nsignal=3\n";

fn asked(w: &World) -> String {
    let text = fs::read_to_string(w.0.join("run/radio/record")).unwrap_or_default();
    text.lines().filter(|l| l.starts_with("source=") || l.starts_with("on=")).collect::<Vec<_>>().join(" ")
}

fn records(w: &World, on: i32) {
    w.put("run/radio/recording", &format!("boot={BOOT}\nsource=analog\non={on}\nsince=1\n"));
}

fn choose(app: &mut App, record: Choice) {
    app.keep_by(Fleet { record, ..app.fleet.clone() }, "test");
}

fn nothing_asked(w: &World) {
    w.away("run/radio/record");
}

pub fn all(w: &World) {
    nothing_asked(w);
    let (mut app, lock) = w.analog();
    records(w, 0);
    later(&mut app, 3000);
    assert_eq!(asked(w), "", "off as delivered");
    choose(&mut app, Choice { all: When::Video, ..Choice::default() });
    later(&mut app, 1000);
    assert_eq!(asked(w), "source=analog on=1", "at once, while it runs");
    records(w, 1);
    later(&mut app, 2000);
    w.put("run/radio/status", &STATUS.replace("video=1\nsignal=3", "video=0\nsignal=0"));
    later(&mut app, 4000);
    assert_eq!(asked(w), "source=analog on=1");
    later(&mut app, 4000);
    assert_eq!(asked(w), "source=analog on=0", "the picture was gone for 5 s");

    // a press in the panel, which closes before the answer, does not stand in the way of the next flight
    for on in [false, true] {
        by_hand_and_closed(w, &mut app, on);
    }

    // its own value counts, and stays over a start of Home
    records(w, 0);
    nothing_asked(w);
    let own = app.fleet.record.with(Source::Analog, Some(When::Off));
    choose(&mut app, own);
    w.put("run/radio/status", STATUS);
    later(&mut app, 5000);
    assert_eq!(asked(w), "");
    assert_eq!(fleet::load(&w.0.join("data/home/aircraft")).record, app.fleet.record);

    // DJI's link: whatever its picture does, nothing is asked
    choose(&mut app, Choice { all: When::Video, ..Choice::default() });
    drop((app, lock));
    let mut app = w.calm(super::Air::Armed);
    choose(&mut app, Choice { all: When::Video, ..Choice::default() });
    w.put("run/radio/recording", &format!("boot={BOOT}\nsource=dji\non=0\nsince=1\n"));
    later(&mut app, 5000);
    assert_eq!(asked(w), "", "never over DJI's link");
    ["run/radio/recording", "run/radio/record"].iter().for_each(|f| w.away(f));
    taken_over(w);
    nobody_knows(w);
    by_its_own_text(w);
    with_the_backpack(w);
    by_the_radios_call(w);
}

/// Analog has no word of its own. What an older one of it read out of pixels counts for nothing
fn nobody_knows(w: &World) {
    let (mut app, _lock) = w.analog();
    records(w, 0);
    w.put("run/radio/status", &format!("{STATUS}osd_disarmed=1\n"));
    choose(&mut app, Choice { all: When::Armed, ..Choice::default() });
    later(&mut app, 1000);
    assert_eq!(asked(w), "source=analog on=1", "with video, at once");
    ["run/radio/recording", "run/radio/record"].iter().for_each(|f| w.away(f));
}

/// HDZero: DISARMED stands in its text, or it does not. The radio speaks of another drone, on the table
fn by_its_own_text(w: &World) {
    let craft = Craft { source: Source::Hdzero, channel: "R1".into(), ..Craft::default() };
    let app = w.fresh(super::Air::Nothing);
    let (mut app, _lock) = w.receives(app, craft, "open_ofdm", "run/open_ofdm/view.lock");
    switched(&mut app, Phase::On);
    choose(&mut app, Choice { all: When::Armed, ..Choice::default() });
    let is_on = |on: i32| w.put("run/radio/recording", &format!("boot={BOOT}\nsource=open_ofdm\non={on}\nsince=1\n"));
    is_on(0);
    nothing_asked(w);
    let mut text = |armed: &str, seconds: i64| {
        for _ in 0..seconds {
            w.put("run/radio/status", &format!("source=open_ofdm\nchannel=R1\nvideo=1\nsignal=3\n{armed}at={}\n", app.now));
            arm(w, &app, 0);
            later(&mut app, 1000);
        }
        asked(w)
    };
    assert_eq!(text("armed=0\n", 30), "", "on the table");
    assert_eq!(text("armed=1\n", 4), "source=open_ofdm on=1", "it says so no more: with video");
    is_on(1);
    assert_eq!(text("armed=1\n", 60), "source=open_ofdm on=1", "the other drone does not end it");
    assert_eq!(text("armed=0\n", 3), "source=open_ofdm on=1");
    assert_eq!(text("armed=0\n", 5), "source=open_ofdm on=0", "landed");
    ["run/radio/backpack.arm", "run/radio/recording", "run/radio/record", "run/radio/status"].iter().for_each(|f| w.away(f));
}

/// Our part in the module bay: disarmed it calls again and again, armed three times, and then it is silent
fn by_the_radios_call(w: &World) {
    w.put("data/home/radios", &format!("radio=1|0|{}\n", "5a".repeat(32)));
    let (mut app, _lock) = w.analog();
    records(w, 0);
    switched(&mut app, Phase::On);
    later(&mut app, 1000);
    let mut n = 0;
    let mut call = |app: &mut App, flags: u8, times: u32| {
        for _ in 0..times {
            n += 1;
            assert!(send(w, &made(n, flags, "whoop")), "nobody listens");
            later(app, 200);
        }
    };
    call(&mut app, 3, 3);
    choose(&mut app, Choice { all: When::Video, ..Choice::default() });
    call(&mut app, 1, 100);
    assert_eq!(asked(w), "", "disarmed on the table");
    assert!(offered(&mut app).is_empty(), "nothing is offered over a picture");
    call(&mut app, 3, 3);
    later(&mut app, 1000);
    assert_eq!(asked(w), "source=analog on=1", "armed");
    records(w, 1);
    later(&mut app, 120_000);
    assert_eq!(asked(w), "source=analog on=1", "silent");
    call(&mut app, 1, 35);
    assert_eq!(asked(w), "source=analog on=0", "told");
    ["run/radio/recording", "run/radio/record", "data/home/radios"].iter().for_each(|f| w.away(f));
}

/// What the service writes; the app's clock is the test's
fn arm(w: &World, app: &App, armed: i32) {
    let text = format!("boot={BOOT}\npid={}\narmed={armed}\nat={}\nend=1\n", std::process::id(), app.now);
    w.put("run/radio/backpack.arm", &text);
}

fn switched(app: &mut App, phase: Phase) {
    app.core.now.list = vec![Service { id: BACKPACK.into(), phase, ..Service::default() }];
}

/// The drone lies on the table for longer than any age of a word
fn says(w: &World, app: &mut App, armed: i32, seconds: i64) {
    for _ in 0..seconds {
        arm(w, app, armed);
        later(app, 1000);
    }
}

fn with_the_backpack(w: &World) {
    nothing_asked(w);
    let (mut app, _lock) = w.analog();
    records(w, 0);
    switched(&mut app, Phase::On);
    says(w, &mut app, 0, 2);
    choose(&mut app, Choice { all: When::Video, ..Choice::default() });
    says(w, &mut app, 0, 30);
    assert_eq!(asked(w), "", "disarmed on the table");
    says(w, &mut app, 1, 1);
    assert_eq!(asked(w), "source=analog on=1", "armed");
    records(w, 1);
    // no word any more
    later(&mut app, 30_000);
    assert_eq!(asked(w), "source=analog on=1");
    says(w, &mut app, 1, 3);
    says(w, &mut app, 0, 4);
    assert_eq!(asked(w), "source=analog on=1");
    says(w, &mut app, 0, 3);
    assert_eq!(asked(w), "source=analog on=0", "5 s after");
    records(w, 0);
    nothing_asked(w);
    says(w, &mut app, 0, 5);
    assert_eq!(asked(w), "");
    // the word gets old
    later(&mut app, 5000);
    assert_eq!(asked(w), "source=analog on=1", "too old: not known, so with video");
    // the Backpack is off, whatever stands in its file
    records(w, 0);
    later(&mut app, 2000);
    nothing_asked(w);
    w.put("run/radio/status", &STATUS.replace("video=1\nsignal=3", "video=0\nsignal=0"));
    later(&mut app, 8000);
    nothing_asked(w);
    switched(&mut app, Phase::Off);
    w.put("run/radio/status", STATUS);
    says(w, &mut app, 0, 3);
    assert_eq!(asked(w), "source=analog on=1", "with video again");
    w.away("run/radio/backpack.arm");
    ["run/radio/recording", "run/radio/record"].iter().for_each(|f| w.away(f));
}

/// `on`: a start by hand that the receiver never answers, else a stop that it obeys
fn by_hand_and_closed(w: &World, app: &mut App, on: bool) {
    let lost = STATUS.replace("video=1\nsignal=3", "video=0\nsignal=0");
    // whatever was asked before is over
    records(w, 0);
    w.put("run/radio/status", &lost);
    later(app, 8000);
    if !on {
        w.put("run/radio/status", STATUS);
        later(app, 2000);
        records(w, 1);
        later(app, 2000);
    }
    app.bar.recorder.ask("analog", on, app.now).unwrap();
    records(w, 0);
    later(app, 8000);
    assert_eq!(asked(w), format!("source=analog on={}", i32::from(on)), "what the user did stays");
    w.put("run/radio/status", &lost);
    later(app, 8000);
    nothing_asked(w);
    w.put("run/radio/status", STATUS);
    later(app, 2000);
    assert_eq!(asked(w), "source=analog on=1", "the next flight, after {on}");
}

/// Switched on in HDZero before Home had it
fn taken_over(w: &World) {
    let mut app = w.calm(super::Air::Nothing);
    let at = app.parts.place("open_ofdm").unwrap();
    assert!(app.set(at, "rec_start", "Automatic"));
    app.adopt_auto_record();
    assert_eq!((app.fleet.record.of(Source::Hdzero, Backpack::Off), app.fleet.record.all), (When::Video, When::Off));
    assert_eq!(tg::setting("open_ofdm", "rec_start").as_deref(), Some("Switch or button"));
    app.adopt_auto_record();
    choose(&mut app, Choice::default());
    app.adopt_auto_record();
    assert_eq!(app.fleet.record, Choice::default(), "once");
}
