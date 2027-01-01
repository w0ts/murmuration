//! The band "2.4 + 5 GHz": what is on 5 GHz leaves it while a receiver has the radio or a DJI drone is linked. As in `network.rs`
//! nothing touches the Wi-Fi of this computer.

mod bench;
mod radio;

use std::fs;
use std::time::{Duration, Instant};

use bench::Bench;
use radio::{address, ends_for_good, fake, faked, log, new, tells, up, SIGNAL};

const SCANNING: &str = "wpa_state=SCANNING\n";
const ON_5: &str = "RSSI=-50\nFREQUENCY=5180\nWIDTH=20 MHz\n";
const ONLY_24: &str =
    "SET_NETWORK 0 scan_freq 2412 2417 2422 2427 2432 2437 2442 2447 2452 2457 2462 2467 2472";
const BOTH: &str = "2.4 + 5 GHz";
/// The access points of Attic on both bands
const POINTS: &str =
    "02:00:00:00:00:01\t2437\t-50\t[WPA2]\tAttic\n02:00:00:00:00:05\t5180\t-60\t[WPA2]\tAttic\n";
const TO_5: &str = "SET_NETWORK 0 bssid 02:00:00:00:00:05";
const SAYS: &str = "2.4 GHz during video";

/// On Attic, on 5 GHz.
fn on_5(name: &str, band: &str) -> Bench {
    let mut b = knows(name, band);
    connected(&b, ON_5);
    fake(&b, "after-disconnect", SCANNING);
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
        &format!("pid=5\nlinked={linked}\narmed=0\nlost={lost}\naloft={lost}\nat=100000\n"),
    );
}
fn times(b: &Bench, line: &str) -> usize {
    log(b).iter().filter(|l| l.starts_with(line)).count()
}
fn some_time(b: &mut Bench, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    b.until("some time", |_| Instant::now() > end);
}
/// How often both bands were allowed again.
fn allows_5(b: &Bench) -> usize {
    let is_one =
        |l: &&String| l.starts_with("SET_NETWORK 0 freq_list 2412 ") && l.ends_with(" 5700");
    log(b).iter().filter(is_one).count()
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
    let mut b = on_5("v-moves", BOTH);
    fake(&b, "SCAN_RESULTS", POINTS);
    wants(&b, "analog");
    moves(&mut b);
    wants(&b, "none");
    let end = Instant::now();
    some_time(&mut b, 700);
    assert_eq!(allows_5(&b), 0, "not at once");
    b.until("allowed", |b| allows_5(b) == 1);
    assert!(end.elapsed() >= Duration::from_millis(1200));
    // it listens there first, and stays connected meanwhile
    b.until("it listens", |b| times(b, "SCAN freq=5180,") == 1);
    assert_eq!(times(&b, "DISCONNECT"), 1);
    b.until("back", |b| times(b, "REASSOCIATE") == 2);
    assert_eq!(times(&b, TO_5), 1);
    connected(&b, ON_5);
    b.until("shown", |b| b.status("network").text == "On 5 GHz");
    assert!(b.core.network().is_some());
}

