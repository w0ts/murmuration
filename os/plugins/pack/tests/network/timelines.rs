//! What the goggles' log had on 2026-12-31, second by second: the access point takes them, and the connection must stay. Here the time
//! of a round is the real one, 20 s.

use std::fs;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::bench::Bench;
use crate::radio::{fake, log, new};

/// Three access points of one network. The strongest on 2.4 GHz comes last.
const POINTS: &str = "02:00:00:00:00:05\t5320\t-61\t[WPA2]\tHome\n\
    02:00:00:00:00:02\t2412\t-62\t[WPA2]\tHome\n02:00:00:00:00:01\t2412\t-56\t[WPA2]\tHome\n";
const SCANNING: &str = "wpa_state=SCANNING\n";
const TRIES: &str = "wpa_state=ASSOCIATING\n";
const KEYS: &str = "wpa_state=4WAY_HANDSHAKE\n";
const ON_24: &str = "wpa_state=COMPLETED\nid=0\nbssid=02:00:00:00:00:01\nfreq=2412\n";
const ON_5: &str = "wpa_state=COMPLETED\nid=0\nbssid=02:00:00:00:00:05\nfreq=5320\n";
const REFUSED: &str = "<3>CTRL-EVENT-ASSOC-REJECT bssid=00:00:00:00:00:00 status_code=1\n";
const FIRST: &str = "SET_NETWORK 0 bssid 02:00:00:00:00:01";
const SECOND: &str = "SET_NETWORK 0 bssid 02:00:00:00:00:02";

struct Played {
    b: Bench,
    begin: Instant,
}

/// 2.4 GHz is chosen, and nothing is heard yet.
fn begins(name: &str) -> Played {
    begins_with(name, 20000)
}
fn begins_with(name: &str, patience: u32) -> Played {
    let mut b = new(name);
    fs::write(b.dir.join("patience"), patience.to_string()).unwrap();
    for (key, value) in [("mode", "join"), ("ssid", "Home"), ("psk", "secret12")] {
        b.core.set("network", key, value).unwrap();
    }
    fake(&b, "STATUS", SCANNING);
    fake(&b, "SIGNAL_POLL", "FAIL\n");
    fake(&b, "after-disconnect", SCANNING);
    b.core.switch("network", true);
    b.until("it searches", |b| log(b).iter().any(|l| l == "SCAN"));
    let begin = Instant::now();
    Played { b, begin }
}

impl Played {
    /// From this second on, counted from the first scan.
    fn at(&mut self, second: f64, status: &str) {
        self.until(second);
        fake(&self.b, "STATUS", status);
    }
    fn until(&mut self, second: f64) {
        let end = self.begin + Duration::from_secs_f64(second);
        while Instant::now() < end {
            self.b.core.step();
            sleep(Duration::from_millis(5));
        }
    }
    fn hears(&self) {
        fake(&self.b, "SCAN_RESULTS", POINTS);
    }
    fn steps(&self) -> usize {
        log(&self.b).len()
    }
    /// All that wpa_supplicant and the chip were told since.
    fn told(&self, since: usize) -> Vec<String> {
        log(&self.b).split_off(since)
    }
    fn is_up(&mut self) {
        self.b.until("up", |b| b.core.network().is_some());
    }
    /// Off 5 GHz at once, and to this access point.
    fn goes_to(&mut self, since: usize, stay: &str) {
        let has = |b: &Bench, what: &str| log(b)[since..].iter().any(|l| l == what);
        self.b.until("asked for again", |b| has(b, "REASSOCIATE"));
        assert!(has(&self.b, stay), "{:?}", self.told(since));
        assert!(has(&self.b, "DISCONNECT") && !has(&self.b, "DISABLE_NETWORK 0"));
    }
}

/// 2800.68: the keys are set. 2800.77: we ended it.
#[test]
fn right_after_the_keys() {
    let mut p = begins("t-keys");
    p.at(1.0, TRIES);
    p.hears();
    p.at(2.8, KEYS);
    let since = p.steps();
    p.at(2.9, ON_5);
    p.goes_to(since, FIRST);
    let since = p.steps();
    p.at(3.2, SCANNING);
    p.at(3.6, TRIES);
    // the chip takes the wrong one again: now the other one is asked for
    p.at(5.4, ON_5);
    p.goes_to(since, SECOND);
    p.at(5.7, TRIES);
    p.at(7.5, ON_24);
    p.is_up();
}

