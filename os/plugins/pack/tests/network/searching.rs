//! How the Wi-Fi searches for the networks it knows. As in `network.rs` nothing touches the Wi-Fi of this computer.

use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::bench::Bench;
use crate::radio::{fake, faked, log, new, says, tells, SIGNAL};

const SCANNING: &str = "wpa_state=SCANNING\n";
const HEARD: &str = "aa\t5320\t-61\t[WPA2]\tHome\nbb\t2412\t-55\t[WPA2]\tHome\n";
const ONLY_5: &str = "aa\t5320\t-61\t[WPA2]\tHome\ncc\t5640\t-64\t[WPA2]\tHome\n";
const EVERYWHERE: &str = "SCAN freq=2412-2484,4900-5900 passive=1";

/// Is on, knows "Home", and is not connected.
fn searches(name: &str, results: &str) -> Bench {
    let mut b = new(name);
    fake(&b, "STATUS", SCANNING);
    fake(&b, "SIGNAL_POLL", SIGNAL);
    fake(&b, "SCAN_RESULTS", results);
    for (key, value) in [("mode", "join"), ("ssid", "Home"), ("psk", "secret12")] {
        b.core.set("network", key, value).unwrap();
    }
    b.core.switch("network", true);
    b.until("it searches", |b| !log(b).is_empty());
    b
}
fn page(b: &Bench) -> &tg_plugin::Page {
    b.core.view().next().unwrap().page
}
/// The page is a message of its own, after the status: the core may have read only that one.
fn first_row(b: &mut Bench, id: &str) {
    b.until(id, |b| page(b).rows.first().is_some_and(|r| r.id == id));
}
fn times(b: &Bench, line: &str) -> usize {
    log(b).iter().filter(|l| *l == line).count()
}
fn some_time(b: &mut Bench, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        b.core.step();
        sleep(Duration::from_millis(5));
    }
}

/// wpa_supplicant scans by itself, too, and then takes no other scan.
#[test]
fn a_refused_scan_is_asked_for_again() {
    let mut b = searches("s-busy", "");
    fake(&b, "SCAN", "FAIL-BUSY\n");
    b.until("asked again and again", |b| times(b, "SCAN") > 5);
    assert_eq!(times(&b, EVERYWHERE), 0, "none was taken");
    fake(&b, "SCAN", "OK\n");
    b.until("the others follow", |b| times(b, EVERYWHERE) > 0);
}

/// An access point that steers to 5 GHz does not answer each time.
#[test]
fn a_round_has_several_scans_of_the_band() {
    let mut b = searches("s-often", "");
    b.until("everywhere", |b| times(b, EVERYWHERE) == 1);
    let before = times(&b, "SCAN");
    assert!(before >= 2, "{before}");
    b.until("the next round", |b| times(b, EVERYWHERE) == 2);
    assert!(times(&b, "SCAN") >= before + 3);
}

#[test]
fn one_that_is_heard_and_not_joined_is_tried_again() {
    let mut b = searches("s-heard", HEARD);
    b.until("tried", |b| times(b, "ENABLE_NETWORK 0") > 0);
    let all = log(&b);
    let at = all.iter().position(|l| l == "DISABLE_NETWORK 0").unwrap();
    assert_eq!(all[at + 1], "ENABLE_NETWORK 0");
    assert!(!all.iter().any(|l| l == "BLACKLIST clear"));
    b.until("again", |b| times(b, "ENABLE_NETWORK 0") > 1);
    fake(&b, "STATUS", "wpa_state=COMPLETED\nfreq=2412\n");
    b.until("up", |b| b.core.network().is_some());
    let tries = times(&b, "ENABLE_NETWORK 0");
    some_time(&mut b, 600);
    assert_eq!(
        times(&b, "ENABLE_NETWORK 0"),
        tries,
        "not while it is joined"
    );
}

#[test]
fn a_try_that_runs_is_left_alone() {
    let mut b = new("s-runs");
    b.core.set("network", "mode", "join").unwrap();
    b.core.set("network", "ssid", "Home").unwrap();
    fake(&b, "SCAN_RESULTS", HEARD);
    fake(&b, "STATUS", "wpa_state=4WAY_HANDSHAKE\n");
    b.core.switch("network", true);
    tells(&mut b, "Not connected. Check password and range");
    assert_eq!(times(&b, "DISABLE_NETWORK 0"), 0);
}

