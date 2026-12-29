//! Whether what a service needs is there now, and if not, what the user can do about it. The network is not here: a plugin
//! makes it. What cannot be told counts as there: then the service itself has to say what is wrong.

use std::cell::RefCell;
use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tg_plugin::{Info, Need, Status, Tone};
use tg_screen::Guard;

/// Between two looks. Nobody looks while no service that is on needs anything.
pub const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// Before the system lets go of a card it may end programs that use it. One that ended so shortly before the card went did
/// not crash.
pub const CARD_GOES: Duration = Duration::from_secs(15);

const MOUNTS: &str = "proc/mounts";
/// As Home looks for it (`rust/home/src/readings.rs`).
const CARD: &str = "/mnt/media_rw/sdcard0";
const CARD_DEVICE: &str = "dev/block/mmcblk2p1";
/// Names the card while a computer has it as a drive.
const LENT: &str = "sys/kernel/config/usb_gadget/g1/functions/mass_storage.0/lun.0/file";
/// The goggles' side of the USB cable, one folder for each port.
const USB: &str = "sys/class/udc";
/// "CONFIGURED" while a computer is at the cable.
const CABLE: &str = "sys/class/android_usb/android0/state";
/// Free for so long, and nobody will take it by himself: the system needs 0.1 s from the cable to lending the card. As Home's
/// `slot.rs`, which asks when its recordings are open.
const FREE_FOR: Duration = Duration::from_secs(3);
/// Between two looks: in a longer gap the cable may have been out and in again.
const GAP: Duration = Duration::from_millis(2500);
/// The card's owner. A number, a command and a zero.
const OWNER: &str = "dev/socket/vold";
/// It checks the card and opens it, as when the cable is pulled. When it has nothing to take back it does nothing. Never its
/// "volume mount": with the cable in that lends the card again.
const TAKE_BACK: &[u8] = b"7334 volume detach_pc\0";
/// How its answer to that begins, after the number for success or failure.
const OURS: &[u8] = b" 7334 ";
/// Checking a large card takes time.
const ANSWERS: Duration = Duration::from_secs(60);
const PROCESSES: &str = "proc";
/// The owner runs them, and may lend the card right after.
const CHECKS: [&str; 2] = ["exfatfsck", "mkexfatfs"];

/// A card that the computer has ejected while the cable is in: nobody has it then.
#[derive(Default)]
struct Free {
    /// Which card, since when, and the last look.
    seen: Option<((u64, i64), Instant, Instant)>,
    /// Once for each eject.
    asked: Option<Asked>,
}

/// The owner answers when it has checked the card. It tells everybody everything, so that has to be read.
struct Asked {
    at: Instant,
    /// `None`: it answered, takes too long, or cannot be asked.
    owner: Option<UnixStream>,
    /// The end of what was read: the answer may come in two pieces.
    said: Vec<u8>,
}

impl Asked {
    fn new(owner: io::Result<UnixStream>) -> Self {
        Asked {
            at: Instant::now(),
            owner: owner.ok(),
            said: vec![],
        }
    }

    /// Whether the answer is still to come. Never waits.
    fn is_open(&mut self) -> bool {
        let mut some = [0; 1024];
        while let Some(owner) = &mut self.owner {
            match owner.read(&mut some) {
                Ok(0) => self.owner = None,
                Ok(long) => {
                    self.said.extend_from_slice(&some[..long]);
                    if self.said.windows(OURS.len()).any(|w| w == OURS) {
                        self.owner = None;
                    }
                    let old = self.said.len().saturating_sub(OURS.len());
                    self.said.drain(..old);
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(_) => self.owner = None,
            }
            // also when it never stops talking
            if self.at.elapsed() > ANSWERS {
                self.owner = None;
            }
        }
        if self.at.elapsed() > ANSWERS {
            self.owner = None;
        }
        self.owner.is_some()
    }
}

pub struct Needs {
    root: PathBuf,
    guard: Guard,
    free: RefCell<Free>,
}

impl Needs {
    /// `root`: `/` on the goggles.
    pub fn new(root: &Path) -> Self {
        Needs {
            root: root.into(),
            guard: Guard::new(root),
            free: RefCell::default(),
        }
    }

    /// The first thing that is missing, as the service's status. `runs`: it has the screen itself then, and looks after it.
    pub fn missing(&self, info: &Info, runs: bool) -> Option<Status> {
        info.needs.iter().find_map(|need| match need {
            Need::Network => None,
            Need::Card => self.card(),
            Need::Usb => self.usb(),
            Need::Screen if runs => None,
            // the service asks the user itself, and only it has the answer
            Need::Screen if self.guard.asks().is_some() => None,
            Need::Screen => self
                .guard
                .may_start()
                .err()
                .map(|why| says("Not available", &why)),
        })
    }

    pub fn has_card(&self) -> bool {
        self.card().is_none()
    }

    fn card(&self) -> Option<Status> {
        let mounts = fs::read_to_string(self.root.join(MOUNTS)).ok()?;
        if mounts.lines().any(|l| l.split(' ').nth(1) == Some(CARD)) {
            self.free.take();
            return None;
        }
        let lent = fs::read_to_string(self.root.join(LENT));
        if lent.as_ref().is_ok_and(|name| !name.trim().is_empty()) {
            self.free.take();
            return Some(says("SD card in use by computer", "Eject on computer"));
        }
        Some(if lent.is_ok() && self.takes_back() {
            says("Mounting SD card", "Please wait")
        } else if self.root.join(CARD_DEVICE).exists() {
            says("SD card not ready", "If this persists: card not readable")
        } else {
            says("No SD card", "Insert a card")
        })
    }

