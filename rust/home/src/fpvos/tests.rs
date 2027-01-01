use std::fs;

use super::asks::{Asked, Asks, Wants};
use super::mirror::Rounds;
use super::reads::{letters, seen, trouble, On, Readings, TOO_HOT};
use super::{chooses, holds, pair, Holds};
use crate::home::Ground;
use crate::link::Said;
use crate::osd_signs::Signs;
use crate::testing::{Folder, Held};

const LINKED: &str = "linked=1\npairing=0\nchannel=15\nmhz=5839\nwidth=20\nmcs=5\nants=7\nlevels=-54,-70,-90,-\nquality=80\nkbps=24000\nfps=60\nlatency=21\npicture=1280x720@60\nlast=9990\nscreen=ours\narmed=1\nfc_armed=0\npower=100\nair_temp=61\nmodel=fpvOS VTX\nhud=0\nat=10000\n";

struct World {
    d: Folder,
    asks: Asks,
    mirror: Rounds,
    now: i64,
    lock: Option<Held>,
}

impl World {
    fn new(name: &str) -> Self {
        let d = Folder::new(name);
        for dir in ["run/radio", "run/menu", "run/fpvos", "config"] {
            fs::create_dir_all(d.path(dir)).unwrap();
        }
        let (asks, mirror) = (Asks::new(d.path("")), Rounds::new(d.as_ref(), "b1"));
        Self { d, asks, mirror, now: 10_000, lock: None }
    }

    fn want(&self, seq: u32, source: &str, channel: &str, up: bool) {
        self.put("run/radio/want", &format!("boot=b1\nseq={seq}\nsource={source}\nup={}\nchannel={channel}\nmhz=5839\n", i32::from(up)));
    }

    fn put(&self, name: &str, text: &str) {
        fs::write(self.d.path(name), text).unwrap();
    }

    fn get(&self, name: &str) -> String {
        fs::read_to_string(self.d.path(name)).unwrap_or_default()
    }

    fn is(&self, name: &str) -> bool {
        self.d.path(name).exists()
    }

    fn remove(&self, name: &str) {
        fs::remove_file(self.d.path(name)).unwrap();
    }

    /// `who`: what the lock's holder writes into it
    fn hold(&mut self, who: &str) {
        self.lock = Some(Held::new(&self.d.path("run/fpvos/view.lock")));
        self.put("run/fpvos/view.lock", who);
    }

    fn step_on(&mut self, ground: Ground) {
        self.asks.step("b1", || ground, self.now);
    }

    fn step(&mut self) {
        self.step_on(Ground::Free);
    }

    /// The launch requests, which core.menu takes away
    fn launched(&self) -> Vec<String> {
        let files = fs::read_dir(self.d.path("run/menu")).unwrap().map(|f| f.unwrap().path()).collect::<Vec<_>>();
        files.iter().map(|f| (fs::read_to_string(f).unwrap(), fs::remove_file(f).unwrap()).0).collect()
    }

    fn round(&mut self, readings: &str) {
        self.put("run/fpvos/readings", readings);
        self.mirror.round(self.now);
    }
}

fn why(seq: u32, why: &str) -> String {
    format!("seq={seq}\nsource=fpvos\nwhy={why}\n")
}

