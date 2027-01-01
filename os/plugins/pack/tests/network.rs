//! The Network plugin with made-up network programs: nothing here touches the Wi-Fi of this computer.

#[path = "network/automatic.rs"]
mod automatic;
mod bench;
#[path = "network/clock.rs"]
mod clock;
mod radio;
#[path = "network/searching.rs"]
mod searching;
#[path = "network/timelines.rs"]
mod timelines;

use std::fs;
use std::process::Command;
use std::time::{Duration, Instant};

use bench::Bench;
use radio::{
    address, ends_for_good, fake, faked, goggles, kill, log, new, says, starts, tells, up, SIGNAL,
};
use tg_core::Phase;
use tg_plugin::Tone;

const JOINED: &str = "wpa_state=COMPLETED\nfreq=2437\n";
/// Set to join "Home".
fn joins(name: &str) -> Bench {
    let mut b = new(name);
    fake(&b, "STATUS", JOINED);
    fake(&b, "SIGNAL_POLL", SIGNAL);
    for (key, value) in [("mode", "join"), ("ssid", "Home"), ("psk", "secret12")] {
        b.core.set("network", key, value).unwrap();
    }
    b
}

const RUN: &str = "run/network";
/// tinkerglass's report takes everything in `run` along.
const SECRETS: &str = "data/network";

fn files(b: &Bench) -> Vec<String> {
    let all = [RUN, SECRETS].map(|folder| fs::read_dir(b.dir.join(folder)).unwrap());
    all.into_iter()
        .flatten()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect()
}
fn runs(pid: &str) -> bool {
    let state = Command::new("ps")
        .args(["-o", "stat=", "-p", pid])
        .output()
        .unwrap()
        .stdout;
    !state.is_empty() && !state.starts_with(b"Z")
}
/// Nothing is left but the empty folder for sockets and the hotspot's own password. The
/// interface is down without an address.
fn undone(b: &Bench) -> bool {
    let stays = ["sockets", "hotspot-password"];
    files(b).iter().all(|f| stays.contains(&f.as_str()))
        && !b.dir.join(RUN).join("last").exists()
        && !runs(&faked(b, "daemon"))
        && faked(b, "address").is_empty()
        && log(b).last().unwrap() == DOWN
}
const DOWN: &str = "ip link set wlan0 down";

#[test]
fn a_hotspot_comes_and_goes() {
    let mut b = new("n-hotspot");
    up(&mut b);
    assert_eq!(
        (address(&b), b.core.network().unwrap().interface.as_str()),
        ("192.168.4.1", "wlan0")
    );
    b.until("shown", |b| b.status("network").tone == Tone::Good);
    assert_eq!(b.status("network").text, "Goggles");
    assert_eq!(b.status("network").detail, "192.168.4.1  ·  0 devices");
    let flush = "ip addr flush dev wlan0";
    let steps = [
        flush,
        "hostapd /data/network/hostapd.conf",
        flush,
        "ip addr add 192.168.4.1/24 dev wlan0",
        "ip -4 addr show dev wlan0",
        "ip link set wlan0 up",
        "dnsmasq --keep-in-foreground -C /run/network/dnsmasq.conf",
    ];
    assert_eq!(log(&b), steps);
    use std::os::unix::fs::PermissionsExt;
    let mode = |file| fs::metadata(b.dir.join(file)).unwrap().permissions().mode() & 0o777;
    assert_eq!(
        (
            mode("data/network/hostapd.conf"),
            mode("run/network/dnsmasq.conf")
        ),
        (0o600, 0o600)
    );
    let arp = "IP HW Flags HW Mask Device\n192.168.4.50 0x1 0x2 aa:bb:cc:dd:ee:01 * wlan0\n";
    fs::write(
        b.dir.join("run/network/dnsmasq.leases"),
        "1 aa:bb:cc:dd:ee:01 192.168.4.50 laptop *\n",
    )
    .unwrap();
    fs::write(b.dir.join("proc/net/arp"), arp).unwrap();
    b.until("a device", |b| {
        b.status("network").detail.ends_with("1 device")
    });
    let page = b.core.view().next().unwrap().page.clone();
    assert_eq!(
        page.rows
            .iter()
            .map(|r| r.label.as_str())
            .collect::<Vec<_>>(),
        ["Password", "Channel", "laptop"]
    );
    b.off("network");
    assert!(
        undone(&b) && b.core.network().is_none(),
        "{:?} {:?}",
        files(&b),
        log(&b)
    );
}

