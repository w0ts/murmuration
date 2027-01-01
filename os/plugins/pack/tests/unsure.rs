//! What our services have while nobody can tell what the user chose. Names and passwords are made up.
mod bench;

use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

use bench::Bench;
use tg_core::Phase;
use tg_plugin::login;

const DAMAGED: &str = "\0\0\0\0";
/// Plugin, setting, as delivered, closed
const CLOSED: &[(&str, &str, &str, &str)] = &[
    ("share", "view", "With password", "Off"),
    ("share", "before", "off", "off"),
    ("backpack", "head_tracking", "on", "off"),
    ("network", "mode", "hotspot", "join"),
    ("network", "ap_open", "off", "off"),
    ("network", "ap_login", "on", "on"),
    ("network", "hotspot_5g", "off", "off"),
    ("firewall", "block_dji", "off", "on"),
    ("firewall", "other", "allow", "block"),
    ("firewall", "ports", "off", "on"),
];

#[test]
fn what_opens_or_sends_is_closed() {
    let ids = ["share", "backpack", "network", "firewall"];
    let new = Bench::new("un", &ids, |_| {});
    let hurt = Bench::new("ud", &ids, |dir| {
        fs::write(dir.join("choices.json"), DAMAGED).unwrap()
    });
    for (id, key, delivered, closed) in CLOSED {
        let of = |b: &Bench| b.core.settings(id)[*key].clone();
        assert_eq!(
            (&*of(&new), &*of(&hurt)),
            (*delivered, *closed),
            "{id} {key}"
        );
    }
    let kept = fs::read_to_string(hurt.dir.join("choices.json")).unwrap();
    assert!(kept.contains("head_tracking"), "written at once: {kept}");
}

#[test]
fn a_closed_value_is_one_that_the_setting_can_have() {
    let b = Bench::new(
        "ua",
        &["share", "backpack", "network", "airdrop", "firewall"],
        |_| {},
    );
    for view in b.core.view() {
        for one in &view.info.settings {
            let closed = one.unsure.as_deref();
            assert!(
                closed.is_none_or(|v| one.allows(v)),
                "{} {}",
                view.id,
                one.key
            );
        }
    }
}

/// The page over the cable, as `adb` brings it. `None`: nobody answers.
fn over_usb(b: &Bench) -> Option<String> {
    let mut stream = UnixStream::connect(b.dir.join("run/airdrop/usb.sock")).ok()?;
    let host = "goggles.localhost:7333";
    write!(stream, "GET / HTTP/1.1\r\nHost: {host}\r\n\r\n").ok()?;
    let mut all = vec![];
    stream.read_to_end(&mut all).ok()?;
    Some(String::from_utf8_lossy(&all).into_owned())
}

/// The filter itself never looks at what goes on inside: `a_rule_can_never_block_inside` in `plugins/firewall`.
#[test]
fn the_page_over_usb_answers_with_everything_closed() {
    for how in ["damaged", "unreadable"] {
        let mut b = Bench::new("uu", &["airdrop", "share", "firewall", "net"], |dir| {
            for (file, text) in [
                ("DCIM/a.MP4", "x"),
                ("proc/sys/kernel/random/boot_id", "b\n"),
            ] {
                fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
                fs::write(dir.join(file), text).unwrap();
            }
            let file = dir.join("choices.json");
            if how == "damaged" {
                fs::write(file, DAMAGED).unwrap();
            } else {
                fs::create_dir(file).unwrap();
            }
        });
        b.on("firewall");
        b.core.switch("airdrop", true);
        b.until("on", |b| b.phase("airdrop") == Phase::On);
        assert_eq!(b.core.settings("firewall")["other"], "block");
        assert_eq!(b.core.settings("airdrop")["usb"], "off", "USB network");
        let answers = |b: &Bench| over_usb(b).is_some_and(|a| a.starts_with("HTTP/1.1 200"));
        b.until("answers", answers);
        assert!(!b.core.login().1, "so nobody comes in from a network");
        // USB network on: only with a file that takes it, or after a new password from the goggles
        if how == "unreadable" {
            assert!(b.core.set("airdrop", "usb", "on").is_err());
            b.core.set_login(login::PASSWORD, "made-up-9").unwrap();
        }
        b.core.set("airdrop", "usb", "on").unwrap();
        for _ in 0..40 {
            b.core.step();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(answers(&b), "with USB network");
        b.core.shut_down(std::time::Duration::from_secs(5));
    }
}