#[test]
fn starts_and_ends_as_wanted() {
    let mut w = World::new("fpvos-starts");
    w.put("run/fpvos/status", "tone=red\nvalue=Failed\ndetail=an old one\n");
    fs::create_dir_all(w.d.path("data/fpvos")).unwrap();
    w.put("data/fpvos/fpvos.conf", "channel=15\nother=1\n");
    w.want(3, "fpvos", "CH 24", false);
    w.step();
    assert_eq!(w.launched(), ["fpvos --last\n"]);
    assert_eq!(w.get("data/fpvos/fpvos.conf"), "channel=24\nother=1\n");
    assert!(!w.is("run/fpvos/status") && !w.asks.settles("b1"));
    w.step();
    assert!(w.launched().is_empty(), "once for each request");

    w.hold("");
    w.want(3, "fpvos", "CH 24", true);
    w.step();
    // another channel: the session moves the air unit itself
    w.want(4, "fpvos", "CH 25", false);
    w.step();
    assert_eq!(w.get("data/fpvos/fpvos.conf"), "channel=25\nother=1\n");
    assert!(w.launched().is_empty() && !w.is("run/fpvos/leave"));

    w.want(5, "none", "", false);
    w.step();
    assert!(w.is("run/fpvos/leave"));
    w.remove("run/fpvos/leave");
    w.now += 1000;
    w.step();
    assert!(!w.is("run/fpvos/leave"), "not told twice in five seconds");
    w.now += 4000;
    w.step();
    assert!(w.is("run/fpvos/leave"), "but after them");
    w.lock = None;
    w.step();
    assert!(!w.is("run/fpvos/leave") && !w.asks.settles("b1") && !w.is("run/radio/left"));
}

#[test]
fn says_why_it_does_not_start() {
    let mut w = World::new("fpvos-why");
    w.want(3, "fpvos", "CH 16", false);
    w.step();
    assert_eq!(w.get("run/radio/why"), why(3, "Channel not in fpvOS"));
    w.put("run/radio/flying", "");
    w.want(4, "fpvos", "CH 15", false);
    w.step();
    assert_eq!(w.get("run/radio/why"), why(4, "Not available: drone armed"));
    assert!(w.launched().is_empty());
    w.remove("run/radio/flying");
    w.want(5, "fpvos", "CH 15", false);
    w.step();
    w.put("run/fpvos/status", "tone=red\nvalue=Not started\ndetail=OpenOFDM has the radio\nshort=Refused\n");
    assert!(w.asks.settles("b1") && !w.asks.settles("b1"));
    assert_eq!(w.get("run/radio/why"), why(5, "OpenOFDM has the radio"));
}

#[test]
fn a_refused_channel_does_not_end_it() {
    let mut w = World::new("fpvos-stays");
    w.want(3, "fpvos", "CH 15", true);
    w.hold("");
    w.step();
    w.want(4, "fpvos", "CH 16", false);
    w.step();
    assert_eq!(w.get("run/radio/why"), "seq=4\nsource=fpvos\nstays=1\nwhy=Channel not in fpvOS\n");
    assert!(!w.is("run/fpvos/leave") && w.launched().is_empty());
    // that is no reason for its end: when it fails later under the same request, that is said
    w.lock = None;
    w.put("run/fpvos/status", "tone=red\nvalue=Failed\ndetail=Screen error\n");
    assert!(w.asks.settles("b1") && !w.asks.settles("b1"));
    assert_eq!(w.get("run/radio/why"), why(4, "Screen error"));
}

#[test]
fn an_old_reason_is_not_the_new_requests() {
    let mut w = World::new("fpvos-old-reason");
    w.put("run/fpvos/status", "tone=red\nvalue=Failed\ndetail=an old one\n");
    w.want(9, "fpvos", "CH 15", false);
    assert!(!w.asks.settles("b1") && !w.is("run/radio/why"));
    w.step();
    assert!(!w.asks.settles("b1") && !w.is("run/radio/why"));
}

#[test]
fn a_session_that_the_user_ended_has_left() {
    let mut w = World::new("fpvos-left");
    w.want(3, "fpvos", "CH 15", true);
    w.hold("");
    w.step();
    assert!(!w.asks.settles("b1"));
    w.lock = None;
    // killed: its note is still there, and Home starts it again
    w.put("run/fpvos/radio", "b1\n");
    assert!(!w.asks.settles("b1") && !w.is("run/radio/left"));
    w.remove("run/fpvos/radio");
    assert!(w.asks.settles("b1") && w.get("run/radio/left").starts_with("fpvos"));
    assert!(!w.asks.settles("b1"));
}

