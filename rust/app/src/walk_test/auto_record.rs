//! "Auto-record" with Analog, as far as the request to its recorder. Its answers are made up here.

use std::fs;

use home_pages::auto_record::{Choice, When};
use home_pages::channels::Source;
use home_pages::fleet::{self, Fleet};
use home_ui::tg;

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
    assert_eq!((app.fleet.record.of(Source::Hdzero), app.fleet.record.all), (When::Video, When::Off));
    assert_eq!(tg::setting("open_ofdm", "rec_start").as_deref(), Some("Switch or button"));
    app.adopt_auto_record();
    choose(&mut app, Choice::default());
    app.adopt_auto_record();
    assert_eq!(app.fleet.record, Choice::default(), "once");
}
