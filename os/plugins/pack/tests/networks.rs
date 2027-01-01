//! Network with several known networks, and the command that adds them from a computer. As in `network.rs` nothing touches
//! the Wi-Fi of this computer. Names and passwords are made up.

mod bench;
mod radio;

use std::fs;
use std::io::Write;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use bench::Bench;
use radio::{address, ends_for_good, fake, faked, log, new, says, tells, up, SIGNAL};
use tg_core::channel::Channel;
use tg_core::Phase;
use tg_plugin::Tone;

const PASSWORDS: [&str; 3] = ["made-up-1", "made-up-2", "made-up-3"];
const ALL: [(&str, &str); 9] = [
    ("mode", "join"),
    ("band", "2.4 + 5 GHz"),
    ("ssid", "Attic"),
    ("psk", PASSWORDS[0]),
    ("ssid_2", "Barn"),
    ("psk_2", PASSWORDS[1]),
    ("ssid_4", "Cellar"),
    ("psk_4", PASSWORDS[2]),
    ("known", "4"),
];
const SCANNING: &str = "wpa_state=SCANNING\n";

/// Knows three networks: numbers 0, 1 and 2 for wpa_supplicant.
fn knows(name: &str) -> Bench {
    let mut b = new(name);
    fake(&b, "SIGNAL_POLL", SIGNAL);
    for (key, value) in ALL {
        b.core.set("network", key, value).unwrap();
    }
    b
}
fn connected(b: &Bench, id: u32) {
    fake(
        b,
        "STATUS",
        &format!("wpa_state=COMPLETED\nid={id}\nfreq=2437\n"),
    );
}
fn wrong(b: &Bench, id: u32) {
    let event = format!("<3>CTRL-EVENT-SSID-TEMP-DISABLED id={id} ssid=\"x\" auth_failures=1 duration=10 reason=WRONG_KEY\n");
    fake(b, "events", &event);
}
/// The names wpa_supplicant got, the one that it takes first in front.
fn order(b: &Bench) -> Vec<String> {
    let conf = faked(b, "conf");
    let of = |key: &str| -> Vec<String> {
        let values = conf.lines().filter_map(|l| l.strip_prefix(key));
        values.map(|v| v.trim_matches('"').to_string()).collect()
    };
    let priorities = of("priority=")
        .into_iter()
        .map(|p| p.parse::<i32>().unwrap());
    let mut all: Vec<(i32, String)> = priorities.zip(of("ssid=")).collect();
    all.sort_by_key(|(priority, _)| -priority);
    all.into_iter().map(|(_, name)| name).collect()
}
fn asked(b: &Bench, what: &str) -> bool {
    log(b).iter().any(|l| l == what)
}
fn rows(b: &Bench) -> Vec<(String, String)> {
    let view = b.core.view().next().unwrap();
    let all = view.page.rows.iter();
    all.map(|r| (r.label.clone(), r.value.clone())).collect()
}
fn row(b: &Bench, name: &str) -> String {
    // behind its number
    let is_it = |label: &str| label.split_once("  ").map_or(label, |(_, name)| name) == name;
    let found = rows(b).into_iter().find(|(label, _)| is_it(label));
    found.map(|(_, value)| value).unwrap_or_default()
}
fn no_password_in(text: &str) {
    for password in PASSWORDS {
        assert!(!text.contains(password), "a password is shown");
    }
}

#[test]
fn the_numbers_are_the_order() {
    let mut b = knows("k-order");
    // from an earlier version
    let last = b.dir.join("data/network/last");
    fs::create_dir_all(last.parent().unwrap()).unwrap();
    fs::write(&last, "Cellar").unwrap();
    connected(&b, 2);
    up(&mut b);
    assert_eq!(order(&b), ["Attic", "Barn", "Cellar"]);
    b.until("shown", |b| row(b, "Cellar") == "Connected");
    assert_eq!(b.status("network").text, "Cellar");
    assert_eq!(
        b.status("network").tone,
        Tone::Good,
        "it may be on 5 GHz, and is on 2.4"
    );
    assert_eq!(row(&b, "Attic"), "Known");
    b.until("the signal", |b| row(b, "Signal") == "-50 dBm");
    let labels: Vec<String> = rows(&b).into_iter().map(|(label, _)| label).collect();
    assert_eq!(
        labels[..4],
        ["1  Attic", "2  Barn", "4  Cellar", "Move Cellar up"]
    );
    assert!(!last.exists());
    // the last one does not come first
    b.off("network");
    up(&mut b);
    assert_eq!(order(&b), ["Attic", "Barn", "Cellar"]);
}