#[test]
fn goes_on_after_home_was_started_again() {
    let mut w = World::new("fpvos-goes-on");
    w.hold("");
    w.want(8, "fpvos", "CH 15", true);
    w.step();
    assert!(w.launched().is_empty() && !w.is("run/fpvos/leave"));
}

#[test]
fn looks_only_while_djis_radio_is_free() {
    let mut w = World::new("fpvos-look");
    for (seq, ground, said) in [
        (1, Ground::Linked, "Not available: DJI drone connected"),
        (2, Ground::Lost, "DJI drone: connection lost"),
        (3, Ground::Unknown, "DJI drone status unknown"),
    ] {
        w.want(seq, "fpvos", "probe", false);
        w.step_on(ground);
        assert_eq!(w.get("run/radio/why"), why(seq, said));
    }
    assert!(w.launched().is_empty());
    w.want(7, "fpvos", "probe", false);
    w.step();
    assert_eq!(w.launched(), ["fpvos --look 7\n"]);
    w.hold("look\n");
    w.step();
    assert!(!w.is("run/fpvos/leave"));
    w.put("run/fpvos/seen", "boot=b1 seq=7\nseen id=ab12 channel=15 mhz=5839 age_ms=40 state=free\nend=ok listened_ms=900\n");
    w.step();
    assert_eq!(
        w.get("run/radio/seen"),
        "boot=b1 seq=7 source=fpvos\nseen id=ab12 channel=CH 15 mhz=5839 dbm=- age_ms=40 state=free name=\nend=ok listened_ms=900\n"
    );
    // a drone was switched on meanwhile
    w.step_on(Ground::Unknown);
    assert!(!w.is("run/fpvos/leave"), "DJI's radio is ours: it cannot say anything");
    w.put("run/radio/flying", "");
    w.step();
    assert!(w.is("run/fpvos/leave"));
    w.remove("run/fpvos/leave");
    w.remove("run/radio/flying");
    // a session instead: the look has to end first
    w.want(8, "fpvos", "CH 15", false);
    w.now += 5000;
    w.step();
    assert!(w.is("run/fpvos/leave") && w.launched().is_empty());
    w.lock = None;
    w.step();
    assert_eq!(w.launched(), ["fpvos --last\n"]);
    assert!(!w.is("run/fpvos/leave") && !w.is("run/fpvos/seen"));
}

/// The session waits until the goggles are cool, and no receiver draws then: Home says why there is no picture, whichever HUD was there
#[test]
fn the_radio_is_paused_while_the_goggles_are_hot() {
    let heat = include_str!("../../../../forks/fpvos/service/fpvos_session_heat.h");
    assert!(heat.contains(&format!("fpvos_session_status(\"amber\", \"{TOO_HOT}\", ")), "as the session says it");
    for hud in ["", "hud=1\n"] {
        let mut w = World::new("fpvos-hot");
        w.want(3, "fpvos", "CH 15", true);
        w.hold("");
        w.put("run/fpvos/status", "tone=green\nvalue=Linked\ndetail=\n");
        w.round(&LINKED.replace("fc_armed=0\n", &format!("fc_armed=0\n{hud}")));
        let has = |w: &World| w.is("run/radio/signs") && w.get("run/radio/signs").contains("\nwarn=Radio paused: high temperature\n");
        assert!(!has(&w));
        w.put("run/fpvos/status", &format!("tone=amber\nvalue={TOO_HOT}\ndetail=Waiting\n"));
        // the receiver still runs: nothing is paused
        w.round(&LINKED.replace("fc_armed=0\n", &format!("fc_armed=0\n{hud}")));
        assert!(!has(&w));
        // its last readings get old
        w.now += 3000;
        w.mirror.round(w.now);
        assert!(has(&w), "{hud:?}");
        assert!(Signs::parse(&w.get("run/radio/signs")).unwrap().warn == ["Radio paused: high temperature"]);
        w.put("run/fpvos/status", "tone=amber\nvalue=Starting\ndetail=\n");
        w.now += 100;
        w.mirror.round(w.now);
        assert!(!has(&w), "{hud:?}");
    }
}

