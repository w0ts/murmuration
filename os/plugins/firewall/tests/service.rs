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
    assert_eq!(fs::read_to_string(&kept).unwrap(), "# no rules\n");
    b.off();
    b.on();
    b.until("on again", |b| b.page().note.is_empty());
    assert!(rows(&b).iter().all(|r| !r.starts_with("rule.")));
}

const ALL: &str = "rule.block dji anywhere";

fn with_rules(name: &str, text: &[u8]) -> Bench {
    Bench::new(name, |dir| {
        goggles(dir);
        fs::create_dir_all(dir.join("data/firewall")).unwrap();
        fs::write(dir.join("data/firewall/rules.txt"), text).unwrap();
        fs::write(dir.join("data/firewall/places.txt"), b"\0\t\t\t").unwrap();
    })
}

/// A rule that blocks may be lost: all is blocked but ours, also after the next start, until the user takes that rule away.
#[test]
fn damaged_rules_block_everything_and_do_not_stop_it() {
    let good = "block all x.com\nallow dji y.com\n";
    // the last: whether a rule that allows may have been in it
    let cases: [(&[u8], bool, bool); 7] = [
        (b"\xff\xfe\nblock all x.com\nrubbish", true, true),
        (&[0; 40], false, true),
        (&good.as_bytes()[..good.len() - 3], true, true),
        (b"block all x.com\nallow dji y.com\nblock dji", true, true),
        (b"block all x.com\nblock dji\n", true, false),
        (b"block all x.com\nblock dji\nallow dji y.com\n", true, true),
        (
            b"block all x.com\nblock dji y\0\0\0allow dji y.com\n",
            true,
            true,
        ),
    ];
    for (n, (text, has_one, allowed)) in cases.into_iter().enumerate() {
        let mut b = with_rules(&format!("damaged{n}"), text);
        let mut all = vec![ALL.to_string()];
        if has_one {
            all.insert(0, "rule.block all x.com".into());
        }
        let note = if allowed {
            "Rules damaged: all blocked, allow rules removed"
        } else {
            "Rules damaged: all blocked"
        };
        for _ in 0..3 {
            b.on();
            b.until("blocked", |b| {
                let mut now = rows(b);
                now.sort();
                let mut all = all.clone();
                all.sort();
                now == all
            });
            assert_eq!(b.page().note, note);
            b.off();
        }
        let copy = b.dir.join("data/firewall/rules.broken");
        assert_eq!(fs::read(&copy).unwrap(), text);
        assert_eq!(
            fs::metadata(copy).unwrap().permissions().mode() & 0o777,
            0o600
        );
        b.on();
        b.until("the rule", |b| rows(b).contains(&ALL.to_string()));
        b.core.press(ID, ALL);
        b.until("taken away", |b| !rows(b).contains(&ALL.to_string()));
        for _ in 0..2 {
            // the copy is still there
            assert_eq!(b.page().note, "");
            b.off();
            b.on();
            b.until("on again", |b| !rows(b).contains(&ALL.to_string()));
        }
    }
}

/// The installed version runs again after each off and on, and the last rule can be taken away there.
#[test]
fn an_empty_list_of_an_older_version_is_no_damage() {
    let mut b = with_rules("older", b"");
    for _ in 0..2 {
        b.on();
        b.until("on", |b| b.core.settings(ID)["other"] == "allow");
        assert_eq!(b.page().note, "");
        assert!(rows(&b).iter().all(|r| !r.starts_with("rule.")));
        b.off();
    }
    assert!(!b.dir.join("data/firewall/rules.broken").exists());
}

/// It is about the rules, so it stays and goes with them, whatever happens to the settings
#[test]
fn the_note_of_damaged_rules_stays_until_a_rule_is_changed() {
    let note = "Rules damaged: all blocked, allow rules removed";
    let mut b = with_rules("note", &[0; 40]);
    b.on();
    b.until("the note", |b| b.page().note == note);
    // neither another setting, nor a rule that is none, nor the list of places
    b.core.set(ID, "block_dji", "on").unwrap();
    b.core.set(ID, "add", "block everything").unwrap();
    b.until("told", |b| b.page().note.starts_with("Invalid rule"));
    b.core.press(ID, "clear");
    b.off();
    b.on();
    b.until("still", |b| b.page().note == note);
    // damaged once more
    b.off();
    let file = b.dir.join("data/firewall/rules.txt");
    let kept = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("{kept}block dji\n")).unwrap();
    b.on();
    b.until("again", |b| b.page().note == note);
    // the same rule once more: that is how it is meant
    b.core.set(ID, "add", "block dji anywhere").unwrap();
    b.until("confirmed", |b| b.page().note.is_empty());
    b.off();
    assert_eq!(fs::read_to_string(&file).unwrap(), "block dji anywhere\n");
    b.on();
    b.until("blocked", |b| rows(b) == [ALL]);
    assert_eq!(b.page().note, "");
}

/// Else the user could not take it away, or it would be gone at the next start.
#[test]
fn what_blocks_everything_is_shown_and_stays_in_a_full_list() {
    let mut text: String = (0..200)
        .map(|n| format!("block all h{n}.example\n"))
        .collect();
    text.push_str("rubb");
    let mut b = with_rules("full", text.as_bytes());
    for times in 0..2 {
        b.on();
        b.until("rules", |b| rows(b).iter().any(|r| r.starts_with("rule.")));
        assert!(rows(&b).contains(&ALL.to_string()), "start {times}");
        b.off();
    }
}

#[test]
fn rules_that_cannot_be_read_block_everything_until_they_can() {
    let text = "block all x.com\nallow dji y.com\n";
    let mut b = with_rules("unread", text.as_bytes());
    let file = b.dir.join("data/firewall/rules.txt");
    let mode = |mode| fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
    mode(0);
    b.on();
    b.until("blocked", |b| rows(b) == [ALL]);
    assert_eq!(b.page().note, "Rules unreadable: all blocked");
    b.core.set(ID, "add", "allow dji z.com").unwrap();
    b.until("told", |b| b.page().note == "Rules not saved");
    mode(0o600);
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    let all = ["rule.block all x.com", "rule.allow dji y.com"];
    b.until("read again", |b| {
        rows(b).len() == 2 && all.iter().all(|r| rows(b).contains(&r.to_string()))
    });
    assert!(!b.dir.join("data/firewall/rules.broken").exists());
}

/// Only what is shown: the filter works without it, and a file that cannot be read is not written over.
#[test]
fn a_list_of_places_that_cannot_be_read_does_not_stop_it() {
    let mut b = with_rules("places", b"block all x.com\n");
    let file = b.dir.join("data/firewall/places.txt");
    fs::set_permissions(&file, fs::Permissions::from_mode(0)).unwrap();
    b.on();
    b.until("the rule", |b| rows(b) == ["rule.block all x.com"]);
    b.off();
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0);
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