#[test]
fn a_wrong_password_is_told_and_the_next_one_joined() {
    let mut b = knows("k-wrong");
    fake(&b, "STATUS", SCANNING);
    wrong(&b, 0);
    b.on("network");
    b.until("the event is told", |b| faked(b, "events").is_empty());
    connected(&b, 1);
    fake(
        &b,
        "SIGNAL_POLL",
        "RSSI=-50\nFREQUENCY=5500\nWIDTH=20 MHz\n",
    );
    b.until("joined", |b| b.core.network().is_some());
    b.until("told", |b| row(b, "Attic") == "Wrong password");
    assert_eq!(
        (
            b.status("network").text.as_str(),
            row(&b, "Channel").as_str()
        ),
        ("On 5 GHz", "100"),
        "why it is orange"
    );
    let detail = b.status("network").detail;
    assert!(
        detail.starts_with("Barn  ·  ")
            && detail.contains("5 GHz may interfere with DJI and analog"),
        "{detail}"
    );
    let view = b.core.view().next().unwrap();
    no_password_in(&format!("{:?} {:?} {:?}", view.status, view.page, log(&b)));
}

#[test]
fn none_of_them() {
    let mut b = knows("k-none");
    b.core.set("network", "band", "2.4 + 5 GHz").unwrap();
    fake(&b, "STATUS", SCANNING);
    b.on("network");
    tells(&mut b, "No known network in range");
    wrong(&b, 1);
    fake(
        &b,
        "SCAN_RESULTS",
        "bssid / f\naa\t5745\t-40\t[WPA2]\tAttic\n",
    );
    let why = "Not connected. network 1: only on channel 149; network 2: wrong password. Others out of range";
    says(&mut b, "Only on channel 149", why);
    // the page's row follows a moment after the text
    b.until("the row", |b| row(b, "Barn") == "Wrong password");
    // and round again, without the user
    connected(&b, 1);
    fake(&b, "SIGNAL_POLL", "FREQUENCY=5180\n");
    b.until("joined", |b| row(b, "Barn") == "Connected");
    assert_eq!((b.phase("network"), starts(&b)), (Phase::On, 1));
}

#[test]
fn one_without_addresses_is_left_out() {
    let mut b = knows("k-lease");
    connected(&b, 0);
    fake(&b, "lease", "");
    b.on("network");
    b.until("left out", |b| log(b).contains(&"DISABLE_NETWORK 0".into()));
    fake(&b, "lease", "192.168.7.9 24 3600");
    connected(&b, 1);
    fake(&b, "SIGNAL_POLL", "FREQUENCY=5180\n");
    b.until("joined", |b| address(b) == "192.168.7.9");
    b.until("told", |b| row(b, "Attic") == "No IP address");
    assert_eq!(row(&b, "Barn"), "Connected");
}

#[test]
fn one_that_was_left_out_is_not_taken_again() {
    let mut b = knows("k-lags");
    connected(&b, 0);
    fake(&b, "lease", "");
    b.on("network");
    b.until("left out", |b| log(b).contains(&"DISABLE_NETWORK 0".into()));
    // wpa_supplicant still says that it is connected to it
    fake(&b, "lease", "192.168.7.9 24 3600");
    let end = Instant::now() + Duration::from_millis(600);
    b.until("some time", |_| Instant::now() > end);
    assert!(b.core.network().is_none());
    connected(&b, 2);
    b.until("joined", |b| row(b, "Cellar") == "Connected");
}

#[test]
fn it_moves_to_another_one_with_a_new_address() {
    let mut b = knows("k-moves");
    connected(&b, 0);
    up(&mut b);
    fake(&b, "STATUS", SCANNING);
    fake(&b, "lease", "10.0.0.7 24 3600");
    connected(&b, 2);
    b.until("moved", |b| address(b) == "10.0.0.7");
    b.until("shown", |b| row(b, "Cellar") == "Connected");
    assert_eq!(
        (b.phase("network"), row(&b, "Attic")),
        (Phase::On, "Known".into())
    );
    assert_eq!(faked(&b, "address"), "10.0.0.7/24");
}

fn starts(b: &Bench) -> usize {
    let all = log(b);
    all.iter()
        .filter(|l| l.starts_with("wpa_supplicant"))
        .count()
}

#[test]
fn a_new_one_waits_until_this_connection_ends() {
    let mut b = knows("k-new");
    connected(&b, 0);
    up(&mut b);
    b.until("shown", |b| row(b, "Attic") == "Connected");
    b.core.set("network", "ssid_3", "Den").unwrap();
    b.until("shown too", |b| row(b, "Den") == "Known");
    assert!(b.core.network().is_some() && starts(&b) == 1);
    fake(&b, "STATUS", SCANNING);
    b.until("started again", |b| starts(b) == 2);
    connected(&b, 2);
    b.until("joined", |b| b.status("network").text == "Den");
    assert_eq!(order(&b), ["Attic", "Barn", "Den", "Cellar"]);
    // its own password changes: that one ends
    b.core.set("network", "psk_3", "made-up-4").unwrap();
    b.until("started again", |b| starts(b) == 3);
}