#[test]
fn the_search_for_drones_is_none_of_ours() {
    let mut w = World::new("fpvos-drones");
    w.hold("look drones\n");
    assert_eq!(holds(&w.d.path("run/fpvos")), Holds::Listens);
    w.want(3, "none", "", false);
    w.step();
    w.round(LINKED);
    assert!(!w.is("run/fpvos/leave") && !w.is("run/fpvos/front") && !w.is("run/radio/signs"));
}

#[test]
fn its_readings_are_homes_signs() {
    let mut w = World::new("fpvos-signs");
    w.want(3, "fpvos", "CH 15", true);
    w.put("run/radio/strip", "up=1\nbattery=1\nrecording=0\nat=9900\n");
    w.hold("");
    w.round(LINKED);
    let signs = w.get("run/radio/signs");
    assert_eq!(signs, "source=fpvos\nchannel=CH 15\nants=13\nbars=0,0,4,2\ndb=-54\npicture=720p60\nkbps=24000\nlatency=21\nheat=61\nloss=10\nat=10000\n");
    assert!(Signs::parse(&signs).is_some());
    assert_eq!(w.get("run/radio/status"), "source=fpvos\nchannel=CH 15\nmhz=5839\nvideo=1\nsignal=4\narmed=0\nat=10000\n");
    assert_eq!(Said::parse(&w.get("run/radio/status")).channel, "CH 15");
    assert_eq!(w.get("run/fpvos/front"), "readings=1\nsigns=1\nbattery=1\nrec=0\nrecorder=1\nkeys=1\nagain=1\nosd=3\nat=10000\n");

    // for a pilot with two hot things: which one it is
    for (says, is) in
        [("Drone VTX hot: 88 C", "Drone VTX hot: 88 °C"), ("Drone VTX hot: 96 C, low power", "Drone VTX hot: 96 °C, low power"), ("Air 2 CH", "Air 2 CH")]
    {
        w.round(&LINKED.replace("fc_armed=0\n", &format!("fc_armed=0\nwarn={says}\n")));
        assert!(w.get("run/radio/signs").contains(&format!("\nwarn={is}\n")), "{}", w.get("run/radio/signs"));
    }

    // "armed" alone was concluded, from its power or the text on its picture: that is not said on
    w.round(&LINKED.replace("fc_armed=0\n", ""));
    assert!(!w.get("run/radio/status").contains("armed="));

    // the setting "OSD timeout", at once
    std::fs::create_dir_all(w.d.path("data/home")).unwrap();
    for (text, said) in [("timeout=off\n", "osd=off\n"), ("timeout=10\n", "osd=10\n"), ("timeout=x\n", "osd=3\n"), ("timeout=5\n", "osd=5\n")] {
        w.put("data/home/osd", text);
        w.round(LINKED);
        assert!(w.get("run/fpvos/front").contains(said), "{text}");
    }

    // the picture is lost: it is said at once, and how long ago it came
    w.now = 10_600;
    w.round(&LINKED.replace("at=10000", "at=10600"));
    assert!(w.get("run/radio/status").contains("\nvideo=0\n") && w.get("run/radio/signs").contains("\nlost=9990\n"));

    // its receiver hangs, or starts again: the strip stays, without numbers
    w.now = 14_000;
    w.mirror.round(w.now);
    assert_eq!(w.get("run/radio/signs"), "source=fpvos\nchannel=CH 15\nlost=9990\nat=14000\n");
    assert!(w.get("run/fpvos/front").contains("signs=0\n"), "Home's strip is too old by now");
    // whether a picture comes nobody knows then: a held Back has to ask before it stops
    assert_eq!(w.get("run/radio/status"), "source=fpvos\nchannel=CH 15\nmhz=5839\nat=14000\n");

    w.lock = None;
    w.want(4, "none", "", false);
    w.mirror.round(w.now);
    for name in ["run/radio/signs", "run/radio/status", "run/fpvos/front"] {
        assert!(!w.is(name), "{name}");
    }
}