/// What the web page asks before it lets somebody in without a login.
#[test]
fn a_network_is_only_trusted_when_the_user_says_so() {
    let mut b = joins("n-trust");
    up(&mut b);
    let trusted = |b: &Bench| b.core.network().unwrap().trusted.clone();
    assert_eq!(trusted(&b), None, "a new one is not");
    b.core.set("network", "login", "off").unwrap();
    b.until("trusted", |b| trusted(b).is_some());
    let found = trusted(&b).unwrap();
    assert_eq!(found.network, Some(0));
    assert_eq!(found.socket, b.dir.join("run/network/sockets/wlan0"));
    b.core.set("network", "login", "on").unwrap();
    b.until("not trusted", |b| trusted(b).is_none());
    // of the hotspot it says nothing
    b.core.set("network", "login", "off").unwrap();
    b.core.set("network", "mode", "hotspot").unwrap();
    b.until("the hotspot", |b| {
        b.core.network().is_some_and(|n| n.address == "192.168.4.1")
    });
    assert_eq!(trusted(&b), None);
    b.core.set("network", "ap_login", "off").unwrap();
    b.until("trusted", |b| {
        trusted(b).is_some_and(|t| t.network.is_none())
    });
    b.off("network");
}

/// The settings of two networks change places one after the other: "no login" comes before the name that it belongs to.
#[test]
fn a_network_never_gets_the_trust_of_another_one() {
    let mut b = joins("n-trust-moves");
    up(&mut b);
    for (key, value) in [
        ("ssid_2", "Barn"),
        ("psk_2", "barn-secret"),
        ("login_2", "off"),
        ("known", "1"),
    ] {
        b.core.set("network", key, value).unwrap();
    }
    let trusted = |b: &Bench| b.core.network().is_some_and(|n| n.trusted.is_some());
    let never_for = |b: &mut Bench, ms: u64| {
        let end = Instant::now() + Duration::from_millis(ms);
        b.until("some time without trust", |b| {
            assert!(!trusted(b), "it is the other one that is trusted");
            Instant::now() >= end
        });
    };
    never_for(&mut b, 2500);
    assert!(b.core.press("network", "down"));
    never_for(&mut b, 2500);
    b.core.set("network", "login_2", "off").unwrap();
    b.until("trusted, at its new place", trusted);
    b.off("network");
}

#[test]
fn djis_own_wifi_is_never_touched() {
    let mut b = new("n-dji");
    let process = b.dir.join("proc/77");
    fs::create_dir(&process).unwrap();
    fs::write(process.join("comm"), "hostapd\n").unwrap();
    fs::write(process.join("stat"), "77 (host) apd) S 1 1").unwrap();
    b.core.switch("network", true);
    b.fails("network", "Wi-Fi is on");
    assert!(log(&b).is_empty() && b.core.network().is_none());
    fs::write(process.join("stat"), "77 (hostapd) Z 1 1").unwrap();
    up(&mut b);
    // it comes while ours is up: ours ends without the interface
    fs::write(process.join("stat"), "77 (hostapd) S 1 1").unwrap();
    b.off("network");
    assert_ne!(log(&b).last().unwrap(), DOWN);
}

#[test]
fn the_driver_is_loaded_and_djis_board_file_stays() {
    for own in [None, Some("DJI's")] {
        let mut b = Bench::new("n-driver", &["network"], |dir| {
            goggles(dir);
            fs::remove_dir_all(dir.join("sys/class/net/wlan0")).unwrap();
            fs::create_dir_all(dir.join("vendor/firmware")).unwrap();
            fs::create_dir_all(dir.join("data/misc/wifi")).unwrap();
            fs::write(dir.join("vendor/firmware/wifi_board_ww.ini"), "world").unwrap();
            if let Some(text) = own {
                fs::write(dir.join("data/misc/wifi/wifi_board_config.ini"), text).unwrap();
            }
        });
        up(&mut b);
        let modules = "insmod /system/lib/modules/";
        assert_eq!(
            log(&b)[..2],
            [
                format!("{modules}cfg80211.ko"),
                format!("{modules}sprdwl_ng.ko")
            ]
        );
        let all: Vec<_> = fs::read_dir(b.dir.join("data/misc/wifi"))
            .unwrap()
            .collect();
        assert_eq!(all.len(), 1);
        let text = fs::read_to_string(b.dir.join("data/misc/wifi/wifi_board_config.ini")).unwrap();
        assert_eq!(text, own.unwrap_or("world"));
    }
}

#[test]
fn killed_at_any_time_it_leaves_nothing() {
    let mut b = new("n-killed");
    up(&mut b);
    let (plugin, hostapd) = (faked(&b, "parent"), faked(&b, "daemon"));
    kill(&plugin);
    b.fails("network", "Crashed");
    assert!(b.core.network().is_none() && !runs(&hostapd));
    b.until("cleared up", undone);
    up(&mut b);
    b.off("network");
    assert!(undone(&b));
}

