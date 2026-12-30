//! Network while an aircraft is near, with "2.4 GHz during video" off: nothing is searched for on 5 GHz, and no hotspot starts
//! there. With it on: `during_video.rs`. As in `network.rs` nothing touches the Wi-Fi of this
//! computer.

mod bench;
mod radio;

use std::fs;
use std::time::{Duration, Instant};

use bench::Bench;
use radio::{address, fake, faked, kill, log, new, tells, up, SIGNAL};
use tg_core::Phase;
use tg_plugin::Tone;

const SCANNING: &str = "wpa_state=SCANNING\n";
const WAITS: &str = "5 GHz locked: drone connected or flying";

/// Knows Attic (number 0) and Barn (1), both on `band`.
fn knows(name: &str, band: &str) -> Bench {
    let mut b = new(name);
    fake(&b, "STATUS", SCANNING);
    fake(&b, "SIGNAL_POLL", "RSSI=-50\nFREQUENCY=5180\n");
    for (key, value) in [
        ("mode", "join"),
        ("video_24", "off"),
        ("ssid", "Attic"),
        ("band", band),
        ("ssid_2", "Barn"),
    ] {
        b.core.set("network", key, value).unwrap();
    }
    b
}
/// What Home says of DJI's link.
fn aircraft(b: &Bench, linked: i32, armed: i32, lost: i32) {
    let text = format!("boot=abc\npid=5\nlinked={linked}\narmed={armed}\nlost={lost}\nat=100000\n");
    fs::write(b.dir.join("new"), text).unwrap();
    fs::rename(b.dir.join("new"), b.dir.join("run/radio/dji")).unwrap();
}
/// The user has answered for this loss.
fn answered(b: &Bench, boot: &str, lost: i32) {
    let text = format!("boot={boot}\nlost={lost}\n");
    fs::write(b.dir.join("new"), text).unwrap();
    fs::rename(b.dir.join("new"), b.dir.join("run/radio/answered")).unwrap();
}
fn connected(b: &Bench, id: u32) {
    let text = format!("wpa_state=COMPLETED\nid={id}\nfreq=5180\n");
    fake(b, "STATUS", &text);
}
fn some_time(b: &mut Bench, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    b.until("some time", |_| Instant::now() > end);
}
fn note(b: &Bench) -> String {
    b.core.view().next().unwrap().page.note.clone()
}
fn has(b: &Bench, line: &str) -> bool {
    log(b).iter().any(|l| l == line)
}
/// Everything it was told to look for.
fn searches(b: &Bench) -> Vec<String> {
    let all = log(b).into_iter();
    all.filter(|l| l.starts_with("SCAN")).collect()
}

#[test]
fn it_waits_and_says_why() {
    let mut b = knows("a-waits", "5 GHz");
    aircraft(&b, 1, -1, 0);
    b.on("network");
    b.until("told", |b| note(b) == WAITS);
    assert_eq!(b.status("network").tone, Tone::Warning);
    // longer than it has patience
    some_time(&mut b, 2500);
    assert_eq!(b.phase("network"), Phase::On);
    assert_eq!(faked(&b, "conf").matches("\ndisabled=1\n").count(), 2);
    assert!(searches(&b).is_empty(), "{:?}", log(&b));
    aircraft(&b, 0, 0, 0);
    b.until("it searches", |b| has(b, "SCAN"));
    assert!(has(&b, "ENABLE_NETWORK 0") && has(&b, "ENABLE_NETWORK 1"));
    connected(&b, 1);
    b.until("joined", |b| b.core.network().is_some());
    b.until("the note is gone", |b| note(b).is_empty());
}

