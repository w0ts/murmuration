//! The hotspot's channel "Automatic". As in `network.rs` nothing touches the Wi-Fi of this computer.

use std::fs;
use std::time::{Duration, Instant};

use crate::bench::Bench;
use crate::radio::{fake, faked, log, new, up};

const SCAN: &str =
    "iw dev wlan0 scan freq 2412 2417 2422 2427 2432 2437 2442 2447 2452 2457 2462 2467 2472";
/// A strong one on channel 6: 1 is free.
const ON_6: &str =
    "BSS 02:00:00:00:00:01(on wlan0)\n\tfreq: 2437\n\tsignal: -40.00 dBm\n\tSSID: Attic\n";
const FREE: &str = "linked=0\narmed=0\nlost=0";

/// Set to "Automatic", with 9 as the fixed one. DJI's link has nothing.
fn automatic(name: &str) -> Bench {
    let mut b = new(name);
    for (key, value) in [("channel", "9"), ("channel_choice", "Automatic")] {
        b.core.set("network", key, value).unwrap();
    }
    fake(&b, "scan", ON_6);
    fake(&b, "getprop", "stopped\n");
    dji(&b, FREE);
    b
}
fn dji(b: &Bench, text: &str) {
    says(b, "dji", &format!("pid=5\n{text}\nat=100000\n"));
}
fn says(b: &Bench, file: &str, text: &str) {
    fs::write(b.dir.join("new"), format!("boot=abc\n{text}")).unwrap();
    fs::rename(b.dir.join("new"), b.dir.join("run/radio").join(file)).unwrap();
}
fn channel(b: &Bench) -> i32 {
    let conf = faked(b, "conf");
    let line = conf.lines().find_map(|l| l.strip_prefix("channel="));
    line.unwrap().parse().unwrap()
}
fn scans(b: &Bench) -> usize {
    log(b).iter().filter(|l| *l == SCAN).count()
}
/// The row "Channel".
fn shows(b: &mut Bench, state: &str) {
    b.until(state, |b| {
        let page = b.core.view().next().unwrap().page.clone();
        page.rows
            .iter()
            .any(|r| r.id == "channel" && r.state == state)
    });
}

#[test]
fn the_least_disturbed_channel_before_hostapd_starts() {
    let mut b = automatic("a-scan");
    up(&mut b);
    assert_eq!(channel(&b), 1);
    let steps = [
        "ip link set wlan0 up",
        SCAN,
        "getprop init.svc.dji_gfsk_agent",
        "ip addr flush dev wlan0",
    ];
    assert_eq!(log(&b)[..4], steps);
    shows(&mut b, "Automatic");
    // it is never moved while it runs
    fake(&b, "scan", "");
    assert_eq!(scans(&b), 1);
}

#[test]
fn fixed_as_delivered_and_then_nothing_is_searched() {
    let mut b = new("a-fixed");
    dji(&b, FREE);
    up(&mut b);
    assert_eq!((channel(&b), scans(&b)), (6, 0));
    b.off("network");
    // on 5 GHz the choice for 2.4 GHz changes nothing
    for (key, value) in [("channel_choice", "Automatic"), ("hotspot_5g", "on")] {
        b.core.set("network", key, value).unwrap();
    }
    up(&mut b);
    assert_eq!((channel(&b), scans(&b)), (36, 0));
}

#[test]
fn no_scan_beside_a_drone_or_a_receiver() {
    let busy = "Fixed: drone or receiver active";
    for (name, said, want, state) in [
        (
            "a-linked",
            "linked=1\narmed=0\nlost=0\nlosses=0",
            "none",
            busy,
        ),
        ("a-armed", "linked=0\narmed=1\nlost=0", "none", busy),
        ("a-lost", "linked=0\narmed=0\nlost=1\naloft=1", "none", busy),
        ("a-wanted", FREE, "analog", busy),
        (
            "a-unknown",
            "linked=-1\narmed=-1\nlost=0",
            "none",
            "Fixed: DJI link not known",
        ),
    ] {
        let mut b = automatic(name);
        dji(&b, said);
        says(&b, "want", &format!("seq=1\nsource={want}\nup=0\n"));
        up(&mut b);
        assert_eq!((channel(&b), scans(&b)), (9, 0), "{name}");
        shows(&mut b, state);
    }
}