#[test]
fn without_hostapd_the_hotspot_ends() {
    let mut b = new("n-gone");
    up(&mut b);
    ends_for_good(&mut b);
    b.until("undone", |b| b.core.network().is_none() && undone(b));
    fake(&b, "hostapd.fails", "");
    b.core.switch("network", true);
    b.fails("network", "Hotspot error");
    fs::remove_file(b.dir.join("fake/hostapd.fails")).unwrap();
    fake(&b, "dnsmasq.fails", "");
    let before = starts(&b);
    b.core.switch("network", true);
    b.fails("network", "Wi-Fi stopped");
    assert_eq!(starts(&b), before + 1, "no other try at the first start");
    b.until("undone", undone);
}

/// As DJI's software does it, when the chip has crashed: wpa_supplicant is told to end, and ends well.
#[test]
fn when_its_program_is_ended_it_comes_back() {
    let mut b = joins("n-again");
    up(&mut b);
    let first = faked(&b, "daemon");
    assert!(Command::new("kill").arg(&first).status().unwrap().success());
    b.until("told", |b| {
        b.core.network().is_none() && b.status("network").detail == "Wi-Fi stopped"
    });
    assert_eq!(b.phase("network"), Phase::On);
    b.until("up again", |b| b.core.network().is_some());
    assert_ne!(faked(&b, "daemon"), first);
    b.off("network");
    assert!(undone(&b));
}

/// The radio is held all the time, so that ELRS Backpack does not take it before the link is back.
#[test]
fn the_wifi_stays_held_until_it_is_back() {
    let mut b = joins("n-held");
    up(&mut b);
    let lock = fs::File::open(b.dir.join("run/wifi.lock")).unwrap();
    let is_free = || lock.try_lock().is_ok();
    kill(&faked(&b, "daemon"));
    let end = Instant::now() + Duration::from_secs(20);
    while b.core.network().is_some() {
        b.core.step();
        assert!(Instant::now() < end && !is_free());
    }
    while b.core.network().is_none() {
        b.core.step();
        assert!(Instant::now() < end && !is_free());
        std::thread::sleep(Duration::from_millis(5));
    }
    b.off("network");
    assert!(is_free());
}

/// DJI ended ours for its own.
#[test]
fn it_does_not_come_back_beside_djis_wifi() {
    let mut b = joins("n-djis");
    up(&mut b);
    let before = starts(&b);
    fs::write(b.dir.join("proc/5/comm"), "hostapd\n").unwrap();
    fs::write(b.dir.join("proc/5/stat"), "5 (hostapd) S 1\n").unwrap();
    kill(&faked(&b, "daemon"));
    b.fails("network", "Wi-Fi is on");
    assert_eq!(starts(&b), before);
}

#[test]
fn a_hotspot_in_its_pause_is_down() {
    let mut b = new("n-down");
    up(&mut b);
    kill(&faked(&b, "daemon"));
    b.until("told", |b| b.status("network").detail == "Wi-Fi stopped");
    assert_eq!(b.status("network").text, "Hotspot down");
    b.until("up again", |b| b.core.network().is_some());
}

/// The chip hangs: `ip` fails before wpa_supplicant is told to end.
#[test]
fn a_step_that_fails_first_does_not_end_it() {
    let mut b = joins("n-step");
    fake(&b, "lease", "192.168.1.50 24 2");
    up(&mut b);
    let before = starts(&b);
    fs::write(b.dir.join("fake/ip.flush.once"), "").unwrap();
    fake(&b, "lease", "192.168.1.51 24 2");
    b.until("told", |b| b.status("network").detail == "Wi-Fi error");
    assert_eq!(b.phase("network"), Phase::On);
    b.until("up again", |b| address(b) == "192.168.1.51");
    assert_eq!(starts(&b), before + 1);
}