/// 3013.81 to 3022.08: the first try fails with status 1, the second one works. The round would end in the middle of it.
#[test]
fn a_try_that_fails_and_one_that_works() {
    let mut p = begins("t-second");
    p.until(12.8);
    p.hears();
    p.at(13.0, TRIES);
    let since = p.steps();
    fake(&p.b, "events", REFUSED);
    p.at(17.4, SCANNING);
    p.at(19.47, TRIES);
    p.at(21.25, KEYS);
    p.until(21.3);
    assert_eq!(p.told(since), [""; 0]);
    p.at(21.31, ON_24);
    p.is_up();
    p.until(23.0);
    let told = p.told(since);
    let ends = |l: &&String| {
        ["DIS", "ENABLE", "SCAN", "REASS", "SET"]
            .iter()
            .any(|w| l.starts_with(w))
    };
    assert_eq!(told.iter().find(ends), None);
}

/// 3098.30 to 3117.31: the same, and it was gone 10 s after the keys.
#[test]
fn ten_seconds_after_the_keys() {
    let mut p = begins("t-later");
    p.until(11.8);
    p.hears();
    p.at(12.0, TRIES);
    let since = p.steps();
    fake(&p.b, "events", REFUSED);
    p.at(15.99, SCANNING);
    p.at(18.95, TRIES);
    p.at(20.83, KEYS);
    p.until(20.85);
    assert_eq!(p.told(since), [""; 0]);
    // the chip changes the access point while the address is asked for
    fake(&p.b, "after-lease", ON_5);
    p.at(20.86, ON_24);
    p.goes_to(since, FIRST);
    p.at(23.0, ON_24);
    p.is_up();
    assert!(!p.told(since).iter().any(|l| l.starts_with("DISABLE")));
}

/// A try that never ends does not hold up a round for good.
#[test]
fn a_round_waits_for_a_try_but_not_for_ever() {
    let mut p = begins("t-hangs");
    p.hears();
    p.at(1.0, KEYS);
    p.until(38.0);
    assert_ne!(p.b.status("network").text, "Not connected");
    p.until(43.0);
    assert_eq!(p.b.status("network").text, "Not connected");
    assert!(!log(&p.b).iter().any(|l| l.starts_with("DIS")));
}

/// wpa_supplicant says that it waits: then nothing else is waited for.
#[test]
fn one_that_wpa_supplicant_leaves_out_is_tried_after_two_seconds() {
    let mut p = begins("t-out");
    p.at(1.0, TRIES);
    p.hears();
    p.until(5.0);
    fake(&p.b, "events", "<3>CTRL-EVENT-SSID-TEMP-DISABLED id=0 ssid=\"Home\" auth_failures=1 duration=10 reason=CONN_FAILED\n");
    p.at(5.1, SCANNING);
    p.until(6.8);
    let tries = |p: &Played| {
        p.told(0)
            .iter()
            .filter(|l| *l == "ENABLE_NETWORK 0")
            .count()
    };
    assert_eq!(tries(&p), 0);
    p.until(8.2);
    assert_eq!(tries(&p), 1);
}

/// The chip leaves the band later, and once more: each time another access point in the band is asked for. The address stays.
#[test]
fn it_is_brought_back_from_5_more_than_once() {
    let mut p = begins("t-leaves");
    p.hears();
    p.at(1.0, ON_24);
    p.is_up();
    for stay in [FIRST, SECOND] {
        let since = p.steps();
        fake(&p.b, "STATUS", ON_5);
        p.goes_to(since, stay);
        p.b.until("it searches", |b| {
            crate::radio::faked(b, "STATUS") == SCANNING
        });
        fake(&p.b, "STATUS", ON_24);
        let now = p.begin.elapsed().as_secs_f64();
        p.until(now + 1.5);
        assert!(p.b.core.network().is_some());
        assert!(!p.told(since).iter().any(|l| l.contains("udhcpc")));
    }
}

