//! The band "2.4 + 5 GHz" while an aircraft is near and nothing says that there is a video: nothing is searched for on 5 GHz, only on
//! 2.4 GHz, and no hotspot starts there. With a video: `during_video.rs`. As in `network.rs` nothing touches the Wi-Fi of this computer.

mod bench;
mod radio;

use std::fs;
use std::time::{Duration, Instant};

use bench::Bench;
use radio::{address, ends_for_good, fake, faked, kill, log, new, says, tells, up, SIGNAL};
use tg_plugin::Tone;

const SCANNING: &str = "wpa_state=SCANNING\n";
const BOTH: &str = "2.4 + 5 GHz";
const WAITS: &str = "5 GHz locked: drone connected or flying";

/// Knows Attic (number 0) and Barn (1), both on `band`.
fn knows(name: &str, band: &str) -> Bench {
    let mut b = new(name);
    fake(&b, "STATUS", SCANNING);
    fake(&b, "SIGNAL_POLL", "RSSI=-50\nFREQUENCY=5180\n");
    for (key, value) in [
        ("mode", "join"),
        ("ssid", "Attic"),
        ("band", band),
        ("ssid_2", "Barn"),
    ] {
        b.core.set("network", key, value).unwrap();
    }
    b
}
/// What Home says of DJI's link.
/// A lost one was armed when its link went.
fn aircraft(b: &Bench, linked: i32, armed: i32, lost: i32) {
    let text = format!(
        "boot=abc\npid=5\nlinked={linked}\narmed={armed}\nlost={lost}\naloft={lost}\nat=100000\n"
    );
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
/// Near, for all anybody knows, and no video.
const UNKNOWN: (i32, i32, i32) = (-1, -1, 0);
fn may_be_near(b: &Bench) {
    aircraft(b, UNKNOWN.0, UNKNOWN.1, UNKNOWN.2);
}
fn allows_5(b: &Bench) -> bool {
    has(b, "SCAN") || log(b).iter().any(|l| l.ends_with(" 5700"))
}
/// It does not wait: it searches, and only on 2.4 GHz.
fn searches_on_2_4(b: &mut Bench) {
    b.until("it searches", |b| !searches(b).is_empty());
    some_time(b, 600);
    let conf = faked(b, "conf");
    let (_, blocks) = conf.split_once("network=").unwrap();
    assert!(
        !blocks.contains(" 5") && !blocks.contains("disabled=1"),
        "{blocks}"
    );
    let on_5 = |s: &&String| *s == "SCAN" || s.contains(",5") || s.contains("-5900");
    assert_eq!(searches(b).iter().find(on_5), None);
    assert_ne!(note(b), WAITS);
}

#[test]
fn it_goes_on_with_2_4_and_takes_5_later() {
    let mut b = knows("a-waits", BOTH);
    may_be_near(&b);
    b.core.switch("network", true);
    searches_on_2_4(&mut b);
    aircraft(&b, 0, 0, 0);
    b.until("5 GHz too", allows_5);
    connected(&b, 1);
    b.until("joined", |b| b.core.network().is_some());
}

#[test]
fn a_new_round_does_not_search_on_5_with_an_aircraft_near() {
    let mut b = knows("a-round", BOTH);
    b.core.set("network", "ssid_2", "").unwrap();
    fake(&b, "SIGNAL_POLL", "FREQUENCY=5180\n");
    fake(&b, "STATUS", "wpa_state=COMPLETED\nid=0\n");
    fake(&b, "lease", "");
    b.on("network");
    tells(&mut b, "No IP address");
    may_be_near(&b);
    // its connection may be there until the next look
    fake(&b, "STATUS", SCANNING);
    some_time(&mut b, 400);
    let before = log(&b).len();
    let end = Instant::now() + Duration::from_millis(2500);
    b.until("some time", |_| Instant::now() > end);
    let since = log(&b).split_off(before);
    let on_5 = |l: &String| l == "SCAN" || l.contains("-5900") || l.contains(",5");
    assert!(!since.iter().any(on_5), "{since:?}");
    aircraft(&b, 0, 0, 0);
    b.until("again", |b| {
        log(b)[before..].iter().any(|l| l.ends_with(" 5700"))
    });
}

#[test]
fn a_hotspot_on_5_waits() {
    let mut b = new("a-hotspot");
    b.core.set("network", "mode", "hotspot").unwrap();
    b.core.set("network", "hotspot_5g", "on").unwrap();
    may_be_near(&b);
    b.on("network");
    b.until("told", |b| note(b) == WAITS);
    assert_eq!(b.status("network").tone, Tone::Warning);
    some_time(&mut b, 600);
    assert!(b.core.network().is_none() && faked(&b, "conf").is_empty());
    aircraft(&b, 0, 0, 0);
    up(&mut b);
    b.until("the note is gone", |b| note(b) != WAITS);
    // one that is up stays
    may_be_near(&b);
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
    let mut b = knows("a-minute", BOTH);
    fs::write(b.dir.join("proc/uptime"), "12.50 40.00\n").unwrap();
    b.core.switch("network", true);
    searches_on_2_4(&mut b);
    fs::write(b.dir.join("proc/uptime"), "61.00 90.00\n").unwrap();
    b.until("5 GHz too", allows_5);
}

#[test]
fn it_does_not_go_on_without_its_program() {
    let mut b = knows("a-program", BOTH);
    may_be_near(&b);
    b.core.switch("network", true);
    searches_on_2_4(&mut b);
    ends_for_good(&mut b);
}

/// What Analog says (`forks/analog/radio_say.h`): never whether the aircraft is armed.
fn analog(b: &Bench, video: i32) {
    let text = format!("source=analog\nchannel=R5\nmhz=5806\nvideo={video}\nsignal=3\nat=99000\n");
    fs::write(b.dir.join("new"), text).unwrap();
    fs::rename(b.dir.join("new"), b.dir.join("run/radio/status")).unwrap();
}
fn wants(b: &Bench, source: &str) {
    let text = format!("boot=abc\nseq=1\nsource={source}\nup=0\n");
    fs::write(b.dir.join("new"), text).unwrap();
    fs::rename(b.dir.join("new"), b.dir.join("run/radio/want")).unwrap();
}

/// Its picture may be one in flight.
#[test]
fn it_comes_back_after_an_analog_picture() {
    let mut b = knows("a-analog", "2.4 GHz");
    fake(&b, "SIGNAL_POLL", SIGNAL);
    connected(&b, 0);
    wants(&b, "analog");
    analog(&b, 1);
    up(&mut b);
    let first = faked(&b, "daemon");
    kill(&first);
    b.until("told", |b| b.status("network").detail == "Wi-Fi stopped");
    some_time(&mut b, 800);
    assert_eq!(faked(&b, "daemon"), first);
    // Analog goes on without one
    analog(&b, 0);
    b.until("up again", |b| b.core.network().is_some());
}

/// The try began while the interface was there. While it waits for the drone, Analog starts and the interface goes.
#[test]
fn nothing_is_loaded_beside_analog_after_a_long_wait() {
    let mut b = new("a-long");
    fs::create_dir_all(b.dir.join("data/misc/wifi")).unwrap();
    fs::write(b.dir.join("data/misc/wifi/wifi_board_config.ini"), "x").unwrap();
    for (key, value) in [("mode", "hotspot"), ("hotspot_5g", "on")] {
        b.core.set("network", key, value).unwrap();
    }
    up(&mut b);
    may_be_near(&b);
    kill(&faked(&b, "daemon"));
    b.until("told", |b| note(b) == WAITS);
    wants(&b, "analog");
    analog(&b, 1);
    fs::remove_dir_all(b.dir.join("sys/class/net/wlan0")).unwrap();
    aircraft(&b, 0, 0, 0);
    some_time(&mut b, 1200);
    let loads = |b: &Bench| log(b).iter().filter(|l| l.starts_with("insmod")).count();
    assert_eq!(loads(&b), 0);
    assert_eq!(b.status("network").detail, "Wi-Fi stopped");
    b.off("network");
    assert_eq!(loads(&b), 0);
    // and once more, to its end
    wants(&b, "none");
    fs::remove_file(b.dir.join("run/radio/status")).unwrap();
    fs::create_dir_all(b.dir.join("sys/class/net/wlan0/wireless")).unwrap();
    up(&mut b);
    may_be_near(&b);
    kill(&faked(&b, "daemon"));
    b.until("told", |b| note(b) == WAITS);
    wants(&b, "analog");
    fs::remove_dir_all(b.dir.join("sys/class/net/wlan0")).unwrap();
    aircraft(&b, 0, 0, 0);
    some_time(&mut b, 600);
    assert_eq!(loads(&b), 0);
    wants(&b, "none");
    b.until("up again", |b| b.core.network().is_some());
    assert_eq!(loads(&b), 2);
}

fn loads(b: &Bench) -> usize {
    log(b).iter().filter(|l| l.starts_with("insmod")).count()
}

/// The first start, and one by hand after it failed: by the same rule as a later try.
#[test]
fn no_driver_is_loaded_beside_a_receiver_or_a_drone_at_the_first_start() {
    let mut b = knows("a-first", "2.4 GHz");
    fake(&b, "SIGNAL_POLL", SIGNAL);
    connected(&b, 0);
    fs::create_dir_all(b.dir.join("data/misc/wifi")).unwrap();
    fs::write(b.dir.join("data/misc/wifi/wifi_board_config.ini"), "x").unwrap();
    fs::remove_dir_all(b.dir.join("sys/class/net/wlan0")).unwrap();
    wants(&b, "analog");
    analog(&b, 1);
    b.core.switch("network", true);
    b.until("told", |b| {
        b.status("network").detail == RECEIVES || loads(b) > 0
    });
    some_time(&mut b, 600);
    assert_eq!(loads(&b), 0);
    b.off("network");
    wants(&b, "none");
    fs::remove_file(b.dir.join("run/radio/status")).unwrap();
    // failed, and then switched on by hand
    fs::write(b.dir.join("proc/5/comm"), "hostapd\n").unwrap();
    fs::write(b.dir.join("proc/5/stat"), "5 (hostapd) S 1\n").unwrap();
    b.core.switch("network", true);
    b.fails("network", "Wi-Fi is on");
    fs::write(b.dir.join("proc/5/comm"), "").unwrap();
    aircraft(&b, 1, 0, 0);
    b.core.switch("network", true);
    b.until("told", |b| {
        b.status("network").detail == RECEIVES || loads(b) > 0
    });
    some_time(&mut b, 600);
    assert_eq!(loads(&b), 0);
    aircraft(&b, 0, 0, 0);
    b.until("up", |b| b.core.network().is_some());
    assert_eq!(loads(&b), 2);
}
const RECEIVES: &str = "Receiver on or drone connected";

/// Somebody else made it while this waited.
#[test]
fn a_driver_that_came_meanwhile_is_not_loaded_again() {
    let mut b = knows("a-came", "2.4 GHz");
    fake(&b, "SIGNAL_POLL", SIGNAL);
    connected(&b, 0);
    fs::create_dir_all(b.dir.join("data/misc/wifi")).unwrap();
    fs::write(b.dir.join("data/misc/wifi/wifi_board_config.ini"), "x").unwrap();
    fs::remove_dir_all(b.dir.join("sys/class/net/wlan0")).unwrap();
    wants(&b, "analog");
    b.core.switch("network", true);
    b.until("told", |b| b.status("network").detail == RECEIVES);
    // the driver first, and its interface only later
    fs::create_dir_all(b.dir.join("sys/module/cfg80211")).unwrap();
    fs::create_dir_all(b.dir.join("sys/module/sprdwl_ng")).unwrap();
    wants(&b, "none");
    some_time(&mut b, 600);
    assert_eq!(loads(&b), 0);
    fs::create_dir_all(b.dir.join("sys/class/net/wlan0/wireless")).unwrap();
    b.until("up", |b| b.core.network().is_some());
    assert_eq!(loads(&b), 0);
}

/// Making the link anew may load a driver.
#[test]
fn it_comes_back_after_the_flight() {
    let mut b = knows("a-after", "2.4 GHz");
    fake(&b, "SIGNAL_POLL", SIGNAL);
    connected(&b, 0);
    aircraft(&b, 1, 1, 0);
    up(&mut b);
    let first = faked(&b, "daemon");
    kill(&first);
    b.until("told", |b| b.status("network").detail == "Wi-Fi stopped");
    some_time(&mut b, 800);
    assert_eq!(faked(&b, "daemon"), first);
    aircraft(&b, 1, 0, 0);
    b.until("up again", |b| b.core.network().is_some());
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
fn a_connection_stays_and_is_not_searched_for_on_5_again() {
    let mut b = knows("a-stays", BOTH);
    connected(&b, 1);
    up(&mut b);
    may_be_near(&b);
    b.until("held", |b| has(b, "STA_AUTOCONNECT 0"));
    some_time(&mut b, 600);
    assert!(b.core.network().is_some() && !has(&b, "DISCONNECT"));
    let before = log(&b).len();
    fake(&b, "STATUS", SCANNING);
    b.until("2.4 GHz", |b| has(b, "STA_AUTOCONNECT 1"));
    b.until("it searches", |b| has(b, "REASSOCIATE"));
    let since = log(&b).split_off(before);
    let first = since.iter().position(|l| l == "REASSOCIATE").unwrap();
    let lists = since[..first]
        .iter()
        .filter(|l| l.contains("freq_list 2412 "));
    assert_eq!(lists.count(), 2, "first both of them, {since:?}");
    assert!(!since.iter().any(|l| l == "SCAN" || l.contains(" 5")));
    fake(&b, "SIGNAL_POLL", SIGNAL);
    connected(&b, 1);
    some_time(&mut b, 600);
    assert_eq!(address(&b), "192.168.1.50", "the address outlives it");
}

#[test]
fn one_lost_while_it_was_armed_is_still_flying() {
    let mut b = knows("a-lost", BOTH);
    aircraft(&b, 0, -1, 1);
    b.core.switch("network", true);
    searches_on_2_4(&mut b);
    some_time(&mut b, 1500);
    assert!(!allows_5(&b));
    // Home's time for it is over
    aircraft(&b, 0, -1, 0);
    b.until("5 GHz too", allows_5);
}

/// One that is switched off with its motors off: nobody knows whether it was armed, and that locks nothing.
#[test]
fn a_lost_one_that_nobody_knows_to_be_armed_does_not_count() {
    let mut b = knows("a-mini", BOTH);
    let said = "boot=abc\npid=5\nlinked=0\narmed=-1\nlost=1\naloft=0\nlosses=1\nunit=0\nowes=1\ntype=126\naircraft=Mini 4 Pro\nat=100000\n";
    fs::write(b.dir.join("run/radio/dji"), said).unwrap();
    b.core.switch("network", true);
    b.until("5 GHz too", allows_5);
}

#[test]
fn a_lost_one_counts_until_the_user_answers() {
    let mut b = knows("a-answer", BOTH);
    // "disarmed" proves nothing
    aircraft(&b, 0, 0, 2);
    b.core.switch("network", true);
    searches_on_2_4(&mut b);
    answered(&b, "abc", 1);
    some_time(&mut b, 1500);
    answered(&b, "old", 2);
    some_time(&mut b, 1500);
    assert!(!allows_5(&b));
    answered(&b, "abc", 2);
    b.until("5 GHz too", allows_5);
}

#[test]
fn the_last_words_of_djis_program_count() {
    let all = [
        "pid=6\nlinked=1\narmed=1\nlost=0\n",
        "pid=6\nlinked=1\narmed=0\nlost=0\n",
        "pid=6\nlinked=0\narmed=-1\nlost=1\naloft=1\n",
        "pid=5\nlinked=0\narmed=-1\nlost=1\naloft=1\n",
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
        let mut b = knows(&format!("a-last-{n}"), BOTH);
        fs::write(b.dir.join("run/radio/dji"), &said).unwrap();
        b.core.switch("network", true);
        searches_on_2_4(&mut b);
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
        let mut b = knows(&format!("a-unknown-{n}"), BOTH);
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
        let mut b = knows(&format!("a-receiver-{n}"), BOTH);
        fs::create_dir_all(b.dir.join(folder)).unwrap();
        let flying = b.dir.join(folder).join("flying");
        fs::write(&flying, "").unwrap();
        if folder.contains("fifth") {
            // nobody said that it is a receiver: its note of this start does
            fs::write(flying.with_file_name("radio"), "abc\n").unwrap();
        }
        b.core.switch("network", true);
        searches_on_2_4(&mut b);
        fs::remove_file(&flying).unwrap();
        // else it still has the radio
        let _ = fs::remove_file(flying.with_file_name("radio"));
        b.until("5 GHz too", allows_5);
        b.off("network");
    }
}

/// The user wants the other one: it is searched for on 2.4 GHz.
#[test]
fn a_press_near_an_aircraft_goes_to_2_4() {
    let mut b = knows("a-press", BOTH);
    connected(&b, 1);
    up(&mut b);
    b.until("shown", |b| {
        b.status("network").detail.starts_with("Barn  ·  ")
    });
    may_be_near(&b);
    fake(&b, "STATUS", SCANNING);
    let before = searches(&b).len();
    assert!(b.core.press("network", "use-1"));
    b.until("it searches", |b| searches(b).len() > before);
    let conf = faked(&b, "conf");
    assert!(!conf.split_once("network=").unwrap().1.contains(" 5"));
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

#[test]
fn one_that_is_heard_on_5_is_not_tried_with_an_aircraft_near() {
    let mut b = knows("a-heard", BOTH);
    fake(&b, "SCAN_RESULTS", "aa\t5180\t-40\t[WPA2]\tAttic\n");
    may_be_near(&b);
    b.core.switch("network", true);
    searches_on_2_4(&mut b);
    some_time(&mut b, 1500);
    assert!(!log(&b).iter().any(|l| l.starts_with("DISABLE")));
    aircraft(&b, 0, 0, 0);
    b.until("tried", |b| has(b, "DISABLE_NETWORK 0"));
}

#[test]
fn allowed_near_an_aircraft_it_is_still_2_4() {
    let mut b = knows("a-allow", "2.4 GHz");
    b.core.set("network", "ssid_2", "").unwrap();
    fake(&b, "SCAN_RESULTS", "aa\t5180\t-40\t[WPA2]\tAttic\n");
    may_be_near(&b);
    b.core.switch("network", true);
    says(&mut b, "Only on 5 GHz", "Channel 36");
    let before = log(&b).len();
    assert!(b.core.press("network", "allow"));
    some_time(&mut b, 2000);
    let since = log(&b).split_off(before);
    assert_eq!(b.core.settings("network")["band"], BOTH);
    let on_5 = |l: &String| l == "SCAN" || l.contains("-5900") || l.contains(",5");
    assert!(!since.iter().any(on_5), "{since:?}");
}