/// The driver is gone too, and a receiver shows its picture: nothing is loaded beside it.
#[test]
fn without_the_driver_it_waits_for_the_receiver() {
    let mut b = joins("n-picture");
    fs::create_dir_all(b.dir.join("data/misc/wifi")).unwrap();
    fs::write(b.dir.join("data/misc/wifi/wifi_board_config.ini"), "x").unwrap();
    up(&mut b);
    let want = |b: &Bench, source: &str| {
        let text = format!("boot=abc\nseq=1\nsource={source}\nup=0\n");
        fs::write(b.dir.join("run/radio/want"), text).unwrap();
    };
    want(&b, "analog");
    fs::remove_dir_all(b.dir.join("sys/class/net/wlan0")).unwrap();
    kill(&faked(&b, "daemon"));
    b.until("told", |b| b.status("network").detail == "Wi-Fi stopped");
    let end = Instant::now() + Duration::from_millis(800);
    b.until("some time", |_| Instant::now() > end);
    let loads = |b: &Bench| log(b).iter().filter(|l| l.starts_with("insmod")).count();
    assert!(loads(&b) == 0 && b.core.network().is_none());
    want(&b, "none");
    b.until("up again", |b| b.core.network().is_some());
    assert!(loads(&b) > 0);
}

/// It may wait for as long as somebody flies: no password and no address stay, and the interface is down.
#[test]
fn nothing_is_left_while_it_waits() {
    let mut b = joins("n-pause");
    up(&mut b);
    let secrets = |b: &Bench| fs::read_dir(b.dir.join(SECRETS)).unwrap().count();
    assert!(secrets(&b) > 0 && !faked(&b, "address").is_empty());
    let armed = "boot=abc\npid=5\nlinked=1\narmed=1\nlost=0\nat=100000\n";
    fs::write(b.dir.join("run/radio/dji"), armed).unwrap();
    kill(&faked(&b, "daemon"));
    b.until("told", |b| b.status("network").detail == "Wi-Fi stopped");
    let end = Instant::now() + Duration::from_millis(800);
    b.until("some time", |_| Instant::now() > end);
    assert!(b.core.network().is_none());
    assert_eq!((secrets(&b), &*faked(&b, "address")), (0, ""));
    assert_eq!(log(&b).last().unwrap(), DOWN);
}

#[test]
fn off_while_it_waits_is_at_once() {
    let mut b = joins("n-waits");
    up(&mut b);
    kill(&faked(&b, "daemon"));
    b.until("told", |b| b.status("network").detail == "Wi-Fi stopped");
    b.off("network");
    assert!(undone(&b));
}

#[test]
fn a_link_in_place_of_the_sockets_folder_is_refused() {
    let mut b = new("n-link");
    fs::create_dir_all(b.dir.join("run/network")).unwrap();
    fs::create_dir(b.dir.join("else")).unwrap();
    std::os::unix::fs::symlink(b.dir.join("else"), b.dir.join("run/network/sockets")).unwrap();
    b.core.switch("network", true);
    b.fails("network", "Wi-Fi error");
    assert!(!log(&b).iter().any(|line| line.starts_with("hostapd")));
}

#[test]
fn new_settings_start_it_again() {
    let mut b = new("n-settings");
    up(&mut b);
    b.core.set("network", "ssid", "Home").unwrap();
    b.core.set("network", "name", "Mine").unwrap();
    b.core.set("network", "channel", "11").unwrap();
    b.until("down", |b| b.core.network().is_none());
    b.until("up again", |b| {
        b.core.network().is_some() && b.status("network").text == "Mine"
    });
    assert!(faked(&b, "conf").contains("ssid=Mine\nhw_mode=g\nchannel=11\n"));
    let starts = log(&b)
        .iter()
        .filter(|line| line.starts_with("hostapd"))
        .count();
    assert_eq!(starts, 2, "once for all of them");
}

#[test]
fn the_router_gets_the_name() {
    let mut b = joins("n-host");
    b.core.set("network", "name", "Mia's Goggles 3").unwrap();
    up(&mut b);
    let network = b.core.network().unwrap();
    assert_eq!(network.name, "Mia's Goggles 3");
    assert_eq!(network.host, "mia-s-goggles-3");
    let named = |l: &String| l.contains(" -x hostname:mia-s-goggles-3 ");
    assert!(log(&b).iter().any(named), "{:?}", log(&b));
}

/// The address counts more, whatever is wrong with the name.
#[test]
fn an_address_comes_without_the_name_too() {
    for (n, said) in [
        "udhcpc: invalid option -- 'x'",
        "udhcpc: no lease, failing",
        "",
    ]
    .into_iter()
    .enumerate()
    {
        let mut b = joins(&format!("n-nohost{n}"));
        fake(&b, "no-names", said);
        up(&mut b);
        assert_eq!(address(&b), "192.168.1.50");
        let asked: Vec<bool> = log(&b)
            .iter()
            .filter(|l| l.starts_with("busybox udhcpc"))
            .map(|l| l.contains(" -x hostname:"))
            .collect();
        assert_eq!(asked, [true, false], "{said}");
    }
}