#[test]
fn a_pressed_one_is_joined_now_and_the_order_stays() {
    let mut b = knows("k-press");
    connected(&b, 0);
    up(&mut b);
    b.until("shown", |b| row(b, "Attic") == "Connected");
    assert!(b.core.press("network", "use-1"));
    connected(&b, 2);
    assert!(b.core.press("network", "use-4"));
    b.until("again", |b| starts(b) == 2 && b.core.network().is_some());
    assert_eq!(order(&b), ["Cellar", "Attic", "Barn"]);
    // of three, the third has the lowest priority again
    b.until("only this time", |b| asked(b, "SET_NETWORK 2 priority 1"));
    b.off("network");
    connected(&b, 0);
    up(&mut b);
    assert_eq!(order(&b), ["Attic", "Barn", "Cellar"]);
}

#[test]
fn one_is_moved_and_the_connection_stays() {
    let mut b = knows("k-move");
    connected(&b, 2);
    up(&mut b);
    b.until("shown", |b| row(b, "Cellar") == "Connected");
    assert!(b.core.press("network", "up"));
    b.until("moved", |b| rows(b)[1].0 == "2  Cellar");
    // pressed again: the same one
    assert!(b.core.press("network", "up"));
    b.until("moved", |b| rows(b)[0].0 == "1  Cellar");
    assert_eq!(row(&b, "Cellar"), "Connected");
    let now = b.core.settings("network");
    let of = |keys: [&str; 2]| keys.map(|k| now[k].clone());
    assert_eq!(of(["ssid", "psk"]), ["Cellar", PASSWORDS[2]]);
    assert_eq!(of(["ssid_2", "psk_2"]), ["Attic", PASSWORDS[0]]);
    assert_eq!(of(["ssid_4", "psk_4"]), ["Barn", PASSWORDS[1]]);
    assert_eq!(now["band"], "2.4 + 5 GHz", "it belongs to none of them");
    let end = Instant::now() + Duration::from_millis(2500);
    b.until("some time", |_| Instant::now() > end);
    assert!(b.core.network().is_some() && starts(&b) == 1);
    // the new order counts as soon as this connection is lost
    fake(&b, "STATUS", SCANNING);
    b.until("started again", |b| starts(b) == 2);
    // it says that it has started before it reads them
    b.until("in the new order", |b| {
        order(b) == ["Cellar", "Attic", "Barn"]
    });
}

#[test]
fn a_new_round_leaves_out_what_does_not_work_and_goes_on() {
    let mut b = knows("k-passes");
    connected(&b, 2);
    up(&mut b);
    fake(&b, "STATUS", SCANNING);
    let end = Instant::now() + Duration::from_millis(300);
    b.until("some time", |_| Instant::now() > end);
    // the first one is back, and useless
    fake(&b, "lease", "");
    connected(&b, 0);
    b.until("left out", |b| asked(b, "DISABLE_NETWORK 0"));
    fake(&b, "STATUS", SCANNING);
    let end = Instant::now() + Duration::from_millis(600);
    b.until("some time", |_| Instant::now() > end);
    assert!(!asked(&b, "ENABLE_NETWORK 0"), "it would never get further");
    fake(&b, "lease", "192.168.7.9 24 3600");
    fake(&b, "SIGNAL_POLL", "FREQUENCY=5180\n");
    connected(&b, 1);
    b.until("the next one", |b| address(b) == "192.168.7.9");
    b.until("shown", |b| row(b, "Barn") == "Connected");
}

#[test]
fn a_fault_of_the_goggles_is_no_reason_to_go_on() {
    let mut b = knows("k-fault");
    connected(&b, 0);
    up(&mut b);
    ends_for_good(&mut b);
}

#[test]
fn after_a_loss_it_begins_with_the_first_again() {
    let mut b = knows("k-round");
    connected(&b, 0);
    fake(&b, "lease", "");
    b.on("network");
    b.until("left out", |b| asked(b, "DISABLE_NETWORK 0"));
    fake(&b, "lease", "192.168.7.9 24 3600");
    connected(&b, 2);
    b.until("joined", |b| row(b, "Cellar") == "Connected");
    // it stays there, also with the first one near
    let end = Instant::now() + Duration::from_millis(600);
    b.until("some time", |_| Instant::now() > end);
    assert!(!asked(&b, "ENABLE_NETWORK 0"));
    fake(&b, "STATUS", SCANNING);
    b.until("a new round", |b| asked(b, "ENABLE_NETWORK 0"));
    connected(&b, 0);
    b.until("the first", |b| row(b, "Attic") == "Connected");
    assert_eq!((b.phase("network"), starts(&b)), (Phase::On, 1));
}