#[test]
fn a_new_round_does_not_search_on_5_with_an_aircraft_near() {
    let mut b = knows("a-round", "5 GHz");
    b.core.set("network", "ssid_2", "").unwrap();
    fake(&b, "SIGNAL_POLL", "FREQUENCY=5180\n");
    fake(&b, "STATUS", "wpa_state=COMPLETED\nid=0\n");
    fake(&b, "lease", "");
    b.on("network");
    tells(&mut b, "No IP address");
    aircraft(&b, 1, 1, 0);
    let before = log(&b).len();
    let end = Instant::now() + Duration::from_millis(2500);
    b.until("some time", |_| Instant::now() > end);
    let since = log(&b).split_off(before);
    let on_5 = |l: &String| l.starts_with("ENABLE") || l == "SCAN" || l.contains("-5900");
    assert!(!since.iter().any(on_5), "{since:?}");
    aircraft(&b, 0, 0, 0);
    b.until("again", |b| {
        log(b)[before..].iter().any(|l| l == "ENABLE_NETWORK 0")
    });
}

#[test]
fn a_hotspot_on_5_waits() {
    let mut b = new("a-hotspot");
    b.core.set("network", "mode", "hotspot").unwrap();
    b.core.set("network", "hotspot_5g", "on").unwrap();
    b.core.set("network", "video_24", "off").unwrap();
    aircraft(&b, 1, 0, 0);
    b.on("network");
    b.until("told", |b| note(b) == WAITS);
    assert_eq!(b.status("network").tone, Tone::Warning);
    some_time(&mut b, 600);
    assert!(b.core.network().is_none() && faked(&b, "conf").is_empty());
    aircraft(&b, 0, 0, 0);
    up(&mut b);
    b.until("the note is gone", |b| note(b) != WAITS);
    // one that is up stays
    aircraft(&b, 1, 1, 0);
    some_time(&mut b, 600);
    assert!(b.core.network().is_some());
    b.off("network");
    // on 2.4 GHz it does not wait
    b.core.set("network", "hotspot_5g", "off").unwrap();
    b.core.switch("network", true);
    b.until("up", |b| b.core.network().is_some());
}

#[test]
fn until_home_has_spoken_the_first_minute_counts() {
    let mut b = knows("a-minute", "5 GHz");
    fs::write(b.dir.join("proc/uptime"), "12.50 40.00\n").unwrap();
    b.on("network");
    b.until("told", |b| note(b) == WAITS);
    some_time(&mut b, 600);
    assert!(searches(&b).is_empty());
    fs::write(b.dir.join("proc/uptime"), "61.00 90.00\n").unwrap();
    b.until("it searches", |b| has(b, "SCAN"));
}

#[test]
fn it_does_not_wait_without_its_program() {
    let mut b = knows("a-program", "5 GHz");
    aircraft(&b, 1, 0, 0);
    b.on("network");
    b.until("told", |b| note(b) == WAITS);
    kill(&faked(&b, "daemon"));
    b.fails("network", "Wi-Fi stopped");
}

#[test]
fn it_goes_on_with_2_4() {
    let mut b = knows("a-24", "2.4 GHz");
    aircraft(&b, 1, 1, 0);
    b.on("network");
    b.until("it searches", |b| !searches(b).is_empty());
    assert_eq!(faked(&b, "conf").matches("\ndisabled=1\n").count(), 0);
    fake(&b, "SIGNAL_POLL", SIGNAL);
    connected(&b, 0);
    b.until("joined", |b| b.core.network().is_some());
    for search in searches(&b) {
        assert!(search.starts_with("SCAN freq=2412,") && !search.contains(",5"));
    }
}

#[test]
fn one_that_may_be_on_5_too_waits() {
    let mut b = knows("a-both", "2.4 and 5 GHz");
    aircraft(&b, 1, 1, 0);
    b.on("network");
    b.until("told", |b| note(b) == WAITS);
    some_time(&mut b, 2500);
    assert_eq!(faked(&b, "conf").matches("\ndisabled=1\n").count(), 2);
    assert!(searches(&b).is_empty(), "{:?}", log(&b));
    aircraft(&b, 0, 0, 0);
    b.until("it searches", |b| has(b, "SCAN"));
}