#[test]
fn it_joins_a_network() {
    let mut b = joins("n-join");
    up(&mut b);
    assert_eq!(address(&b), "192.168.1.50");
    b.until("shown", |b| b.status("network").tone == Tone::Good);
    assert_eq!(b.status("network").detail, "192.168.1.50  ·  -50 dBm");
    assert!(faked(&b, "conf").contains("psk=\"secret12\""));
    let steps = log(&b);
    assert_eq!(
        steps[..3],
        [
            "ip addr flush dev wlan0",
            "ip link set wlan0 up",
            "wpa_supplicant -Dnl80211 -i wlan0 -c /data/network/wpa_supplicant.conf",
        ]
    );
    assert!(
        steps.iter().any(|l| l
            .starts_with("busybox udhcpc -n -q -t 4 -T 3 -x hostname:goggles-wifi -i wlan0 -s ")),
        "{steps:?}"
    );
    assert!(steps.contains(&"ip addr add 192.168.1.50/24 dev wlan0".into()));
    fake(&b, "SIGNAL_POLL", "RSSI=-80\nFREQUENCY=2437\n");
    b.until("weak", |b| b.status("network").tone == Tone::Warning);
    b.off("network");
    assert!(undone(&b));
}

#[test]
fn a_network_that_cannot_be_joined() {
    let mut b = joins("n-cannot");
    fake(&b, "STATUS", "wpa_state=SCANNING\n");
    b.core.switch("network", true);
    tells(&mut b, "Not connected. Check password and range");
    assert!(log(&b).contains(&"SCAN freq=2412-2484,4900-5900 passive=1".into()));
    fake(
        &b,
        "SCAN_RESULTS",
        "bssid / f\naa\t5180\t-40\t[WPA2]\tHome\n",
    );
    says(&mut b, "Only on 5 GHz", "Channel 36");
    fake(&b, "STATUS", JOINED);
    fake(&b, "lease", "");
    tells(&mut b, "No IP address");
    b.off("network");
    assert!(undone(&b));
}

#[test]
fn it_stays_out_of_the_drones_video() {
    let mut b = joins("n-band");
    b.core.set("network", "band", "2.4 + 5 GHz").unwrap();
    fake(
        &b,
        "SIGNAL_POLL",
        "FREQUENCY=5700\nWIDTH=80 MHz\nCENTER_FRQ1=5690\n",
    );
    b.core.switch("network", true);
    tells(&mut b, "Steered to channel 140 (5700 MHz)");
    fake(&b, "SIGNAL_POLL", "FREQUENCY=5180\n");
    up(&mut b);
    // the tone alone may still be that of "Not connected"
    b.until("shown", |b| b.status("network").text == "On 5 GHz");
    assert_eq!(b.status("network").tone, Tone::Warning);
    assert!(b
        .status("network")
        .detail
        .contains("5 GHz may interfere with DJI and analog"));
    // the router moves
    fake(&b, "SIGNAL_POLL", "FREQUENCY=5745\n");
    tells(&mut b, "Steered to channel 149 (5745 MHz)");
    b.off("network");
    assert!(undone(&b));
}

#[test]
fn it_goes_back_when_the_chip_leaves_the_band() {
    let mut b = joins("n-back");
    b.core.set("network", "band", "2.4 GHz").unwrap();
    // all in one file: a look between two would see the new channel at the old access point
    fs::remove_file(b.dir.join("fake/SIGNAL_POLL")).unwrap();
    let on = |b: &Bench, point: &str, frequency: u32| {
        let point = format!("bssid=02:00:00:00:00:0{point}\nfreq={frequency}\n");
        fake(b, "STATUS", &format!("wpa_state=COMPLETED\nid=0\n{point}"));
    };
    let asked = |b: &Bench, what: &str| log(b).iter().filter(|l| *l == what).count();
    let stay = "SET_NETWORK 0 bssid 02:00:00:00:00:01";
    let any = "SET_NETWORK 0 bssid any";
    on(&b, "1", 2437);
    up(&mut b);
    on(&b, "2", 5180);
    b.until("back", |b| asked(b, "REASSOCIATE") == 1);
    fake(&b, "STATUS", "wpa_state=SCANNING\n");
    assert_eq!((asked(&b, stay), asked(&b, "DISCONNECT")), (1, 1));
    assert_eq!(asked(&b, "DISABLE_NETWORK 0"), 0);
    // the address outlives it
    assert!(b.core.network().is_some());
    on(&b, "1", 2437);
    let end = Instant::now() + Duration::from_millis(1500);
    b.until("some time", |_| Instant::now() > end);
    assert!(b.core.network().is_some() && asked(&b, any) == 0);
    // lost: another access point will do
    fake(&b, "STATUS", "wpa_state=SCANNING\n");
    b.until("any", |b| asked(b, any) == 1);
    on(&b, "3", 2462);
    let end = Instant::now() + Duration::from_millis(400);
    b.until("some time", |_| Instant::now() > end);
    // one that does not stay is left out, as before
    on(&b, "2", 5180);
    b.until("back again", |b| asked(b, "REASSOCIATE") == 2);
    b.until("left out", |b| asked(b, "DISABLE_NETWORK 0") == 1);
    tells(&mut b, "Steered to channel 36 (5180 MHz)");
}