#[test]
fn one_that_cannot_be_used_is_not_pressed() {
    let mut b = knows("k-unusable");
    b.core.set("network", "psk_2", "short").unwrap();
    connected(&b, 0);
    up(&mut b);
    b.until("shown", |b| row(b, "Barn") == "Not usable");
    assert!(b.core.press("network", "use-2"));
    let end = Instant::now() + Duration::from_millis(600);
    b.until("some time", |_| Instant::now() > end);
    assert!(b.core.network().is_some() && starts(&b) == 1);
}

#[test]
fn one_that_goes_right_after_the_address_leaves_the_others() {
    let mut b = knows("k-goes");
    connected(&b, 0);
    fake(&b, "after-lease", SCANNING);
    b.on("network");
    b.until("left out", |b| log(b).contains(&"DISABLE_NETWORK 0".into()));
    connected(&b, 2);
    b.until("joined", |b| b.core.network().is_some());
    b.until("told", |b| row(b, "Attic") == "Out of range");
    b.until("shown", |b| row(b, "Cellar") == "Connected");
}

#[test]
fn one_that_moved_right_after_the_address_is_taken() {
    let mut b = knows("k-moved");
    connected(&b, 0);
    let moved = "wpa_state=COMPLETED\nid=2\nfreq=2437\n";
    fake(&b, "after-lease", moved);
    b.on("network");
    b.until("joined", |b| row(b, "Cellar") == "Connected");
    assert_eq!(row(&b, "Attic"), "Known");
    assert!(!log(&b).iter().any(|l| l.starts_with("DISABLE")));
}

/// Runs the command while the core answers.
fn command(b: &mut Bench, channel: &mut Channel, args: &[&str], input: &str) -> Output {
    let mut child: Child = Command::new(bench::PACK)
        .arg("network")
        .args(args)
        .env("TG_RUN_ROOT", b.dir.join("run"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // it may refuse before it reads
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    while child.try_wait().unwrap().is_none() {
        let changed = b.core.step();
        channel.step(&mut b.core, changed);
        std::thread::sleep(Duration::from_millis(5));
    }
    child.wait_with_output().unwrap()
}
fn said(output: &Output) -> String {
    let both = [&output.stdout[..], &output.stderr[..]].concat();
    String::from_utf8(both).unwrap()
}

#[test]
fn from_a_computer() {
    let mut b = new("k-pc");
    fs::create_dir_all(b.dir.join("run/core")).unwrap();
    let mut channel = Channel::open(&b.dir.join("run/core/core.sock")).unwrap();
    b.core.set("network", "ssid", "Attic").unwrap();
    b.core.set("network", "psk", PASSWORDS[0]).unwrap();
    let mut run = |args: &[&str], input: &str| {
        let output = command(&mut b, &mut channel, args, input);
        no_password_in(&said(&output));
        (
            output.status.success(),
            said(&output),
            b.core.settings("network"),
        )
    };
    let (well, text, now) = run(&["--add", "The barn", "both"], "made-up-2\r\n");
    assert!(
        well && text.starts_with("Network 2 is known: The barn\nNetwork makes a hotspot")
            && text.ends_with("\nAll networks: 2.4 + 5 GHz\n"),
        "{text}"
    );
    assert_eq!(
        [&now["ssid_2"], &now["psk_2"], &now["band"]],
        ["The barn", PASSWORDS[1], "2.4 + 5 GHz"]
    );
    assert_eq!(
        (now["ssid"].as_str(), now["psk"].as_str()),
        ("Attic", PASSWORDS[0])
    );
    let (_, _, now) = run(&["--add", "The barn"], PASSWORDS[2]);
    assert_eq!(
        (
            now["psk_2"].as_str(),
            now["ssid_3"].as_str(),
            now["band"].as_str()
        ),
        (PASSWORDS[2], "", "2.4 + 5 GHz"),
        "changed, and the band stays"
    );
    let (well, text, now) = run(&["--add", "Den"], "short\n");
    assert!(
        !well && text.contains("8 to 63") && now["ssid_3"].is_empty(),
        "{text}"
    );
    let (_, text, _) = run(&["--list"], "");
    assert_eq!(text, "1  Attic\n2  The barn\nAll networks: 2.4 + 5 GHz\n");
    for n in 3..=8 {
        assert!(run(&["--add", &format!("n{n}")], "\n").0);
    }
    let (well, text, _) = run(&["--add", "n9"], "made-up-3\n");
    assert!(!well && text.contains("Limit of 8"), "{text}");
    let (well, _, now) = run(&["--forget", "The barn"], "");
    assert!(well && now["ssid_2"].is_empty() && now["psk_2"].is_empty());
    assert!(!run(&["--forget", "The barn"], "").0);
    let kept = fs::read_to_string(b.dir.join("choices.json")).unwrap();
    assert!(!kept.contains(PASSWORDS[2]) && kept.contains(PASSWORDS[0]));
}
