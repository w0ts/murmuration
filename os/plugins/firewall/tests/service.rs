//! The service in a real core, with a made-up `iptables`. No rule of this computer is touched.

mod bench;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use bench::{Bench, ID};
use tg_plugin::Tone;

fn goggles(dir: &Path) {
    let program = "#!/bin/sh\necho \"$*\" >> \"$(dirname \"$0\")/../../log\"\n";
    fs::create_dir_all(dir.join("system/bin")).unwrap();
    for name in ["iptables", "ip6tables"] {
        let file = dir.join("system/bin").join(name);
        fs::write(&file, program).unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
    }
    bench::on_the_ground(dir);
}

fn rows(b: &Bench) -> Vec<String> {
    b.page().rows.iter().map(|r| r.id.clone()).collect()
}

#[test]
fn rules_are_added_kept_and_removed() {
    let mut b = Bench::new("rules", goggles);
    b.on();
    b.core.set(ID, "add", "block dji example.com:443").unwrap();
    let rule = "rule.block dji example.com:443".to_string();
    b.until("a rule", |b| rows(b).contains(&rule));
    b.core.set(ID, "add", "block everything").unwrap();
    b.until("a note", |b| b.page().note.starts_with("Invalid rule"));
    b.off();
    let kept = b.dir.join("data/firewall/rules.txt");
    assert_eq!(
        fs::read_to_string(&kept).unwrap(),
        "block dji example.com:443\n"
    );
    assert_eq!(
        fs::metadata(&kept).unwrap().permissions().mode() & 0o777,
        0o600
    );
    b.on();
    b.until("the rule again", |b| rows(b).contains(&rule));
    b.core.press(ID, &rule);
    b.until("no rule", |b| !rows(b).contains(&rule));
    assert_eq!(fs::read_to_string(&kept).unwrap(), "");
}

#[test]
fn damaged_files_do_not_stop_it() {
    let mut b = Bench::new("damaged", |dir| {
        goggles(dir);
        fs::create_dir_all(dir.join("data/firewall")).unwrap();
        fs::write(
            dir.join("data/firewall/rules.txt"),
            b"\xff\xfe\nblock all x.com\nrubbish",
        )
        .unwrap();
        fs::write(dir.join("data/firewall/places.txt"), b"\0\t\t\t").unwrap();
    });
    b.on();
    b.until("the good rule", |b| rows(b) == ["rule.block all x.com"]);
}

#[test]
fn nothing_is_touched_while_an_aircraft_may_be_flying() {
    let mut b = Bench::new("flying", |dir| {
        goggles(dir);
        fs::write(dir.join("run/radio/flying"), "").unwrap();
    });
    b.core.set(ID, "block_dji", "on").unwrap();
    b.on();
    b.until("it says so", |b| {
        b.status().text == "Nothing is blocked yet"
    });
    assert_eq!(
        (b.status().tone, b.status().detail),
        (Tone::Warning, "Drone armed".into())
    );
    b.off();
    assert!(!b.dir.join("log").exists(), "it called iptables");
}

#[test]
fn a_system_that_cannot_block_says_so() {
    let mut b = Bench::new("cannot", bench::on_the_ground);
    b.core.set(ID, "block_dji", "on").unwrap();
    b.on();
    b.until("it says so", |b| b.status().text == "Nothing is blocked");
    let why = b.status().detail;
    assert_eq!(
        why,
        "the goggles have no iptables; the goggles have no system/bin/ip"
    );
    b.core.set(ID, "block_dji", "off").unwrap();
    b.until("it watches", |b| b.status().text == "Monitoring");
}

#[test]
fn without_the_kernels_help_it_still_looks() {
    let mut b = Bench::new("looks", |dir| {
        bench::on_the_ground(dir);
        let process = dir.join("proc/7");
        for folder in [process.join("fd"), dir.join("proc/net")] {
            fs::create_dir_all(folder).unwrap();
        }
        std::os::unix::fs::symlink("socket:[55]", process.join("fd/3")).unwrap();
        std::os::unix::fs::symlink("/system/bin/dji_a", process.join("exe")).unwrap();
        let head = "  sl  local_address rem_address   st tx rx tr tm->when retrnsmt   uid  timeout inode\n";
        // to 203.0.113.9:443, and to 192.168.1.1:80 inside
        let lines = "0: 0100000A:0FA0 097100CB:01BB 01 0:0 0:0 0 0 0 55 1\n1: 0100000A:0FA1 0101A8C0:0050 01 0:0 0:0 0 0 0 55 1\n";
        fs::write(dir.join("proc/net/tcp"), format!("{head}{lines}")).unwrap();
    });
    b.on();
    b.until("a place", |b| !b.page().rows.is_empty());
    assert_eq!(b.page().rows[0].label, "dji_a to 203.0.113.9:443");
    assert_eq!(b.page().rows.len(), 2, "the place and the way to clear");
    b.until("the number", |b| {
        b.status()
            .detail
            .starts_with("1 connection today. Incomplete")
    });
    b.core.press(ID, "clear");
    b.until("the list again", |b| b.page().rows.len() <= 2);
}
