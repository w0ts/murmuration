//! "2.4 GHz during video": what is on 5 GHz leaves it while a receiver has the radio or a DJI drone is linked. As in `network.rs`
//! nothing touches the Wi-Fi of this computer.

mod bench;
mod radio;

use std::fs;
use std::time::{Duration, Instant};

use bench::Bench;
use radio::{address, fake, faked, kill, log, new, tells, up, SIGNAL};

const SCANNING: &str = "wpa_state=SCANNING\n";
const ON_5: &str = "RSSI=-50\nFREQUENCY=5180\nWIDTH=20 MHz\n";
const ONLY_24: &str =
    "SET_NETWORK 0 scan_freq 2412 2417 2422 2427 2432 2437 2442 2447 2452 2457 2462 2467 2472";
const FREQUENCIES_5: &str = "SET_NETWORK 0 freq_list 5180 ";
const SAYS: &str = "2.4 GHz during video";

/// On Attic, on 5 GHz.
fn on_5(name: &str, band: &str) -> Bench {
    let mut b = knows(name, band);
    connected(&b, ON_5);
    up(&mut b);
    b
}
fn knows(name: &str, band: &str) -> Bench {
    let mut b = new(name);
    fake(&b, "STATUS", SCANNING);
    for (key, value) in [("mode", "join"), ("ssid", "Attic"), ("band", band)] {
        b.core.set("network", key, value).unwrap();
    }
    b
}
fn connected(b: &Bench, signal: &str) {
    fake(b, "SIGNAL_POLL", signal);
    fake(
        b,
        "STATUS",
        "wpa_state=COMPLETED\nid=0\nbssid=02:00:00:00:00:01\n",
    );
}
fn says(b: &Bench, file: &str, text: &str) {
    fs::write(b.dir.join("new"), format!("boot=abc\n{text}")).unwrap();
    fs::rename(b.dir.join("new"), b.dir.join("run/radio").join(file)).unwrap();
}
/// Home asks for this receiver; "none": DJI's own link has the radio.
fn wants(b: &Bench, source: &str) {
    says(b, "want", &format!("seq=1\nsource={source}\nup=0\n"));
}
fn drone(b: &Bench, linked: i32, lost: i32) {
    says(
        b,
        "dji",
        &format!("pid=5\nlinked={linked}\narmed=0\nlost={lost}\nat=100000\n"),
    );
}
fn times(b: &Bench, line: &str) -> usize {
    log(b).iter().filter(|l| l.starts_with(line)).count()
}
fn some_time(b: &mut Bench, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    b.until("some time", |_| Instant::now() > end);
}
/// It left, and finds the network on 2.4 GHz.
fn moves(b: &mut Bench) {
    b.until("it leaves", |b| times(b, "REASSOCIATE") == 1);
    assert_eq!((times(b, ONLY_24), times(b, "DISCONNECT")), (1, 1));
    fake(b, "STATUS", SCANNING);
    some_time(b, 300);
    connected(b, SIGNAL);
    b.until("shown", |b| b.status("network").detail.contains(SAYS));
    assert_eq!(address(b), "192.168.1.50", "the address outlives it");
}

#[test]
fn a_receiver_that_is_asked_for_moves_it_and_later_it_goes_back() {
    let mut b = on_5("v-moves", "5 GHz");
    wants(&b, "analog");
    moves(&mut b);
    wants(&b, "none");
    let end = Instant::now();
    some_time(&mut b, 700);
    assert_eq!(times(&b, FREQUENCIES_5), 0, "not at once");
    b.until("back", |b| {
        times(b, FREQUENCIES_5) == 1 && times(b, "REASSOCIATE") == 2
    });
    assert!(end.elapsed() >= Duration::from_millis(1200));
    connected(&b, ON_5);
    b.until("shown", |b| b.status("network").text == "On 5 GHz");
    assert!(b.core.network().is_some());
}

#[test]
fn it_leaves_before_a_receiver_can_receive() {
    let mut b = on_5("v-soon", "5 GHz");
    some_time(&mut b, 500);
    wants(&b, "hdzero");
    let asked = Instant::now();
    b.until("it leaves", |b| times(b, "DISCONNECT") == 1);
    assert!(
        asked.elapsed() < Duration::from_secs(1),
        "{:?}",
        asked.elapsed()
    );
}

#[test]
fn both_bands_leave_5_too() {
    let mut b = on_5("v-both", "2.4 and 5 GHz");
    wants(&b, "fpvos");
    moves(&mut b);
    wants(&b, "none");
    b.until("any band again", |b| times(b, "REASSOCIATE") == 2);
    assert_eq!(times(&b, "SET_NETWORK 0 scan_freq 2412 "), 2);
    assert!(log(&b)
        .iter()
        .any(|l| l.starts_with("SET_NETWORK 0 scan_freq") && l.ends_with(" 5825")));
}