#[test]
fn it_leaves_before_a_receiver_can_receive() {
    let mut b = knows("v-soon", BOTH);
    // no look comes by itself in time
    fs::write(b.dir.join("poll"), "5000").unwrap();
    connected(&b, ON_5);
    up(&mut b);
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

/// While it connects there, too: that is ended.
#[test]
fn a_receiver_ends_a_try_on_5() {
    let mut b = knows("v-tries", BOTH);
    fake(&b, "STATUS", "wpa_state=ASSOCIATING\n");
    b.core.switch("network", true);
    b.until("it runs", |b| !faked(b, "conf").is_empty());
    some_time(&mut b, 400);
    wants(&b, "analog");
    let asked = Instant::now();
    b.until("it leaves", |b| times(b, "DISCONNECT") == 1);
    assert!(asked.elapsed() < Duration::from_secs(1));
    b.until("it searches", |b| times(b, "REASSOCIATE") == 1);
    assert_eq!(times(&b, ONLY_24), 1);
}

/// And while it waits for an address, which may take half a minute.
#[test]
fn a_receiver_ends_the_wait_for_an_address_on_5() {
    let mut b = knows("v-lease", BOTH);
    connected(&b, ON_5);
    fake(&b, "lease-takes", "8000");
    b.core.switch("network", true);
    b.until("it asks", |b| times(b, "busybox udhcpc") == 1);
    some_time(&mut b, 300);
    fs::remove_file(b.dir.join("fake/lease-takes")).unwrap();
    wants(&b, "fpvos");
    let asked = Instant::now();
    b.until("it leaves", |b| times(b, "DISCONNECT") == 1);
    assert!(
        asked.elapsed() < Duration::from_millis(1500),
        "{:?}",
        asked.elapsed()
    );
    connected(&b, SIGNAL);
    b.until("up on 2.4 GHz", |b| b.core.network().is_some());
}

/// DJI O3 and many receivers are on channels 149 to 165.
#[test]
fn the_channels_of_the_video_are_never_used() {
    let mut b = knows("v-149", BOTH);
    fake(&b, "SCAN_RESULTS", "aa\t5745\t-40\t[WPA2]\tAttic\n");
    b.core.switch("network", true);
    b.until("told", |b| {
        b.status("network").text == "Only on channel 149"
    });
    let conf = faked(&b, "conf");
    assert!(conf.contains(" 5700\n") && !conf.contains("57200") && !conf.contains("5745"));
    let page = b.core.view().next().unwrap().page.clone();
    assert!(
        page.rows.iter().all(|r| r.id != "allow"),
        "nothing to allow"
    );
}

#[test]
fn what_is_on_2_4_stays_there_until_5_is_heard() {
    let mut b = knows("v-there", BOTH);
    connected(&b, SIGNAL);
    up(&mut b);
    wants(&b, "analog");
    b.until("told", |b| times(b, ONLY_24) == 1);
    wants(&b, "none");
    b.until("told again", |b| allows_5(b) == 1);
    // heard, but too weak to be faster
    let weak = POINTS.replace("-60", "-80");
    fake(&b, "SCAN_RESULTS", &weak);
    some_time(&mut b, 1500);
    assert_eq!((times(&b, "DISCONNECT"), times(&b, "REASSOCIATE")), (0, 0));
    assert_eq!(times(&b, "SCAN freq=5180,"), 1, "it does not go on");
    // it was switched on during a flight, or lost 5 GHz: the next time it goes there
    fake(&b, "SCAN_RESULTS", POINTS);
    wants(&b, "analog");
    // the list of both bands begins in the same way
    b.until("told", |b| times(b, ONLY_24) == 3);
    wants(&b, "none");
    b.until("it goes", |b| times(b, TO_5) == 1);
}

/// No scan is taken while it is connected: it stays on 2.4 GHz until the next time.
#[test]
fn a_connection_on_2_4_is_not_ended_to_look_for_5() {
    let mut b = on_5("v-stands", BOTH);
    wants(&b, "analog");
    moves(&mut b);
    fake(&b, "SCAN", "FAIL-BUSY\n");
    wants(&b, "none");
    b.until("it asks", |b| times(b, "SCAN freq=5180,") > 0);
    some_time(&mut b, 3000);
    assert_eq!((times(&b, "DISCONNECT"), times(&b, "REASSOCIATE")), (1, 1));
    let asked = times(&b, "SCAN freq=5180,");
    some_time(&mut b, 1000);
    assert_eq!(times(&b, "SCAN freq=5180,"), asked, "it does not go on");
    assert!(b.core.network().is_some());
}

/// The one on 5 GHz does not answer: 2.4 GHz will do.
#[test]
fn it_does_not_wait_for_5_for_long() {
    let mut b = on_5("v-silent", BOTH);
    fake(&b, "SCAN_RESULTS", POINTS);
    wants(&b, "analog");
    moves(&mut b);
    wants(&b, "none");
    b.until("it goes", |b| times(b, TO_5) == 1);
    fake(&b, "STATUS", SCANNING);
    b.until("any other", |b| times(b, "SET_NETWORK 0 bssid any") == 1);
    connected(&b, SIGNAL);
    some_time(&mut b, 1500);
    assert_eq!(address(&b), "192.168.1.50", "the address outlives it");
}

#[test]
fn a_linked_drone_moves_it_and_a_lost_one_nothing() {
    let mut b = on_5("v-drone", BOTH);
    fake(&b, "SCAN_RESULTS", POINTS);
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
fn a_receiver_moves_it_also_while_a_drone_is_lost() {
    let mut b = on_5("v-lost", BOTH);
    drone(&b, 0, 1);
    some_time(&mut b, 1000);
    assert!(b.core.network().is_some() && times(&b, "DISCONNECT") == 0);
    wants(&b, "analog");
    b.until("it leaves", |b| times(b, "DISCONNECT") == 1);
}

#[test]
fn a_network_only_on_5_pauses() {
    let mut b = on_5("v-only", BOTH);
    wants(&b, "analog");
    b.until("it leaves", |b| times(b, "DISCONNECT") == 1);
    fake(&b, "STATUS", SCANNING);
    // what is still known from before is no reason to offer 5 GHz
    fake(&b, "SCAN_RESULTS", "aa\t5180\t-40\t[WPA2]\tAttic\n");
    let before = log(&b).len();
    tells(&mut b, "5 GHz paused: video");
    let since = log(&b).split_off(before);
    let on_5 = |l: &&String| {
        l.starts_with("SCAN") && (*l == "SCAN" || l.contains("-5900") || l.contains(",5"))
    };
    assert_eq!(since.iter().find(on_5), None);
    wants(&b, "none");
    b.until("it searches there", |b| allows_5(b) == 1);
    connected(&b, ON_5);
    b.until("back", |b| b.core.network().is_some());
}

#[test]
fn switched_on_during_video_it_joins_on_2_4() {
    let mut b = knows("v-late", BOTH);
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
    ends_for_good(&mut b);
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

/// The driver named another channel than the scan, and that was forgiven on 5 GHz. For a video it counts again.
#[test]
fn what_was_forgiven_on_5_is_not_during_video() {
    let mut b = knows("v-word", BOTH);
    let on_5_only = "02:00:00:00:00:01\t5180\t-60\t[WPA2]\tAttic\n";
    fake(&b, "SCAN_RESULTS", on_5_only);
    fake(&b, "after-disconnect", SCANNING);
    let elsewhere = "RSSI=-50\nFREQUENCY=5340\nWIDTH=20 MHz\n";
    connected(&b, elsewhere);
    b.core.switch("network", true);
    b.until("asked for again", |b| times(b, "REASSOCIATE") == 1);
    connected(&b, elsewhere);
    b.until("up", |b| b.core.network().is_some());
    wants(&b, "analog");
    b.until("it leaves", |b| times(b, "REASSOCIATE") == 2);
    // the chip takes the same one again
    connected(&b, ON_5);
    b.until("not there", |b| times(b, "DISABLE_NETWORK 0") > 0);
}

/// The scan on 5 GHz before it goes back there.
#[test]
fn a_receiver_ends_a_scan_on_5() {
    let mut b = on_5("v-scan", BOTH);
    wants(&b, "analog");
    moves(&mut b);
    wants(&b, "none");
    b.until("it listens", |b| times(b, "SCAN freq=5180,") == 1);
    let before = times(&b, "ABORT_SCAN");
    wants(&b, "analog");
    b.until("ended", |b| times(b, "ABORT_SCAN") == before + 1);
    assert_eq!(times(&b, "DISCONNECT"), 1, "2.4 GHz stays");
}

/// The calm ends while it is not connected.
#[test]
fn it_goes_to_5_after_a_loss_too() {
    let mut b = on_5("v-loss", BOTH);
    fake(&b, "SCAN_RESULTS", POINTS);
    wants(&b, "analog");
    moves(&mut b);
    wants(&b, "none");
    some_time(&mut b, 700);
    fake(&b, "STATUS", SCANNING);
    b.until("allowed", |b| allows_5(b) == 1);
    connected(&b, SIGNAL);
    b.until("it goes", |b| times(b, TO_5) == 1);
}
