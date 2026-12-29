use std::time::Duration;

use super::*;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let own = std::env::temp_dir().join(format!("tg-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&own);
        fs::create_dir_all(&own).unwrap();
        Self(own)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn put(&self, name: &str, what: impl AsRef<[u8]>) {
        let to = self.path(name);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(to, what).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const PART: &str = "dev/block/mmcblk1p1";

fn slot(d: &Folder) -> Slot {
    Slot::new(|p| d.path(&p[1..]))
}

fn sector(d: &Folder, node: &str, at: usize, mark: &str) {
    let mut b = [0; 1024];
    b[at..at + mark.len()].copy_from_slice(mark.as_bytes());
    d.put(node, b);
}

/// The clock stands still while it is read
fn look(s: &mut Slot, now: i64) -> State {
    for _ in 0..400 {
        s.look(now);
        if s.reads.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    s.look(now)
}

#[test]
fn one_that_does_not_fit() {
    let d = Folder::new("slot-format");
    for (at, mark, name) in [
        (82, "FAT32   ", "FAT32"),
        (54, "FAT16   ", "FAT16"),
        (3, "NTFS    ", "NTFS"),
    ] {
        let mut s = slot(&d);
        sector(&d, PART, at, mark);
        let c = look(&mut s, 1000);
        assert_eq!(
            (c.other_format(), c.brief(), c.why()),
            (
                Some(name),
                "exFAT needed",
                format!("SD card is {name}. exFAT required")
            )
        );
        assert!(c.help().contains("erases all"));
        fs::remove_file(d.path(PART)).unwrap();
        assert_eq!((s.look(2000).is, s.since), (Is::Missing, None));
    }
}

#[test]
fn one_that_does_not_open() {
    let d = Folder::new("slot-shut");
    d.put("proc/332/comm", "vold\n");
    let mut s = slot(&d);
    sector(&d, PART, 3, "EXFAT   ");
    assert_eq!(
        [10_000, 17_900, 18_000].map(|now| look(&mut s, now).is),
        [Is::Looks, Is::Looks, Is::Shut]
    );
    assert_eq!(s.look(18_000).why(), "SD card error. Reinsert the card");
    for text in ["nobody knows this", ""] {
        let mut s = slot(&d);
        d.put(PART, text.repeat(60));
        assert_eq!(
            (look(&mut s, 0).is, look(&mut s, OPENS_MS).why()),
            (Is::Looks, "SD card not supported. exFAT required".into())
        );
    }
}

const LENT_TO: &str = "/dev/block/vold/sdcard0\n";

#[test]
fn a_card_at_the_computer_is_told_without_the_rest() {
    let d = Folder::new("slot-lent");
    let is = || is_lent(|p| d.path(&p[1..]));
    assert!(!is());
    d.put(&LENT[1..], "\n");
    assert!(!is());
    d.put(&LENT[1..], LENT_TO);
    assert!(is());
    // as `look`: one that is open here is here
    d.put(
        &MOUNTS[1..],
        format!("/dev/block/vold/sdcard0 {CARD} exfat rw 0 0\n"),
    );
    assert!(!is());
}

/// The cable is in
fn at_the_cable(d: &Folder, lent: &str) -> Slot {
    sector(d, "dev/block/mmcblk2p1", 3, "EXFAT   ");
    d.put(&LENT[1..], lent);
    d.put(&CABLE[1..], "CONFIGURED\n");
    d.put("proc/332/comm", "vold\n");
    slot(d)
}

/// Looks every second, and tells what it is at the end
fn watch(s: &mut Slot, from: i64, to: i64) -> Is {
    (from..=to)
        .step_by(1000)
        .map(|now| look(s, now).is)
        .last()
        .unwrap()
}

#[test]
fn the_computer_has_let_go() {
    let d = Folder::new("slot-let-go");
    let mut s = at_the_cable(&d, LENT_TO);
    assert_eq!(look(&mut s, 1000).is, Is::AtTheComputer);
    d.put(&LENT[1..], "\n");
    assert_eq!(
        (watch(&mut s, 2000, 4000), look(&mut s, 5000).is),
        (Is::Looks, Is::LetGo)
    );
    // once more at the computer, and it begins anew
    d.put(&LENT[1..], LENT_TO);
    assert_eq!(look(&mut s, 6000).is, Is::AtTheComputer);
    d.put(&LENT[1..], "\n");
    assert_eq!(look(&mut s, 7000).is, Is::Looks);
    d.put("proc/mounts", format!("x {CARD} exfat rw 0 0\n"));
    assert_eq!(s.look(8000).is, Is::Ready);
}

#[test]
fn a_cable_put_in_again_begins_anew() {
    let d = Folder::new("slot-again");
    let mut s = at_the_cable(&d, LENT_TO);
    look(&mut s, 0);
    d.put(&LENT[1..], "\n");
    assert_eq!(watch(&mut s, 1000, 4000), Is::LetGo);
    d.put(&CABLE[1..], "DISCONNECTED\n");
    assert_ne!(look(&mut s, 5000).is, Is::LetGo);
    d.put(&CABLE[1..], "CONFIGURED\n");
    assert_eq!(
        (watch(&mut s, 6000, 8000), look(&mut s, 9000).is),
        (Is::Looks, Is::LetGo)
    );
    // nobody looked for a while
    assert_eq!(look(&mut s, 11_001).is, Is::Looks);
}

/// The cable was pulled and put in again: vold still checks the card, and lends it right after
#[test]
fn one_that_is_being_checked_is_not_let_go() {
    for check in CHECKS {
        let d = Folder::new("slot-checked");
        let mut s = at_the_cable(&d, "\n");
        d.put("proc/11757/comm", format!("{check}\n"));
        assert_ne!(watch(&mut s, 0, 20_000), Is::LetGo);
        fs::remove_dir_all(d.path("proc/11757")).unwrap();
        assert_eq!(
            (watch(&mut s, 21_000, 23_000), look(&mut s, 24_000).is),
            (Is::Looks, Is::LetGo)
        );
    }
    let d = Folder::new("slot-no-processes");
    let mut s = at_the_cable(&d, "\n");
    fs::remove_dir_all(d.path("proc")).unwrap();
    assert_ne!(watch(&mut s, 0, 20_000), Is::LetGo);
}

/// vold gets it back long after the computer let go of it: checks it, then mounts it. That is no error, with the cable and without
#[test]
fn one_that_is_taken_back_is_no_error() {
    for cable in ["CONFIGURED\n", "DISCONNECTED\n"] {
        let d = Folder::new("slot-taken-back");
        let mut s = at_the_cable(&d, "\n");
        s.is_awaited = true;
        assert_eq!(watch(&mut s, 0, 60_000), Is::LetGo);
        d.put(&CABLE[1..], cable);
        d.put("proc/11757/comm", "exfatfsck\n");
        for now in (60_200..100_000).step_by(1000) {
            assert_eq!(look(&mut s, now).is, Is::Looks, "{cable} {now}");
        }
        // checked, and not mounted yet
        fs::remove_dir_all(d.path("proc/11757")).unwrap();
        assert_eq!(look(&mut s, 100_000).is, Is::Looks, "{cable}");
        d.put("proc/mounts", format!("x {CARD} exfat rw 0 0\n"));
        assert_eq!(look(&mut s, 100_200).is, Is::Ready);
    }
}

/// Home was closed in the middle of it, and is opened when the card is taken back once more
#[test]
fn a_time_from_before_a_gap_does_not_count() {
    let d = Folder::new("slot-gap");
    let mut s = at_the_cable(&d, "\n");
    d.put(&CABLE[1..], "DISCONNECTED\n");
    assert_eq!(look(&mut s, 1000).is, Is::Looks);
    assert_eq!(
        [100_000, 107_900, 108_000].map(|now| look(&mut s, now).is),
        [Is::Looks, Is::Looks, Is::Shut]
    );
    d.put("proc/11757/comm", "exfatfsck\n");
    assert_eq!(look(&mut s, 109_000).is, Is::Looks);
    assert_eq!(watch(&mut s, 200_000, 259_000), Is::Looks);
}

/// Another format is told at once, and nobody looks through the processes for it
#[test]
fn one_that_does_not_fit_needs_no_processes() {
    let d = Folder::new("slot-no-need");
    let mut s = slot(&d);
    sector(&d, PART, 82, "FAT32   ");
    assert_eq!(
        (look(&mut s, 1000).is, look(&mut s, 20_000).is, s.checked),
        (Is::Shut, Is::Shut, None)
    );
}

#[test]
fn one_that_stays_shut_after_that_is_an_error() {
    let d = Folder::new("slot-stays-shut");
    let mut s = at_the_cable(&d, "\n");
    assert_eq!(watch(&mut s, 0, 60_000), Is::LetGo);
    d.put(&CABLE[1..], "DISCONNECTED\n");
    assert_eq!(
        [60_200, 68_100, 68_200].map(|now| look(&mut s, now).is),
        [Is::Looks, Is::Looks, Is::Shut]
    );
    // a check that never ends
    d.put("proc/11757/comm", "exfatfsck\n");
    assert_eq!(watch(&mut s, 70_000, 136_000), Is::Looks);
    assert_eq!(watch(&mut s, 137_000, 139_000), Is::Shut);
    // another card in its place begins anew
    fs::remove_dir_all(d.path("proc/11757")).unwrap();
    sector(&d, "other", 3, "EXFAT   ");
    fs::rename(d.path("other"), d.path("dev/block/mmcblk2p1")).unwrap();
    assert_eq!(
        [140_000, 147_900, 148_000].map(|now| look(&mut s, now).is),
        [Is::Looks, Is::Looks, Is::Shut]
    );
}

/// The cable is in, and a card is put into the empty slot, or in place of another: vold is about to lend it
#[test]
fn a_card_put_in_begins_anew() {
    let d = Folder::new("slot-put-in");
    let mut s = at_the_cable(&d, "\n");
    let node = d.path("dev/block/mmcblk2p1");
    fs::rename(&node, d.path("away")).unwrap();
    assert_eq!(watch(&mut s, 0, 20_000), Is::Missing);
    fs::rename(d.path("away"), &node).unwrap();
    assert_eq!(
        (watch(&mut s, 21_000, 23_000), look(&mut s, 24_000).is),
        (Is::Looks, Is::LetGo)
    );
    sector(&d, "other", 3, "EXFAT   ");
    fs::rename(d.path("other"), &node).unwrap();
    assert_eq!(
        (watch(&mut s, 25_000, 27_000), look(&mut s, 28_000).is),
        (Is::Looks, Is::LetGo)
    );
}

/// Nobody waits: the processes are looked through once a second. Somebody waits: with every look
#[test]
fn processes_are_looked_through_no_more_than_needed() {
    let d = Folder::new("slot-seldom");
    let mut s = at_the_cable(&d, "\n");
    s.look(1000);
    d.put("proc/9/comm", "exfatfsck\n");
    s.look(1900);
    assert_eq!(s.checked, Some((1000, false)));
    s.is_awaited = true;
    s.look(1950);
    assert_eq!(s.checked, Some((1950, true)));
    s.is_awaited = false;
    s.look(2950);
    assert_eq!(s.checked, Some((2950, true)));
}

#[test]
fn what_cannot_be_read_is_not_let_go() {
    let d = Folder::new("slot-unread");
    let mut s = at_the_cable(&d, LENT_TO);
    look(&mut s, 0);
    fs::remove_file(d.path(&LENT[1..])).unwrap();
    assert_ne!(watch(&mut s, 1000, 90_000), Is::LetGo);
}

#[test]
fn one_that_cannot_be_written_to() {
    let d = Folder::new("slot-read-only");
    let mut s = slot(&d);
    let mut with = |options: &str, ro: &str| {
        d.put("proc/mounts", format!("x {CARD} exfat {options} 0 0\n"));
        d.put("sys/class/block/mmcblk1/ro", ro);
        s.look(0).cannot_write()
    };
    sector(&d, PART, 3, "EXFAT   ");
    assert_eq!(
        [with("rw,noatime,errors=remount-ro", "0\n"), with("rw", "")],
        [None; 2]
    );
    assert_eq!(
        [with("ro,noatime", "0\n"), with("noatime,ro", "1\n")],
        [Some("SD card write error"), Some("SD card write-protected")]
    );
    d.put(
        "proc/mounts",
        format!("x {CARD} exfat ro 0 0\nx {CARD} exfat rw 0 0\n"),
    );
    d.put("sys/class/block/mmcblk1/ro", "0");
    assert_eq!(s.look(0).cannot_write(), None);
    fs::remove_file(d.path("proc/mounts")).unwrap();
    assert_eq!(s.look(1).cannot_write(), None);
}

#[test]
fn open_or_at_the_computer() {
    let d = Folder::new("slot-open");
    let mut s = slot(&d);
    sector(&d, "dev/block/mmcblk1", 82, "FAT32   "); // without parts
    assert_eq!(look(&mut s, 0).is, Is::Shut);
    d.put(&LENT[1..], "/dev/block/mmcblk1\n");
    assert_eq!((s.look(1).is, s.known.is_none()), (Is::AtTheComputer, true));
    d.put(&LENT[1..], "\n");
    assert_eq!(look(&mut s, 2).is, Is::Shut);
    d.put(
        "proc/mounts",
        format!("tmpfs /tmp tmpfs rw 0 0\n/dev/block/vold/public:179,1 {CARD} exfat rw 0 0\n"),
    );
    assert_eq!(s.look(3).is, Is::Ready);
    d.put("proc/mounts", format!("x {CARD}2 exfat rw 0 0\n"));
    assert_ne!(s.look(4).is, Is::Ready);
}

/// After some starts it is the first, after others the second (seen on the goggles, 2026-12-29)
#[test]
fn whatever_number_it_has() {
    for n in 1..=3 {
        for part in ["p1", ""] {
            let d = Folder::new("slot-number");
            let mut s = at_the_cable(&d, "\n");
            fs::remove_file(d.path("dev/block/mmcblk2p1")).unwrap();
            d.put("dev/block/mmcblk0p1", "the goggles' own");
            assert_eq!(watch(&mut s, 0, 20_000), Is::Missing);
            sector(&d, &format!("dev/block/mmcblk{n}{part}"), 3, "EXFAT   ");
            assert_eq!(
                (watch(&mut s, 21_000, 23_000), look(&mut s, 24_000).is),
                (Is::Looks, Is::LetGo),
                "{n}{part}"
            );
        }
    }
}