#[test]
fn never_both_huds() {
    let mut w = World::new("fpvos-hud");
    w.want(3, "fpvos", "CH 15", true);
    w.put("run/radio/strip", "up=1\nbattery=1\nrecording=1\nat=9900\n");
    w.hold("");
    w.round(LINKED);
    assert!(w.is("run/radio/signs"));
    w.round(&LINKED.replace("hud=0", "hud=1"));
    assert!(!w.is("run/radio/signs") && w.is("run/radio/status"));
    assert!(w.get("run/fpvos/front").starts_with("readings=1\nsigns=0\nbattery=0\nrec=0\n"));
    // it failed: ours are back
    w.round(LINKED);
    assert!(w.is("run/radio/signs") && w.get("run/fpvos/front").contains("signs=1\n"));
}

#[test]
fn anothers_files_stay() {
    let mut w = World::new("fpvos-others");
    w.want(3, "fpvos", "CH 15", true);
    w.hold("");
    w.round(LINKED);
    w.lock = None;
    w.put("run/radio/status", "source=analog\nchannel=R1\nat=1\n");
    w.want(4, "analog", "R1", false);
    w.mirror.round(w.now);
    assert!(w.is("run/radio/status") && !w.is("run/radio/signs"));
}

#[test]
fn a_killed_one_keeps_its_radio_only_while_it_is_wanted() {
    let mut w = World::new("fpvos-killed");
    w.want(3, "fpvos", "CH 15", true);
    w.hold("");
    w.round(LINKED);
    w.lock = None;
    w.now += 1000;
    w.mirror.round(w.now);
    assert!(w.get("run/fpvos/front").contains("signs=0\n") && w.get("run/fpvos/front").contains("again=1\n"));
    w.want(4, "none", "", false);
    w.mirror.round(w.now);
    assert!(!w.is("run/fpvos/front"));
}

#[test]
fn on_another_channel_than_the_chosen_one() {
    let mut w = World::new("fpvos-channel");
    w.want(3, "fpvos", "CH 24", true);
    w.hold("");
    w.round(LINKED);
    assert!(w.get("run/radio/signs").contains("channel=CH 24\n") && w.get("run/radio/signs").contains("\nnote=On CH 15\n"));
    // the wanted one: Home would take another for its answer to the request
    assert!(w.get("run/radio/status").contains("channel=CH 24\n"));
}

#[test]
fn asks_for_the_button_until_the_air_unit_was_taken() {
    let mut w = World::new("fpvos-pairing");
    w.want(3, "fpvos", "CH 15", true);
    w.hold("");
    w.round("linked=0\npairing=1\nchannel=15\nmhz=5839\nat=10000\n");
    assert!(w.get("run/radio/signs").contains("\nnote=Press pairing button\n"));
    assert!(w.get("run/radio/status").contains("video=0\n") && !w.get("run/radio/status").contains("armed="));
    // taken: pairing=1 stays there as long as this receiver runs
    w.round(&LINKED.replace("pairing=0", "pairing=1"));
    assert!(!w.get("run/radio/signs").contains("note="));
}