/// Its state and its channel are two questions, and the chip moves in between.
#[test]
fn it_does_not_join_on_a_channel_that_came_after_the_state() {
    let mut b = joins("n-between");
    b.core.set("network", "band", "2.4 GHz").unwrap();
    fs::remove_file(b.dir.join("fake/SIGNAL_POLL")).unwrap();
    let at = |point: &str| format!("wpa_state=COMPLETED\nid=0\nbssid=02:00:00:00:00:0{point}\n");
    fake(&b, "STATUS", &format!("{}freq=2437\n", at("1")));
    fake(&b, "STATUS.next", &format!("{}freq=5180\n", at("2")));
    b.on("network");
    tells(&mut b, "Steered to channel 36 (5180 MHz)");
    let asked = log(&b).iter().any(|l| l.starts_with("busybox udhcpc"));
    assert!(!asked, "an address was asked for: {:?}", log(&b));
}

const STAY: &str = "iw dev wlan0 vendor send 0x001374 0x09 0x08 0x00 0x05 0x00 0x00 0x00 0x00 0x00";

fn told(b: &Bench) -> usize {
    log(b).iter().filter(|l| *l == STAY).count()
}

#[test]
fn the_chip_is_told_to_stay_with_each_connection() {
    let mut b = joins("n-stay");
    up(&mut b);
    assert_eq!(told(&b), 1);
    fake(&b, "STATUS", "wpa_state=SCANNING\n");
    b.until("lost", |b| log(b).iter().any(|l| l == "SCAN"));
    let end = Instant::now() + Duration::from_millis(400);
    b.until("some time", |_| Instant::now() > end);
    fake(&b, "STATUS", JOINED);
    b.until("told again", |b| told(b) == 2);
    // made again between two looks
    fake(&b, "STATUS", &format!("{JOINED}bssid=02:00:00:00:00:09\n"));
    b.until("and again", |b| told(b) == 3);
}

#[test]
fn a_chip_that_is_not_told_is_no_reason_to_stay_offline() {
    let mut b = joins("n-stay-not");
    fs::write(b.dir.join("fake/iw.fails"), "").unwrap();
    up(&mut b);
    let end = Instant::now() + Duration::from_millis(500);
    b.until("some time", |_| Instant::now() > end);
    assert!(b.core.network().is_some() && told(&b) == 1, "asked once");
}

#[test]
fn a_lost_network_has_time_to_come_back() {
    let mut b = joins("n-lost");
    up(&mut b);
    for _ in 0..2 {
        fake(&b, "STATUS", "wpa_state=SCANNING\n");
        let end = Instant::now() + Duration::from_millis(900);
        b.until("some time", |_| Instant::now() > end);
        assert_eq!(b.phase("network"), Phase::On);
        fake(&b, "STATUS", JOINED);
        let end = Instant::now() + Duration::from_millis(400);
        b.until("some time", |_| Instant::now() > end);
    }
    fake(&b, "STATUS", "wpa_state=SCANNING\n");
    tells(&mut b, "Network lost");
}

#[test]
fn a_lease_is_kept_changed_and_lost() {
    let mut b = joins("n-lease");
    fake(&b, "lease", "192.168.1.50 24 2");
    up(&mut b);
    let asked = |b: &Bench| {
        log(b)
            .iter()
            .filter(|l| l.contains(" -r 192.168.1.50 -i wlan0 "))
            .count()
    };
    b.until("asked twice more", |b| asked(b) >= 2);
    let adds = log(&b).iter().filter(|l| l.contains("addr add")).count();
    assert_eq!(
        (address(&b), adds),
        ("192.168.1.50", 1),
        "the same address is left alone"
    );
    fake(&b, "lease", "192.168.1.51 24 2");
    b.until("another address", |b| address(b) == "192.168.1.51");
    assert_eq!(faked(&b, "address"), "192.168.1.51/24");
    fake(&b, "lease", "nak");
    tells(&mut b, "IP address lost");
    fake(&b, "lease", "192.168.1.50 24 2");
    up(&mut b);
    fake(&b, "lease", "");
    tells(&mut b, "IP address lost");
}

