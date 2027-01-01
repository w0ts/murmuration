//! The files are made up: the kernel's own part, that taking our part out lets go of USB, is tested in the lab (`lab/away`).

use super::*;
use crate::gadget::CONTROLLERS;
use crate::script::tests::{running, Folder};
use std::fs;
use std::os::unix::fs::symlink;
use std::thread::sleep;

const USB: &str = "usb.0";
const DJIS: &str = "rndis,mass_storage,bulk,acm,adb";
const CARD: &str = "functions/mass_storage.0/lun.0/file";
const FAST: Pace = Pace {
    look: "0.05",
    waits: ["40", "6"],
    settles: ["3", "5"],
    late: "200",
};
/// Many looks.
const LONG: Duration = Duration::from_millis(700);

struct Fake(Folder);

impl Fake {
    /// Our mode, with our part, taken.
    fn new(name: &str) -> Self {
        let fake = Fake(Folder::new(&format!("away-{name}")));
        fake.0
            .put(&format!("{CONTROLLERS}/{USB}/state"), "configured");
        fs::create_dir_all(fake.0.path().join(KEPT)).unwrap();
        fake.gadget(CARD, "\n");
        fake.at(0);
        fake.0.put("proc/net/unix", "Num RefCount\n");
        fake.mode(MODE);
        fake.link("f11");
        fake.gadget("UDC", USB);
        fake
    }
    /// Since the goggles were switched on, in 1/100 s.
    fn at(&self, hundredths: u32) {
        let text = format!("{}.{:02} 1.00\n", 500 + hundredths / 100, hundredths % 100);
        self.0.replace("proc/uptime", &text);
    }
    fn gadget(&self, file: &str, text: &str) {
        self.0.replace(&format!("{GADGET}/{file}"), text);
    }
    fn mode(&self, name: &str) {
        self.gadget("configs/c.1/strings/0x409/configuration", name);
        if name == MODE {
            ["f1", "f10"].iter().for_each(|part| self.link(part));
        } else {
            self.link("f1");
        }
    }
    fn part(&self, part: &str) -> std::path::PathBuf {
        self.0.path().join(GADGET).join("configs/c.1").join(part)
    }
    fn link(&self, part: &str) {
        if self.part(part).symlink_metadata().is_err() {
            symlink("x", self.part(part)).unwrap();
        }
    }
    /// As init's "none".
    fn none(&self) {
        self.gadget("UDC", "\n");
        for part in ["f1", "f10"] {
            let _ = fs::remove_file(self.part(part));
        }
    }
    fn has_ours(&self) -> bool {
        self.part("f11").symlink_metadata().is_ok()
    }
    fn is_bound(&self) -> bool {
        let by = fs::read_to_string(self.0.path().join(GADGET).join("UDC")).unwrap();
        !by.trim().is_empty()
    }
    fn starts(&self) {
        let root = self.0.path();
        start_with(root, &Gadget::new(root), &FAST).unwrap();
        // its first look
        sleep(LONG / 3);
    }
    fn is_out_soon(&self) -> bool {
        soon(|| !self.has_ours())
    }
    fn stays(&self) -> bool {
        sleep(LONG);
        self.has_ours()
    }
    fn many(&self) -> usize {
        running(NAME, self.0.path()).len()
    }
}