#[test]
fn gives_the_screen_to_a_recording() {
    let mut w = World::new("fpvos-pause");
    w.want(3, "fpvos", "CH 15", true);
    w.hold("");
    w.round(LINKED);
    let _list = Held::new(&w.d.path("run/fpvos/list.lock"));
    w.round(LINKED);
    assert!(!w.is("run/radio/paused"), "not without the setting");
    w.put("config/pause_for_recordings", "");
    w.round(LINKED);
    assert_eq!(w.get("run/fpvos/lend"), "1");
    assert!(!w.is("run/radio/paused"), "it has not answered");
    w.put("run/fpvos/screen", "lent 1\n");
    w.round(LINKED);
    assert_eq!(w.get("run/radio/paused"), "boot=b1\nsource=fpvos\nstate=paused\narmed=no\n");
    assert!(w.get("run/radio/signs").contains("\naway=1\n"));
    w.round(&LINKED.replace("fc_armed=0", "fc_armed=1"));
    assert_eq!(w.get("run/radio/paused"), "boot=b1\nsource=fpvos\nstate=back\narmed=yes\nwhy=Not available: drone armed\n");
    assert!(!super::is_held(&w.d.path("run/fpvos/lend")), "the picture is back while it is armed");
    drop(_list);
    w.round(LINKED);
    assert!(!w.is("run/radio/paused"));

    let _list = Held::new(&w.d.path("run/fpvos/list.lock"));
    w.round(LINKED);
    w.put("run/fpvos/screen", "kept 1\n");
    w.round(LINKED);
    assert!(!w.is("run/radio/paused"), "the answer to an earlier one");
    w.put("run/fpvos/screen", "kept 2\n");
    w.round(LINKED);
    assert!(w.get("run/radio/paused").ends_with("state=no\narmed=no\nwhy=The screen cannot be given now\n"));
}

#[test]
fn half_a_file_says_nothing() {
    assert!(Readings::parse(LINKED).is_some());
    assert_eq!(Readings::parse(&LINKED[..LINKED.len() - 1]), None);
    assert_eq!(Readings::parse(&LINKED[..LINKED.find("hud=").unwrap()]), None);
    assert_eq!(seen("boot=b1 seq=7\nseen id=1 channel=15 mhz=5839 age_ms=4 state=free\n", "b1", 7), None);
    assert_eq!(seen("boot=b1 seq=6\nend=nothing listened_ms=9\n", "b1", 7), None);
    assert_eq!(trouble("tone=green\nvalue=Running\ndetail=x\n"), None);
    assert_eq!(trouble("tone=red\nvalue=Failed\ndetail=\n"), Some("Failed"));
    let osd = letters(b"at=5 cols=2 rows=1\nA\0B\x01").unwrap();
    assert_eq!(osd, b"source=fpvos at=5 cols=2 rows=1 fc=\nA\0B\x01");
    assert_eq!(letters(b"at=5 cols=2 rows=1\nA\0B"), None);
}

#[test]
fn the_loss_is_the_one_its_quality_was_made_of() {
    for (quality, loss) in [(100, 0), (90, 5), (80, 10), (55, 50), (20, 200), (1, 1000)] {
        let said = Readings::parse(&LINKED.replace("quality=80", &format!("quality={quality}"))).unwrap();
        let on = On { channel: "CH 15", mhz: 5839, said: Some(&said), last: None, away: false, is_hot: false };
        assert!(on.signs().contains(&format!("\nloss={loss}\n")), "{quality}: {}", on.signs());
    }
}

#[test]
fn small_words_for_it() {
    let w = World::new("fpvos_words");
    pair(w.d.as_ref()).unwrap();
    assert_eq!(w.get("run/fpvos/pair"), "1");
    fs::remove_dir_all(w.d.path("run/fpvos")).unwrap();
    // nobody had made the folder yet
    chooses(w.d.as_ref(), 4711).unwrap();
    assert_eq!(w.get("run/fpvos/chooser"), "4711\n");
}