#[test]
fn a_wrong_password_is_not_tried_again_in_the_same_round() {
    let mut b = new("s-wrong");
    for (key, value) in [("mode", "join"), ("ssid", "Home"), ("psk", "secret12")] {
        b.core.set("network", key, value).unwrap();
    }
    fake(&b, "STATUS", SCANNING);
    fake(&b, "SCAN_RESULTS", HEARD);
    let event = "<3>CTRL-EVENT-SSID-TEMP-DISABLED id=0 ssid=\"Home\" auth_failures=1 duration=10 reason=WRONG_KEY\n";
    fake(&b, "events", event);
    b.core.switch("network", true);
    tells(&mut b, "Wrong password");
    let first: Vec<String> = log(&b);
    let round = first.iter().take_while(|l| *l != EVERYWHERE);
    assert!(!round.clone().any(|l| l.starts_with("DISABLE")));
}

#[test]
fn one_that_is_only_heard_outside_is_not_tried() {
    let mut b = searches("s-outside", ONLY_5);
    b.until("a round", |b| times(b, EVERYWHERE) > 1);
    assert_eq!(times(&b, "DISABLE_NETWORK 0"), 0);
}

#[test]
fn one_only_on_the_other_band_is_allowed_with_one_press() {
    let mut b = searches("s-only", ONLY_5);
    says(&mut b, "Only on 5 GHz", "Channel 64, 128");
    first_row(&mut b, "allow");
    assert_eq!(page(&b).note, "Only on 5 GHz. Retrying");
    assert_eq!(page(&b).rows[0].label, "Allow 2.4 + 5 GHz");
    let on_5 = |b: &Bench| faked(b, "conf").contains(" 5320 ");
    assert!(!on_5(&b));
    assert!(b.core.press("network", "allow"));
    b.until("both bands", on_5);
    fake(&b, "SIGNAL_POLL", "RSSI=-50\nFREQUENCY=5320\n");
    fake(&b, "STATUS", "wpa_state=COMPLETED\nfreq=5320\n");
    b.until("up", |b| b.core.network().is_some());
    first_row(&mut b, "use-1");
}

/// An access point that steers to 5 GHz is not in each scan of 2.4 GHz.
#[test]
fn one_that_was_heard_on_the_band_is_not_only_on_5() {
    let mut b = searches("s-rare", HEARD);
    some_time(&mut b, 1000);
    fake(&b, "SCAN_RESULTS", ONLY_5);
    let end = Instant::now() + Duration::from_secs(7);
    while Instant::now() < end {
        b.core.step();
        assert_ne!(b.status("network").text, "Only on 5 GHz");
        sleep(Duration::from_millis(5));
    }
}

#[test]
fn only_on_5_takes_several_scans_of_the_band() {
    let mut b = searches("s-several", ONLY_5);
    b.until("told", |b| b.status("network").text == "Only on 5 GHz");
    assert!(times(&b, "SCAN") + times(&b, EVERYWHERE) >= 8);
    let rounds = Instant::now();
    fake(&b, "SCAN_RESULTS", HEARD);
    b.until("gone", |b| b.status("network").text != "Only on 5 GHz");
    assert!(rounds.elapsed() < Duration::from_millis(900), "at once");
}

/// It may answer on the band of the user only later.
#[test]
fn the_offer_goes_when_it_is_heard_on_the_band() {
    let mut b = searches("s-later", ONLY_5);
    says(&mut b, "Only on 5 GHz", "Channel 64, 128");
    fake(&b, "SCAN_RESULTS", HEARD);
    tells(&mut b, "Not connected. Check password and range");
    first_row(&mut b, "use-1");
}

/// The band had four choices. Nobody who had 5 GHz is left on 2.4 GHz alone.
#[test]
fn an_old_band_is_taken_over() {
    let kept = |band: &str| format!("{{\"settings\":{{\"network\":{{\"band\":\"{band}\"}}}}}}");
    for (n, (old, new)) in [
        ("5 GHz", "2.4 + 5 GHz"),
        ("2.4 and 5 GHz", "2.4 + 5 GHz"),
        ("2.4 GHz", "2.4 GHz"),
    ]
    .iter()
    .enumerate()
    {
        let b = Bench::new(&format!("s-old-{n}"), &["network"], |dir| {
            crate::radio::goggles(dir);
            std::fs::write(dir.join("choices.json"), kept(old)).unwrap();
        });
        assert_eq!(b.core.settings("network")["band"], *new);
        let file = std::fs::read_to_string(b.dir.join("choices.json")).unwrap();
        assert!(file.contains(new), "kept for the next start");
    }
}