#[test]
fn what_is_on_2_4_already_stays_connected() {
    let mut b = knows("v-there", "2.4 and 5 GHz");
    connected(&b, SIGNAL);
    up(&mut b);
    wants(&b, "analog");
    b.until("told", |b| times(b, ONLY_24) == 1);
    wants(&b, "none");
    b.until("told again", |b| times(b, "SET_NETWORK 0 scan_freq") == 2);
    some_time(&mut b, 400);
    assert_eq!((times(&b, "DISCONNECT"), times(&b, "REASSOCIATE")), (0, 0));
}

#[test]
fn a_linked_drone_moves_it_and_a_lost_one_nothing() {
    let mut b = on_5("v-drone", "5 GHz");
    drone(&b, 1, 0);
    moves(&mut b);
    drone(&b, 0, 1);
    some_time(&mut b, 2000);
    assert_eq!(times(&b, "REASSOCIATE"), 1);
    // found, or given up
    drone(&b, 0, 0);
    b.until("back", |b| times(b, "REASSOCIATE") == 2);
}

#[test]
fn a_receiver_moves_nothing_while_a_drone_is_lost() {
    let mut b = on_5("v-lost", "5 GHz");
    drone(&b, 0, 1);
    wants(&b, "analog");
    some_time(&mut b, 1000);
    assert!(b.core.network().is_some() && times(&b, "DISCONNECT") == 0);
    drone(&b, 0, 0);
    b.until("it leaves", |b| times(b, "DISCONNECT") == 1);
}

#[test]
fn off_nothing_moves() {
    let mut b = on_5("v-off", "5 GHz");
    b.core.set("network", "video_24", "off").unwrap();
    wants(&b, "analog");
    some_time(&mut b, 1500);
    assert!(b.core.network().is_some());
    assert_eq!(times(&b, "DISCONNECT") + times(&b, "SET_NETWORK"), 0);
    // and with it on again it does
    b.core.set("network", "video_24", "on").unwrap();
    b.until("it leaves", |b| times(b, "DISCONNECT") == 1);
}

#[test]
fn a_network_only_on_5_pauses() {
    let mut b = on_5("v-only", "5 GHz");
    wants(&b, "analog");
    b.until("it leaves", |b| times(b, "DISCONNECT") == 1);
    fake(&b, "STATUS", SCANNING);
    let before = log(&b).len();
    tells(&mut b, "5 GHz paused: video");
    let since = log(&b).split_off(before);
    let on_5 = |l: &&String| {
        l.starts_with("SCAN") && (*l == "SCAN" || l.contains("-5900") || l.contains(",5"))
    };
    assert_eq!(since.iter().find(on_5), None);
    wants(&b, "none");
    b.until("it searches there", |b| times(b, FREQUENCIES_5) == 1);
    connected(&b, ON_5);
    b.until("back", |b| b.core.network().is_some());
}

#[test]
fn switched_on_during_video_it_joins_on_2_4() {
    let mut b = knows("v-late", "5 GHz");
    drone(&b, 1, 0);
    b.on("network");
    b.until("it searches", |b| times(b, "SCAN freq=2412,") > 0);
    let conf = faked(&b, "conf");
    let (_, network) = conf.split_once("network=").unwrap();
    assert!(
        !network.contains(" 5") && !network.contains("\ndisabled=1\n"),
        "{network}"
    );
    connected(&b, SIGNAL);
    b.until("joined", |b| b.core.network().is_some());
    b.until("shown", |b| b.status("network").detail.contains(SAYS));
}

#[test]
fn a_hotspot_on_5_changes_its_channel() {
    let mut b = new("v-hotspot");
    b.core.set("network", "mode", "hotspot").unwrap();
    b.core.set("network", "hotspot_5g", "on").unwrap();
    up(&mut b);
    let is_on_5 = |b: &Bench| faked(b, "conf").contains("hw_mode=a");
    assert!(is_on_5(&b));
    wants(&b, "hdzero");
    b.until("on 2.4 GHz", |b| faked(b, "conf").contains("hw_mode=g"));
    b.until("shown", |b| b.status("network").detail.contains(SAYS));
    assert_ne!(b.status("network").text, "On 5 GHz");
    wants(&b, "none");
    some_time(&mut b, 700);
    assert!(!is_on_5(&b), "not at once");
    b.until("back", is_on_5);
    b.until("shown", |b| b.status("network").text == "On 5 GHz");
    // one that is off starts on the right one
    b.off("network");
    drone(&b, 1, 0);
    up(&mut b);
    assert!(!is_on_5(&b));
    kill(&faked(&b, "daemon"));
    b.fails("network", "Wi-Fi stopped");
}

#[test]
fn a_hotspot_on_2_4_stays() {
    let mut b = new("v-low");
    b.core.set("network", "mode", "hotspot").unwrap();
    up(&mut b);
    let daemon = faked(&b, "daemon");
    wants(&b, "analog");
    some_time(&mut b, 800);
    assert_eq!(faked(&b, "daemon"), daemon);
}