/// The same cases as fpvOS' own reader has (test/fpvos_session_test.c there)
#[test]
fn reads_a_request_as_fpvos_does() {
    let w = World::new("fpvos-cases");
    let (mut cases, mut wrong) = (0, Vec::new());
    for line in include_str!("../../../../forks/fpvos/test/by_home_want.txt").lines().filter(|l| !l.starts_with('#')) {
        let (is, text) = (line.get(..5).unwrap_or(line).trim(), line.get(6..).unwrap_or_default().replace("\\n", "\n"));
        w.put("run/radio/want", &text);
        let reads = match Wants::default().read(&w.d.path(""), "b1") {
            None => "not",
            Some(Asked::Another) => "other",
            Some(Asked::Ours(want)) if want.looks() => "look",
            Some(Asked::Ours(_)) => "ours",
        };
        cases += 1;
        if reads != is {
            wrong.push(format!("{reads}, not {line}"));
        }
        assert!(Wants::default().read(&w.d.path(""), "").is_none(), "this start is not known: {line}");
    }
    assert!(cases >= 25 && wrong.is_empty(), "{cases} cases, {wrong:#?}");
}

const NOT_WHOLE: [&str; 6] = [
    "",
    "boot=b1\nseq=4\nsou",
    "boot=b1\nseq=4\nsource=none\nup=0\nchannel=\n",
    "boot=b0\nseq=4\nsource=none\nup=0\nchannel=\nmhz=0\n",
    "boot=b1\nseq=0\nsource=none\nup=0\nchannel=\nmhz=0\n",
    "\0\0\0\0",
];

/// Only a whole request for another one, or for none, ends a flight's picture
#[test]
fn what_is_no_request_ends_nothing() {
    let mut w = World::new("fpvos-not-whole");
    w.want(3, "fpvos", "CH 15", true);
    w.hold("session\n");
    w.step();
    w.round(LINKED);
    assert!(w.is("run/fpvos/front") && w.is("run/radio/status"));
    let goes_on = |w: &mut World, what: &str| {
        w.now += 60_000;
        w.remove("run/radio/status");
        w.step();
        w.round(&format!("{LINKED}at={}\n", w.now));
        assert!(!w.is("run/fpvos/leave"), "told to end: {what}");
        assert!(w.is("run/fpvos/front") && w.is("run/radio/status"), "its signs went: {what}");
        assert!(w.launched().is_empty(), "started: {what}");
    };
    for text in NOT_WHOLE {
        w.put("run/radio/want", text);
        goes_on(&mut w, text);
    }
    w.remove("run/radio/want");
    goes_on(&mut w, "no file");
    fs::create_dir(w.d.path("run/radio/want")).unwrap();
    goes_on(&mut w, "it cannot be read");
    fs::remove_dir(w.d.path("run/radio/want")).unwrap();
    w.asks.step("", || Ground::Free, w.now);
    assert!(!w.is("run/fpvos/leave"), "this start is not known");
    // an old, longer one stands behind it
    w.put("run/radio/want", "boot=b1\nseq=4\nsource=none\nup=0\nchannel=\nmhz=0\nsource=fpvos\nmhz=5839\n");
    w.step();
    w.round(LINKED);
    assert!(w.is("run/fpvos/leave") && !w.is("run/fpvos/front"));
}

/// And a Home that was started again, and has read none before, neither starts nor ends one
#[test]
fn a_new_home_that_cannot_read_the_request_waits() {
    for (i, text) in NOT_WHOLE.into_iter().enumerate() {
        let mut w = World::new(&format!("fpvos-new-home-{i}"));
        w.put("run/radio/want", text);
        w.step();
        assert!(w.launched().is_empty() && !w.asks.settles("b1"));
        w.hold("session\n");
        w.step();
        w.round(LINKED);
        assert!(!w.is("run/fpvos/leave") && !w.is("run/radio/why") && !w.is("run/radio/left"), "{text}");
    }
}

/// One that was told to end by a whole request is told again, also when the file is gone since
#[test]
fn a_whole_none_stands_too() {
    let mut w = World::new("fpvos-none-stands");
    w.want(4, "none", "", false);
    w.hold("session\n");
    w.step();
    assert!(w.is("run/fpvos/leave"));
    w.remove("run/fpvos/leave");
    w.remove("run/radio/want");
    w.now += 6_000;
    w.step();
    assert!(w.is("run/fpvos/leave"));
}