#[test]
fn a_connection_stays_and_is_not_searched_for_again() {
    let mut b = knows("a-stays", "5 GHz");
    connected(&b, 1);
    up(&mut b);
    aircraft(&b, 1, 0, 0);
    b.until("held", |b| has(b, "STA_AUTOCONNECT 0"));
    assert!(has(&b, "DISABLE_NETWORK 0") && !has(&b, "DISABLE_NETWORK 1"));
    some_time(&mut b, 600);
    assert!(b.core.network().is_some());
    let before = searches(&b).len();
    fake(&b, "STATUS", SCANNING);
    b.until("given up", |b| b.core.network().is_none());
    b.until("told", |b| note(b) == WAITS);
    assert_eq!(b.phase("network"), Phase::On);
    assert!(has(&b, "DISABLE_NETWORK 1"));
    assert_eq!(searches(&b).len(), before);
    assert!(faked(&b, "address").is_empty());
    aircraft(&b, 0, 0, 0);
    b.until("it searches", |b| searches(b).len() > before);
    connected(&b, 1);
    b.until("back", |b| address(b) == "192.168.1.50");
    b.until("shown", |b| {
        b.status("network").detail.starts_with("Barn  ·  ")
    });
}

/// The chip leaves the band by itself: the way back would search on 5 GHz.
#[test]
fn one_that_leaves_5_is_not_brought_back_with_an_aircraft_near() {
    let mut b = knows("a-back", "5 GHz");
    let on = |b: &Bench, point: u32, frequency: u32| {
        let status = format!("wpa_state=COMPLETED\nid=1\nbssid=02:00:00:00:00:0{point}\n");
        fake(b, "SIGNAL_POLL", &format!("FREQUENCY={frequency}\n"));
        fake(b, "STATUS", &status);
    };
    on(&b, 1, 5180);
    up(&mut b);
    aircraft(&b, 1, 0, 0);
    b.until("held", |b| has(b, "STA_AUTOCONNECT 0"));
    on(&b, 2, 2437);
    b.until("given up", |b| b.core.network().is_none());
    assert!(!has(&b, "REASSOCIATE") && !has(&b, "DISCONNECT"));
    assert!(has(&b, "DISABLE_NETWORK 1"));
}

#[test]
fn one_lost_while_it_was_armed_is_still_flying() {
    let mut b = knows("a-lost", "5 GHz");
    aircraft(&b, 1, 1, 0);
    b.on("network");
    b.until("told", |b| note(b) == WAITS);
    aircraft(&b, 0, -1, 1);
    some_time(&mut b, 600);
    assert!(searches(&b).is_empty() && note(&b) == WAITS);
    // Home's time for it is over
    aircraft(&b, 0, -1, 0);
    b.until("it searches", |b| has(b, "SCAN"));
}

#[test]
fn a_lost_one_counts_until_the_user_answers() {
    let mut b = knows("a-answer", "5 GHz");
    aircraft(&b, 1, 0, 0);
    b.on("network");
    b.until("told", |b| note(b) == WAITS);
    // "disarmed" proves nothing
    aircraft(&b, 0, 0, 2);
    some_time(&mut b, 600);
    answered(&b, "abc", 1);
    some_time(&mut b, 600);
    answered(&b, "old", 2);
    some_time(&mut b, 600);
    assert!(searches(&b).is_empty() && note(&b) == WAITS);
    answered(&b, "abc", 2);
    b.until("it searches", |b| has(b, "SCAN"));
}