#[test]
fn a_video_that_begins_ends_the_scan() {
    let mut b = automatic("a-ends");
    fake(&b, "scan-takes", "60000");
    b.core.switch("network", true);
    b.until("it scans", |b| scans(b) == 1);
    let began = Instant::now();
    says(&b, "want", "seq=1\nsource=analog\nup=0\n");
    b.until("up", |b| b.core.network().is_some());
    assert!(
        began.elapsed() < Duration::from_secs(4),
        "not after its 5 s"
    );
    assert_eq!(channel(&b), 9);
    let all = log(&b);
    let at = all.iter().position(|l| l == SCAN).unwrap();
    assert_eq!(
        all[at + 1],
        "ip link set wlan0 down",
        "nothing of it goes on"
    );
    shows(&mut b, "Fixed: drone or receiver active");
}

#[test]
fn a_scan_that_fails_keeps_no_hotspot_away() {
    // `once`: the interface does not go up for the scan
    for (name, fails) in [("a-fails", "iw.fails"), ("a-up", "ip.up.once")] {
        let mut b = automatic(name);
        fake(&b, fails, "");
        up(&mut b);
        assert_eq!(channel(&b), 9, "{name}");
        shows(&mut b, "Fixed: scan failed");
        let starts = log(&b).iter().filter(|l| l.starts_with("hostapd")).count();
        assert_eq!(starts, 1, "{name}: at the first try");
    }
}

#[test]
fn beside_backpack_there_is_nothing_to_choose() {
    let mut b = automatic("a-beside");
    fs::create_dir_all(b.dir.join("run/backpack")).unwrap();
    fs::create_dir(b.dir.join("proc/88")).unwrap();
    let state = b.dir.join("run/backpack/backpack.state");
    fs::write(state, "pid=88\nstart=5\n").unwrap();
    fake(&b, "scan", &ON_6.replace("2437", "2412"));
    up(&mut b);
    assert_eq!((channel(&b), scans(&b)), (1, 0));
    shows(&mut b, "Fixed: ELRS Backpack");
}

/// Its wpa_supplicant runs.
fn dji_takes_it(b: &Bench) {
    fs::write(b.dir.join("proc/5/comm"), "wpa_supplicant\n").unwrap();
    fs::write(b.dir.join("proc/5/stat"), "5 (wpa_supplicant) S 1\n").unwrap();
}

#[test]
fn djis_wifi_that_comes_during_the_scan_is_left_alone() {
    let mut b = automatic("a-taken");
    fake(&b, "scan-takes", "1000");
    b.core.switch("network", true);
    b.until("it scans", |b| scans(b) == 1);
    dji_takes_it(&b);
    b.fails("network", "Wi-Fi is on");
    let all = log(&b);
    let at = all.iter().position(|l| l == SCAN).unwrap();
    let touches = |l: &&String| l.starts_with("ip ") || l.starts_with("hostapd");
    let after: Vec<_> = all[at + 1..].iter().filter(touches).collect();
    assert!(after.is_empty(), "{after:?}");
}

#[test]
fn djis_wifi_that_comes_before_homes_first_word_is_left_alone() {
    let mut b = automatic("a-taken-early");
    fs::remove_file(b.dir.join("run/radio/dji")).unwrap();
    fs::write(b.dir.join("proc/uptime"), "20.00 20.00\n").unwrap();
    b.core.switch("network", true);
    b.until("it waits", |b| {
        b.status("network").text == "Starting the hotspot"
    });
    std::thread::sleep(Duration::from_millis(500));
    let before = log(&b).len();
    dji_takes_it(&b);
    dji(&b, FREE);
    b.fails("network", "Wi-Fi is on");
    assert_eq!((scans(&b), log(&b).len()), (0, before));
}