#[test]
fn it_can_be_switched_off_while_it_joins() {
    let mut b = joins("n-off");
    fake(&b, "STATUS", "wpa_state=SCANNING\n");
    b.on("network");
    b.until("joining", |b| log(b).contains(&"SCAN".into()));
    let begin = Instant::now();
    b.off("network");
    assert!(begin.elapsed() < Duration::from_secs(1) && undone(&b));
}

#[test]
fn a_wpa_supplicant_that_hangs_does_not_hold_up_the_end() {
    let mut b = joins("n-hangs");
    up(&mut b);
    // from now on it neither answers nor ends when it is told to
    let stopped = Command::new("kill")
        .args(["-STOP", &faked(&b, "daemon")])
        .status();
    assert!(stopped.unwrap().success());
    // into the middle of its unanswered questions
    let into = Instant::now() + Duration::from_millis(1300);
    b.until("asked", |_| Instant::now() >= into);
    let begin = Instant::now();
    b.core.shut_down(Duration::from_secs(4));
    let took = begin.elapsed();
    assert!(took < Duration::from_millis(2300), "{took:?}");
    assert!(undone(&b));
}

#[test]
fn the_settings_of_the_old_one_are_taken_over() {
    let mut b = bench::Bench::new("old", &["network"], |dir| {
        let old = "# ours\nenabled=1\nmode=join\nssid=My Wi-Fi\npsk=a=b c\nhotspot_5g=1\nchannel=11\nband=5low\ncountry=DE\nchannel_5g=149\n";
        std::fs::write(dir.join("network.conf"), old).unwrap();
    });
    assert!(b.core.is_new());
    let file = b.dir.join("network.conf");
    tg_core::old_network::take(&mut b.core, &file);
    let now = b.core.settings("network");
    let shown = [
        "mode",
        "ssid",
        "psk",
        "hotspot_5g",
        "channel",
        "band",
        "country",
    ]
    .map(|k| now[k].as_str());
    assert_eq!(
        shown,
        ["join", "My Wi-Fi", "a=b c", "on", "11", "2.4 + 5 GHz", "DE"]
    );
    assert_eq!(
        now["channel_5g"], "36",
        "one that ours does not allow stays the default"
    );
}

fn shown_password(b: &Bench) -> String {
    let view = b.core.view().next().unwrap();
    let row = view.page.rows.iter().find(|r| r.id == "password");
    row.map(|r| r.value.clone()).unwrap_or_default()
}

#[test]
fn the_hotspot_has_a_password_of_its_own() {
    use std::os::unix::fs::PermissionsExt;
    let mut b = new("n-own");
    up(&mut b);
    b.until("shown", |b| !shown_password(b).is_empty());
    let own = shown_password(&b);
    assert!(own.len() >= 12 && own != "tinkerglass");
    assert!(faked(&b, "conf").contains(&format!("wpa_passphrase={own}\n")));
    let file = b.dir.join(SECRETS).join("hotspot-password");
    let mode = fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let view = b.core.view().next().unwrap();
    let told = format!("{:?} {:?} {:?}", view.status, view.info, log(&b));
    assert!(!told.contains(&own), "only its row has it");
    b.off("network");
    up(&mut b);
    b.until("shown", |b| !shown_password(b).is_empty());
    assert_eq!(shown_password(&b), own, "the same the next time");
    let mut other = new("n-own-2");
    up(&mut other);
    other.until("shown", |b| !shown_password(b).is_empty());
    assert_ne!(shown_password(&other), own);
}

/// They were in the folder that goes into the report.
#[test]
fn passwords_of_an_older_version_move() {
    let mut b = new("n-moves");
    fs::create_dir_all(b.dir.join(RUN)).unwrap();
    let old = |file: &str| b.dir.join(RUN).join(file);
    fs::write(old("hotspot-password"), "abcdefghjkmn").unwrap();
    for file in ["hostapd.conf", "wpa_supplicant.conf"] {
        fs::write(old(file), "made-up-1").unwrap();
    }
    let gone = ["hotspot-password", "hostapd.conf", "wpa_supplicant.conf"].map(old);
    up(&mut b);
    b.until("shown", |b| shown_password(b) == "abcdefghjkmn");
    assert!(gone.iter().all(|file| !file.exists()));
    let kept = fs::read_to_string(b.dir.join(SECRETS).join("hotspot-password"));
    assert_eq!(kept.unwrap(), "abcdefghjkmn");
}