#[test]
fn the_last_words_of_djis_program_count() {
    let all = [
        "pid=6\nlinked=1\narmed=1\nlost=0\n",
        "pid=6\nlinked=1\narmed=0\nlost=0\n",
        "pid=6\nlinked=0\narmed=-1\nlost=1\n",
        "pid=5\nlinked=0\narmed=-1\nlost=1\n",
        "pid=5\nlinked=-1\narmed=0\nlost=1\n",
        "pid=5\nlinked=0\narmed=1\nlost=0\n",
        // Home has spoken, and does not know whether one is connected
        "pid=5\nlinked=-1\narmed=-1\nlost=0\n",
    ];
    // it has spoken, but the word is of no use: empty, cut off, or its program hangs since long
    let useless = [
        "",
        "boot=ab",
        "boot=abc\npid=5\nlinked=0\narmed=0\nlost=0\nat=50000\n",
    ];
    let all = all
        .iter()
        .map(|said| format!("boot=abc\n{said}at=100000\n"));
    for (n, said) in all.chain(useless.map(String::from)).enumerate() {
        let mut b = knows(&format!("a-last-{n}"), "5 GHz");
        fs::write(b.dir.join("run/radio/dji"), &said).unwrap();
        b.on("network");
        b.until("told", |b| note(b) == WAITS);
        some_time(&mut b, 600);
        assert!(searches(&b).is_empty(), "{said}");
        b.off("network");
    }
}

#[test]
fn not_known_is_as_before() {
    let all = [
        "boot=old\npid=5\nlinked=1\narmed=1\nlost=0\n",
        "boot=old\npid=5\nlinked=0\narmed=-1\nlost=1\n",
        "boot=abc\npid=6\nlinked=0\narmed=0\nlost=0\nat=100000\n",
        "boot=abc\npid=5\nlinked=0\narmed=-1\nlost=0\nat=100000\n",
    ];
    for (n, said) in all.iter().enumerate() {
        let mut b = knows(&format!("a-unknown-{n}"), "5 GHz");
        fs::write(b.dir.join("run/radio/dji"), said).unwrap();
        b.on("network");
        b.until("it searches", |b| has(b, "SCAN"));
        b.off("network");
    }
}

#[test]
fn a_receiver_that_sees_an_armed_aircraft_counts() {
    // the folders of mods/home/radio/radio.c, and DJI's own link
    let all = [
        "data/analog",
        "run/twotoz_analog",
        "run/fpvos",
        "run/open_ofdm",
        "run/a_fifth_one",
        "run/radio",
    ];
    for (n, folder) in all.iter().enumerate() {
        let mut b = knows(&format!("a-receiver-{n}"), "5 GHz");
        fs::create_dir_all(b.dir.join(folder)).unwrap();
        let flying = b.dir.join(folder).join("flying");
        fs::write(&flying, "").unwrap();
        if folder.contains("fifth") {
            // nobody said that it is a receiver: its note of this start does
            fs::write(flying.with_file_name("radio"), "abc\n").unwrap();
        }
        b.on("network");
        b.until("told", |b| note(b) == WAITS);
        assert!(searches(&b).is_empty(), "{folder}");
        fs::remove_file(flying).unwrap();
        b.until("it searches", |b| has(b, "SCAN"));
        b.off("network");
    }
}

#[test]
fn a_press_does_not_end_a_connection_for_a_search() {
    let mut b = knows("a-press", "5 GHz");
    connected(&b, 1);
    up(&mut b);
    b.until("shown", |b| {
        b.status("network").detail.starts_with("Barn  ·  ")
    });
    aircraft(&b, 1, 0, 0);
    assert!(b.core.press("network", "use-1"));
    b.until("told", |b| note(b) == WAITS);
    assert!(b.core.network().is_some());
}

#[test]
fn one_on_2_4_that_is_not_here_does_not_wait() {
    let mut b = knows("a-none", "2.4 GHz");
    b.core.set("network", "ssid_2", "").unwrap();
    aircraft(&b, 1, 1, 0);
    b.core.switch("network", true);
    let why = "Not connected. Check password and range";
    tells(&mut b, why);
    assert!(has(&b, "SCAN freq=2412-2484 passive=1"));
    assert!(searches(&b).iter().all(|s| !s.contains("-5900")));
}