/// Three times is the limit in a row, not for a whole evening.
#[test]
fn it_is_brought_back_again_when_it_was_well_meanwhile() {
    let mut p = begins_with("t-evening", 1500);
    p.hears();
    p.at(0.3, ON_24);
    p.is_up();
    for _ in 0..5 {
        let since = p.steps();
        fake(&p.b, "STATUS", ON_5);
        p.b.until("asked for again", |b| {
            log(b)[since..].iter().any(|l| l == "REASSOCIATE")
        });
        fake(&p.b, "STATUS", ON_24);
        let now = p.begin.elapsed().as_secs_f64();
        p.until(now + 2.0);
        assert!(p.b.core.network().is_some());
    }
    assert!(!p.told(0).iter().any(|l| l.starts_with("DISABLE")));
}

/// It is not tied to that access point when another network comes in between.
#[test]
fn one_network_is_let_go_for_another() {
    let mut p = begins_with("t-two", 1500);
    p.b.core.set("network", "ssid_2", "Barn").unwrap();
    p.until(2.0);
    let two = format!("{POINTS}02:00:00:00:00:07\t2437\t-50\t[WPA2]\tBarn\n");
    fake(&p.b, "SCAN_RESULTS", &two);
    fake(&p.b, "STATUS", ON_5);
    let has = |b: &Bench, what: &str| log(b).iter().any(|l| l == what);
    p.b.until("the first", |b| has(b, FIRST));
    fake(&p.b, "STATUS", &ON_5.replace("id=0", "id=1"));
    p.b.until("the second", |b| {
        has(b, "SET_NETWORK 1 bssid 02:00:00:00:00:07")
    });
    let all = p.told(0);
    let at = |what: &str| all.iter().position(|l| l == what);
    let free = at("SET_NETWORK 0 bssid any");
    assert!(free.is_some() && free < at("SET_NETWORK 1 bssid 02:00:00:00:00:07"));
}

/// Both access points are heard on channel 1 only, and the driver names channel 64 for each.
const ONLY_24: &str =
    "02:00:00:00:00:02\t2412\t-62\t[WPA2]\tHome\n02:00:00:00:00:01\t2412\t-56\t[WPA2]\tHome\n";

impl Played {
    /// It is connected again a moment after each new try. `on`: to which access point, and where that is as the driver says.
    fn plays(&mut self, seconds: f64, on: impl Fn(&str) -> String) {
        let end = Instant::now() + Duration::from_secs_f64(seconds);
        while Instant::now() < end {
            self.b.core.step();
            if crate::radio::faked(&self.b, "STATUS") == SCANNING {
                let all = log(&self.b);
                let last = all
                    .iter()
                    .rev()
                    .find_map(|l| l.strip_prefix("SET_NETWORK 0 bssid "));
                let point = last
                    .filter(|p| *p != "any")
                    .unwrap_or("02:00:00:00:00:01")
                    .to_string();
                let end = Instant::now() + Duration::from_millis(300);
                while Instant::now() < end {
                    self.b.core.step();
                    sleep(Duration::from_millis(5));
                }
                fake(&self.b, "STATUS", &on(&point));
            }
            sleep(Duration::from_millis(5));
        }
    }
    fn count(&self, what: &str) -> usize {
        log(&self.b).iter().filter(|l| *l == what).count()
    }
}

/// The driver is wrong about the channel each time: the only network is not left out for that, and nothing goes round.
#[test]
fn a_wrong_word_of_the_driver_does_not_keep_it_offline() {
    let mut p = begins_with("t-wrong", 1500);
    fake(&p.b, "SCAN_RESULTS", ONLY_24);
    let wrong = |point: &str| format!("wpa_state=COMPLETED\nid=0\nbssid={point}\nfreq=5320\n");
    p.plays(12.0, wrong);
    assert!(p.b.core.network().is_some());
    let ends = |p: &Played| (p.count("DISCONNECT"), p.count("DISABLE_NETWORK 0"));
    let since = ends(&p);
    p.plays(5.0, wrong);
    assert!(p.b.core.network().is_some());
    assert_eq!(ends(&p), since);
    // the other one, and the driver is wrong about that too
    fake(&p.b, "STATUS", &wrong("02:00:00:00:00:02"));
    p.plays(3.0, wrong);
    assert!(p.b.core.network().is_some());
    assert_eq!(ends(&p), since);
}

