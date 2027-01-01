//! run/radio/drone: written or taken away before each request, for that receiver and channel.

use super::*;
use crate::own_set::Values;

fn said(mhz: &str) -> drone_file::Said {
    drone_file::Said { drone: 1, band: Some(mhz.into()), picture: Values::default() }
}

fn world(name: &str) -> World {
    let mut w = World::new(name);
    w.fleet = fleet::parse("craft=analog|R5|quad\ncraft=analog|F4|other\ncraft=fpvos|CH 15|Merlin\n");
    w.keeps = vec![("quad".into(), said("20 MHz")), ("Merlin".into(), said("10 MHz"))];
    w
}

fn file(w: &World) -> String {
    fs::read_to_string(w.d.path("run/radio/drone")).unwrap_or_default()
}

fn runs(w: &mut World) {
    w.wait(200);
    w.comes("data/analog", "service.lock", "source=analog\nchannel=R5\nvideo=1\n");
    w.wait(300);
    assert!(w.r.receives());
}

#[test]
fn it_is_there_before_the_request() {
    let mut w = world("rx-drone");
    w.start(0);
    assert_eq!(file(&w), "boot=b1\nsource=analog\nchannel=R5\ndrone=1\nbandwidth=20 MHz\nend=1\n");
    assert_eq!(w.r.starts, 1);
}

#[test]
fn never_the_one_of_the_drone_before() {
    let mut w = world("rx-drone-next");
    w.start(0);
    runs(&mut w);
    // another drone, which keeps nothing
    w.start(1);
    assert_eq!(file(&w), "");
    // left over from a Home that crashed, or from the start of the goggles before
    w.d.put("run/radio/drone", "boot=b1\nsource=analog\nchannel=F4\ndrone=1\nbandwidth=20 MHz\nend=1\n", 1);
    let mut w2 = world("rx-drone-left");
    fs::write(w2.d.path("run/radio/drone"), "boot=b1\nsource=analog\nchannel=F4\ndrone=1\nbandwidth=20 MHz\nend=1\n").unwrap();
    w2.start(1);
    assert_eq!(file(&w2), "");
}

#[test]
fn another_channel_of_the_one_that_runs() {
    let mut w = world("rx-drone-tune");
    w.start(0);
    runs(&mut w);
    let to = |name: &str| Craft { source: Source::Analog, channel: "R6".into(), name: name.into(), ..Craft::default() };
    w.turn(|r, _, t, _| r.change(t, to("quad")));
    assert!(file(&w).contains("channel=R6\n"), "{}", file(&w));
    let mut w = world("rx-drone-tune-other");
    w.start(0);
    runs(&mut w);
    w.turn(|r, _, t, _| r.change(t, to("")));
    assert_eq!(file(&w), "");
}

/// Refused: what runs goes on, and still reads its own
#[test]
fn a_change_that_is_refused() {
    let mut w = world("rx-drone-armed");
    w.start(0);
    runs(&mut w);
    let was = file(&w);
    w.d.put("run/radio/flying", "1\n", 1);
    let to = Craft { source: Source::Analog, channel: "R6".into(), ..Craft::default() };
    w.turn(|r, _, t, _| r.change(t, to));
    assert_eq!((file(&w), w.r.starts), (was, 1));
}

#[test]
fn a_scan_is_for_no_drone() {
    let mut w = world("rx-drone-scan");
    w.d.put("run/radio/drone", "boot=b1\nend=1\n", 1);
    w.r.wanted = w.fleet.crafts[0].clone();
    w.turn(|r, _, t, _| r.scan(t, Source::Analog));
    assert_eq!(file(&w), "");
}

/// It cannot be written: the common values, and not those of the drone before
#[test]
fn not_written_is_taken_away() {
    let mut w = world("rx-drone-full");
    w.d.put("run/radio/drone", "boot=b1\nsource=analog\nchannel=R5\nbandwidth=10 MHz\nend=1\n", 1);
    w.keeps[0].1.band = Some("x".repeat(2000));
    w.start(0);
    assert_eq!((file(&w), w.place), (String::new(), Place::Starting));
}