#[test]
fn the_hotspot_has_the_password_of_the_device() {
    let mut b = new("n-chosen");
    b.core.set_login("password", "made \"up\\ 1").unwrap();
    up(&mut b);
    assert!(faked(&b, "conf").contains("wpa_passphrase=made \"up\\ 1\n"));
    b.until("not shown", |b| shown_password(b) == "Device password");
    assert!(!b.dir.join(SECRETS).join("hotspot-password").exists());
    b.core.set_login("password", "made-up-2").unwrap();
    b.until("changed at once", |b| {
        faked(b, "conf").contains("wpa_passphrase=made-up-2\n")
    });
    b.core.set_login("password", "").unwrap();
    b.until("its own again", |b| {
        !["", "Device password"].contains(&shown_password(b).as_str())
    });
    b.core.set("network", "ap_open", "on").unwrap();
    b.until("open", |b| !faked(b, "conf").contains("wpa"));
    b.until("nothing to show", |b| shown_password(b).is_empty());
}

#[test]
fn what_backpack_has_by_now_is_not_cleared_away() {
    let b = new("clear-lock");
    let own = b.dir.join("run/network");
    fs::create_dir_all(&own).unwrap();
    fs::write(own.join("interface"), "wlan0").unwrap();
    fs::create_dir_all(b.dir.join("sys/class/net/wlan0/wireless")).unwrap();
    let clear = || {
        let mut program = Command::new(bench::PACK);
        program.arg("network").env("TG_CLEAR", &own);
        program.status().unwrap().success()
    };
    let asked = || fs::read_to_string(b.dir.join("log")).unwrap_or_default();
    let lock = fs::File::create(b.dir.join("run/wifi.lock")).unwrap();
    lock.lock().unwrap();
    assert!(!clear(), "it is still to be done");
    assert!(!asked().contains("link set wlan0 down"), "{}", asked());
    drop(lock);
    assert!(clear());
    assert!(asked().contains("link set wlan0 down"), "{}", asked());
}

#[test]
fn it_waits_while_backpack_changes_the_wifi_and_then_stays_beside_it() {
    let mut b = new("n-beside");
    fs::create_dir_all(b.dir.join("run/backpack")).unwrap();
    fs::create_dir(b.dir.join("proc/88")).unwrap();
    fs::write(
        b.dir.join("run/backpack/backpack.state"),
        "pid=88\nstart=5\n",
    )
    .unwrap();
    let lock = fs::File::create(b.dir.join("run/wifi.lock")).unwrap();
    lock.lock().unwrap();
    b.core.switch("network", true);
    let end = Instant::now() + Duration::from_millis(500);
    b.until("a moment later", |_| Instant::now() >= end);
    assert!(log(&b).is_empty(), "{:?}", log(&b));
    drop(lock);
    b.until("up", |b| b.status("network").tone == Tone::Good);
    let channel = |b: &Bench| {
        let text = fs::read_to_string(b.dir.join("data/network/hostapd.conf")).unwrap();
        text.lines()
            .find(|l| l.starts_with("channel="))
            .unwrap()
            .to_string()
    };
    assert_eq!(channel(&b), "channel=1");
    b.off("network");
    // it has ended without taking its file along
    fs::remove_dir(b.dir.join("proc/88")).unwrap();
    up(&mut b);
    assert_eq!(channel(&b), "channel=6");
    b.off("network");
}

/// `conf` is what hostapd or wpa_supplicant was given.
fn is_hotspot(b: &Bench) -> bool {
    faked(b, "conf").contains("hw_mode=")
}

#[test]
fn a_client_never_becomes_a_hotspot() {
    // the mode alone is none, or all is damaged; switched on by hand, and after a change of something else and another start
    let client = r#"{"settings":{"network":{"mode":"","ssid":"Made Up","psk":"made-up-22"}}}"#;
    for (name, text) in [("uc", client), ("uh", "{\"settings\":{\"netw")] {
        let mut b = Bench::new(name, &["network"], |dir| {
            goggles(dir);
            fs::write(dir.join("choices.json"), text).unwrap();
        });
        for _ in 0..2 {
            fake(&b, "STATUS", JOINED);
            fake(&b, "SIGNAL_POLL", SIGNAL);
            if text == client {
                up(&mut b);
                assert!(faked(&b, "conf").contains("network={"));
            } else {
                b.core.switch("network", true);
                b.fails("network", "SSID required");
            }
            assert!(!is_hotspot(&b), "{name}");
            b.core.set("network", "channel", "7").unwrap();
            b.core.shut_down(Duration::from_secs(5));
            b.core = Bench::open(&b.dir);
        }
    }
}