/// Beside the video nothing is forgiven, neither at first nor on a connection whose channel did not count before.
#[test]
fn a_channel_of_the_video_always_counts() {
    let on = |mhz: u32| {
        move |point: &str| format!("wpa_state=COMPLETED\nid=0\nbssid={point}\nfreq={mhz}\n")
    };
    let mut p = begins_with("t-149", 1500);
    fake(&p.b, "SCAN_RESULTS", ONLY_24);
    p.plays(8.0, on(5745));
    assert!(p.b.core.network().is_none());
    assert!(p.count("DISCONNECT") >= 3, "{:?}", p.told(0));
    p.plays(8.0, on(5320));
    assert!(p.b.core.network().is_some());
    let since = p.count("DISCONNECT");
    fake(&p.b, "STATUS", &on(5745)("02:00:00:00:00:01"));
    p.plays(8.0, on(5745));
    assert!(p.b.core.network().is_none());
    assert!(p.count("DISCONNECT") >= since + 3);
}

/// One wrong word on a connection that stands ends nothing.
#[test]
fn one_wrong_word_ends_no_connection() {
    let mut p = begins_with("t-word", 1500);
    fake(&p.b, "SCAN_RESULTS", ONLY_24);
    p.at(0.3, ON_24);
    p.is_up();
    for _ in 0..3 {
        fake(&p.b, "STATUS", &ON_24.replace("2412", "5320"));
        let now = p.begin.elapsed().as_secs_f64();
        p.at(now + 0.2, ON_24);
        p.until(now + 1.0);
    }
    assert!(p.b.core.network().is_some());
    assert_eq!(p.count("DISCONNECT"), 0);
}

/// Really on 5 GHz each time, whatever it is asked for: it is never up there, and it goes on asking.
#[test]
fn a_chip_that_only_takes_5_is_never_up_there() {
    let mut p = begins_with("t-only5", 1500);
    p.hears();
    p.plays(12.0, |_| ON_5.into());
    assert!(p.b.core.network().is_none());
    let since = p.count("REASSOCIATE");
    p.plays(6.0, |_| ON_5.into());
    assert!(p.b.core.network().is_none() && p.count("REASSOCIATE") > since);
    // it gives in: up at once
    p.plays(6.0, |_| ON_24.into());
    assert!(p.b.core.network().is_some());
}

/// Off and on five times; each first try fails with status 1 after 4 s, the second one works.
#[test]
fn off_and_on_five_times() {
    let mut p = begins("t-five");
    for turn in 0..5 {
        if turn > 0 {
            p.b.core.switch("network", false);
            p.b.until("off", |b| b.phase("network") == tg_core::Phase::Off);
            fake(&p.b, "STATUS", SCANNING);
            // the new wpa_supplicant has heard nothing yet
            fake(&p.b, "SCAN_RESULTS", "");
            let since = p.steps();
            p.b.core.switch("network", true);
            p.b.until("it searches", |b| {
                log(b)[since..].iter().any(|l| l == "SCAN")
            });
        }
        p.begin = Instant::now();
        p.until(0.9);
        p.hears();
        let since = p.steps();
        p.at(1.0, TRIES);
        fake(&p.b, "events", REFUSED);
        p.at(5.0, SCANNING);
        p.at(7.0, TRIES);
        p.at(8.8, KEYS);
        p.at(8.9, ON_24);
        p.is_up();
        p.until(11.0);
        assert!(p.b.core.network().is_some());
        let told = p.told(since);
        assert!(
            !told
                .iter()
                .any(|l| l.starts_with("DIS") || l == "REASSOCIATE"),
            "{turn}: {told:?}"
        );
    }
}