    /// Whether the owner was asked for a card that the computer has ejected.
    fn takes_back(&self) -> bool {
        let now = Instant::now();
        let mut free = self.free.borrow_mut();
        let free = &mut *free;
        let cable = fs::read(self.root.join(CABLE)).is_ok_and(|s| s.starts_with(b"CONFIGURED"));
        let card = fs::metadata(self.root.join(CARD_DEVICE)).map(|m| (m.ino(), m.ctime()));
        let (true, Ok(card)) = (cable, card) else {
            *free = Free::default();
            return false;
        };
        let since = match free.seen {
            Some((same, since, last)) if same == card && now - last <= GAP => since,
            _ => {
                free.asked = None;
                now
            }
        };
        if let Some(asked) = &mut free.asked {
            free.seen = Some((card, since, now));
            return asked.is_open();
        }
        if self.is_checked() {
            // the owner may lend the card right after: counted anew from then on
            free.seen = None;
            return false;
        }
        free.seen = Some((card, since, now));
        if now - since < FREE_FOR {
            return false;
        }
        free.asked.insert(Asked::new(self.ask())).is_open()
    }

    fn ask(&self) -> io::Result<UnixStream> {
        let mut owner = UnixStream::connect(self.root.join(OWNER))?;
        owner.set_write_timeout(Some(Duration::from_millis(500)))?;
        owner.write_all(TAKE_BACK)?;
        owner.set_nonblocking(true)?;
        Ok(owner)
    }

    /// The card is being checked, or nobody can tell.
    fn is_checked(&self) -> bool {
        let Ok(processes) = fs::read_dir(self.root.join(PROCESSES)) else {
            return true;
        };
        processes.flatten().any(|p| {
            // it may have ended meanwhile
            fs::read_to_string(p.path().join("comm")).is_ok_and(|n| CHECKS.contains(&n.trim()))
        })
    }

    fn usb(&self) -> Option<Status> {
        let ports = fs::read_dir(self.root.join(USB)).ok()?.flatten();
        let states: Vec<String> = ports
            .filter_map(|p| fs::read_to_string(p.path().join("state")).ok())
            .collect();
        // a computer that sleeps is still there
        let there = |s: &String| matches!(s.trim(), "configured" | "suspended");
        if states.is_empty() || states.iter().any(there) {
            return None;
        }
        Some(says("USB not connected", "Connect to a computer"))
    }
}

fn says(text: &str, detail: &str) -> Status {
    Status {
        tone: Tone::Warning,
        text: text.into(),
        detail: detail.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    struct Goggles(PathBuf);
    impl Goggles {
        fn put(&self, file: &str, text: &str) {
            let file = self.0.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
    }
    impl Drop for Goggles {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn text(needs: &Needs) -> String {
        needs.card().map(|s| s.text).unwrap_or_default()
    }

    /// Looks as the core does, ten times a second, until the card is asked for.
    fn asked(needs: &Needs, owner: &UnixListener, looks: u32) -> Option<UnixStream> {
        (0..looks).find_map(|_| {
            text(needs);
            std::thread::sleep(Duration::from_millis(100));
            let (mut from, _) = owner.accept().ok()?;
            from.set_nonblocking(false).unwrap();
            let mut said = [0; TAKE_BACK.len()];
            from.read_exact(&mut said).unwrap();
            assert_eq!(said, TAKE_BACK);
            Some(from)
        })
    }

    #[test]
    fn an_ejected_card_is_taken_back_once() {
        let g = Goggles(std::env::temp_dir().join(format!("tgn{}", std::process::id())));
        g.put(MOUNTS, "");
        g.put(CARD_DEVICE, "");
        g.put(CABLE, "CONFIGURED\n");
        g.put(LENT, "/dev/block/vold/sdcard0\n");
        g.put("proc/7/comm", "exfatfsck\n");
        fs::create_dir_all(g.0.join("dev/socket")).unwrap();
        let owner = UnixListener::bind(g.0.join(OWNER)).unwrap();
        owner.set_nonblocking(true).unwrap();
        let needs = Needs::new(&g.0);
        assert_eq!(text(&needs), "SD card in use by computer");
        assert!(asked(&needs, &owner, 35).is_none(), "the computer's");
        g.put(LENT, "\n");
        assert_eq!(text(&needs), "SD card not ready");
        assert!(asked(&needs, &owner, 35).is_none(), "being checked");
        g.put("proc/7/comm", "vold\n");
        assert!(asked(&needs, &owner, 25).is_none(), "right after a check");
        let mut from = asked(&needs, &owner, 15).unwrap();
        assert_eq!(text(&needs), "Mounting SD card");
        // more than the connection holds, if nobody read it
        for _ in 0..200 {
            from.write_all(&[b'x'; 1000]).unwrap();
            text(&needs);
        }
        from.write_all(b"\x00200 73").unwrap();
        assert_eq!(text(&needs), "Mounting SD card");
        from.write_all(b"34 Command succeeded\0").unwrap();
        assert_eq!(text(&needs), "SD card not ready");
        assert!(asked(&needs, &owner, 35).is_none(), "once");
        g.put(
            MOUNTS,
            "/dev/block/mmcblk2p1 /mnt/media_rw/sdcard0 exfat rw 0 0\n",
        );
        assert_eq!(text(&needs), "");
        // without a cable the system does it itself
        g.put(MOUNTS, "");
        g.put(CABLE, "DISCONNECTED\n");
        assert!(asked(&needs, &owner, 35).is_none());
    }
}