fn soon(is: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if is() {
            return true;
        }
        sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn out_while_usb_is_let_go_and_taken_when_nobody_does() {
    let fake = Fake::new("none");
    fake.starts();
    assert!(fake.stays(), "in our own mode it is left alone");
    fake.gadget("UDC", "\n");
    assert!(fake.stays(), "also while USB is let go in it");
    fake.none();
    assert!(fake.is_out_soon());
    assert!(!fake.is_bound());
    // init takes USB itself: here it could not
    let fake = Fake::new("taken");
    fake.none();
    fake.mode(DJIS);
    fake.starts();
    assert!(fake.is_out_soon());
    assert!(soon(|| fake.is_bound()));
}

#[test]
fn late_only_within_two_seconds_and_once_for_each_change() {
    let fake = Fake::new("late");
    fake.starts();
    fake.mode(DJIS);
    fs::remove_file(fake.part("f10")).unwrap();
    assert!(fake.is_out_soon(), "at once");
    fake.link("f11");
    assert!(fake.stays(), "not twice");
    fake.none();
    assert!(fake.is_out_soon(), "while it is let go always");

    let fake = Fake::new("after");
    fake.starts();
    fake.gadget(CARD, "/dev/block/sda1");
    fake.mode(DJIS);
    fs::remove_file(fake.part("f10")).unwrap();
    assert!(fake.stays(), "a card that is lent");
    fake.at(201);
    fake.gadget(CARD, "\n");
    assert!(fake.stays(), "more than two seconds");
    // the next change counts anew
    fake.mode(MODE);
    sleep(LONG / 3);
    fs::remove_file(fake.part("f10")).unwrap();
    assert!(fake.is_out_soon());

    let fake = Fake::new("before");
    fs::remove_file(fake.part("f10")).unwrap();
    fake.starts();
    assert!(fake.stays(), "since when is not known");
}

#[test]
fn late_nobody_is_disturbed() {
    let stream =
        "0: 00000003 00000000 00000000 0001 03 24938 /data/tinkerglass/run/airdrop/usb.sock\n";
    let is = |name: &str, file: &str, text: &str| {
        let fake = Fake::new(name);
        fake.0.put(file, text);
        fake.starts();
        fs::remove_file(fake.part("f10")).unwrap();
        if fake.stays() {
            // as soon as that has ended
            fs::remove_file(fake.0.path().join(file)).unwrap();
            if file.ends_with("unix") {
                assert!(fake.stays(), "nobody can tell whether there is a stream");
                fake.0.put(file, "Num\n");
            }
            assert!(fake.is_out_soon(), "{name}");
            return true;
        }
        false
    };
    assert!(is("stream", "proc/net/unix", stream));
    assert!(is("armed", "data/tinkerglass/run/radio/flying", ""));
    assert!(is("receiver", "data/tinkerglass/data/fpvos/flying", ""));
    // not known does not hold it up
    assert!(!is(
        "unknown",
        "data/tinkerglass/run/radio/dji",
        "linked=1\narmed=-1\n"
    ));
    assert!(!is(
        "listens",
        "proc/net/unix",
        &stream.replace(" 03 ", " 01 ")
    ));
}

/// DJI's modes may call their parts as they like.
#[test]
fn a_mode_without_f1_is_taken_too() {
    let fake = Fake::new("without");
    fake.none();
    fake.link("g2");
    fake.starts();
    assert!(fake.is_out_soon());
    assert!(soon(|| fake.is_bound()));
}

/// Backpack or fpvOS says so, and not long ago.
#[test]
fn late_not_while_an_fpv_drone_is_surely_armed() {
    let is_held = |file: &str, text: &str| {
        let fake = Fake::new("fpv");
        fake.0
            .put(&format!("data/tinkerglass/run/radio/{file}"), text);
        fake.starts();
        fs::remove_file(fake.part("f10")).unwrap();
        fake.stays()
    };
    // the clock is at 500 s
    for (file, text, held) in [
        ("beside.armed", "at=499000\n", true),
        ("beside.armed", "at=490000\n", false),
        ("beside.armed", "at=x\n", false),
        ("beside.armed", "at=5\n", false),
        ("beside.armed", "at=99999999999999999999\n", false),
        ("status", "source=fpvos\narmed=1\nat=499000\n", true),
        ("status", "source=fpvos\narmed=1\nat=499000", true),
        ("status", "source=fpvos\narmed=0\nat=499000\n", false),
        ("status", "source=fpvos\narmed=1\nat=490000\n", false),
        ("status", "source=fpvos\nat=499000\n", false),
    ] {
        assert_eq!(is_held(file, text), held, "{file}: {text}");
    }
}

/// The kernel's file cannot be read for a moment, or at all: nothing is changed for that.
#[test]
fn what_cannot_be_read_lets_go_of_nothing() {
    let hide = |fake: &Fake, file: &str| {
        let file = fake.0.path().join(GADGET).join(file);
        fs::rename(&file, file.with_extension("away")).unwrap();
    };
    let show = |fake: &Fake, file: &str| {
        let file = fake.0.path().join(GADGET).join(file);
        fs::rename(file.with_extension("away"), &file).unwrap();
    };
    let name = "configs/c.1/strings/0x409/configuration";
    // our own mode
    let fake = Fake::new("unread");
    fake.starts();
    for file in ["UDC", name] {
        hide(&fake, file);
        assert!(fake.stays(), "{file}");
        show(&fake, file);
        assert!(fake.stays(), "{file} is there again");
    }
    // DJI's, long after the change
    let fake = Fake::new("unread-late");
    fs::remove_file(fake.part("f10")).unwrap();
    fake.starts();
    for file in ["UDC", name] {
        hide(&fake, file);
        assert!(fake.stays(), "late, {file}");
        show(&fake, file);
        assert!(fake.stays(), "late, {file} is there again");
    }
    // right after it: whether the card is lent is not known
    let fake = Fake::new("unread-card");
    fake.starts();
    hide(&fake, CARD);
    fs::remove_file(fake.part("f10")).unwrap();
    assert!(fake.stays(), "the card");
}

#[test]
fn it_ends_when_it_is_no_longer_needed() {
    let fake = Fake::new("gone");
    fake.starts();
    assert_eq!(fake.many(), 1);
    fs::remove_file(fake.part("f11")).unwrap();
    assert!(soon(|| fake.many() == 0));
    let fake = Fake::new("never");
    fs::remove_file(fake.part("f11")).unwrap();
    fake.starts();
    assert_eq!(fake.many(), 1, "it waits for it");
    assert!(soon(|| fake.many() == 0));
}

#[test]
fn never_two() {
    let fake = Fake::new("two");
    std::thread::scope(|all| {
        (0..4).for_each(|_| drop(all.spawn(|| fake.starts())));
    });
    assert!(soon(|| fake.many() == 1));
    fake.starts();
    assert!(soon(|| fake.many() == 1));
    // a note that says nothing ends nobody
    let note = format!("{KEPT}/{NOTE}");
    fake.0.replace(&note, "");
    sleep(LONG);
    fs::remove_file(fake.0.path().join(&note)).unwrap();
    sleep(LONG);
    assert_eq!(fake.many(), 1);
    let left = fs::read_dir(fake.0.path().join(KEPT)).unwrap().count();
    assert_eq!(left, 0, "nothing else is left");
    fake.none();
    assert!(fake.is_out_soon());
}

#[test]
fn a_new_one_when_it_was_ended() {
    let fake = Fake::new("again");
    let root = fake.0.path();
    let gadget = Gadget::new(root);
    let mut watch = Watch::default();
    assert!(watch.look(root, &gadget).unwrap().is_ok());
    assert!(watch.look(root, &gadget).is_none(), "not at each turn");
    fake.0
        .put("proc/13/cmdline", "sh\0-c\0(...)\0usbnet-away\0/sys\0");
    assert!(
        Watch::default().look(root, &gadget).is_none(),
        "one is there"
    );
    fs::remove_file(fake.part("f11")).unwrap();
    fs::remove_dir_all(root.join("proc/13")).unwrap();
    assert!(
        Watch::default().look(root, &gadget).is_none(),
        "nothing is in"
    );
}

/// Somebody may copy by DJI's mode. Before this the clean-up let go of USB there at any time.
#[test]
fn the_clean_up_leaves_another_mode_alone_and_starts_one() {
    let fake = Fake::new("clear");
    fs::create_dir_all(fake.0.path().join(GADGET).join("functions/ecm.tg")).unwrap();
    fake.mode(DJIS);
    fs::remove_file(fake.part("f10")).unwrap();
    crate::clear(fake.0.path()).unwrap();
    assert!(fake.has_ours() && fake.is_bound());
    assert_eq!(fake.many(), 1);
    fake.none();
    assert!(fake.is_out_soon());
}

#[test]
fn not_at_all_inside_the_sessions_group() {
    let fake = Fake::new("group");
    fake.0.put("acct/cgroup.procs", "");
    fake.0.put("proc/self/cgroup", "3:cpuacct:/uid_0/pid_77\n");
    let root = fake.0.path();
    let why = start(root, &Gadget::new(root)).unwrap_err();
    assert!(why.to_string().contains("session's group"), "{why}");
    let wrote = fs::read_to_string(root.join("acct/cgroup.procs")).unwrap();
    assert!(wrote.trim().parse::<u32>().is_ok(), "{wrote}");
    assert_eq!(fake.many(), 0);
    // which groups it is in cannot be read
    fs::remove_file(root.join("proc/self/cgroup")).unwrap();
    assert!(start(root, &Gadget::new(root)).is_err());
    assert_eq!(fake.many(), 0);
}
