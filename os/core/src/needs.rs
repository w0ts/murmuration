//! Whether what a service needs is there now, and if not, what the user can do about it. The network is not here: a plugin
//! makes it. What cannot be told counts as there: then the service itself has to say what is wrong.

use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tg_plugin::{Info, Need, Status, Tone};
use tg_screen::Guard;
use tg_sys::card::{self, Is, Slot};

/// Between two looks. Nobody looks while no service that is on needs anything.
pub const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// In a longer gap between two looks a computer may have had the card and let go of it again.
const GAP_MS: i64 = 2500;
/// Before the system lets go of a card it may end programs that use it. One that ended so shortly before the card went did
/// not crash.
pub const CARD_GOES: Duration = Duration::from_secs(15);

/// The goggles' side of the USB cable, one folder for each port.
const USB: &str = "sys/class/udc";
/// It checks the card and opens it, as when the cable is pulled. When it has nothing to take back it does nothing. Never its
/// "volume mount": with the cable in that lends the card again. Home may ask for the same card at the same moment: by the
/// owner's code it does one after the other, and the second finds nothing to take back.
const TAKE_BACK: &[u8] = b"7334 volume detach_pc\0";
/// How its answer to that begins, after the number for success or failure.
const OURS: &[u8] = b" 7334 ";
/// Checking a large card takes time.
const ANSWERS: Duration = Duration::from_secs(60);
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
    begun: Instant,
    slot: RefCell<Slot>,
    looked: Cell<i64>,
    asked: RefCell<Option<Asked>>,
}

impl Needs {
    /// `root`: `/` on the goggles.
    pub fn new(root: &Path) -> Self {
        Needs {
            root: root.into(),
            guard: Guard::new(root),
            begun: Instant::now(),
            slot: RefCell::new(Slot::new(|path| path_in(root, path))),
            looked: Cell::new(0),
            asked: RefCell::default(),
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

    /// As Home sees it. One that the computer has let go of is asked for, once each time.
    fn card(&self) -> Option<Status> {
        // nobody can tell
        fs::metadata(path_in(&self.root, card::MOUNTS)).ok()?;
        let now = i64::try_from(self.begun.elapsed().as_millis()).unwrap_or(i64::MAX);
        let mut slot = self.slot.borrow_mut();
        slot.is_awaited = true;
        let state = slot.look(now);
        let mut asked = self.asked.borrow_mut();
        if now - self.looked.replace(now) > GAP_MS {
            *asked = None;
        }
        let (text, detail) = match state.is {
            Is::Ready => {
                *asked = None;
                return None;
            }
            Is::LetGo
                if asked
                    .get_or_insert_with(|| Asked::new(self.ask()))
                    .is_open() =>
            {
                card::MOUNTS_NOW
            }
            Is::LetGo => card::STAYS_AWAY,
            // the owner is at it, or the computer has only just let go
            Is::Looks => card::MOUNTS_NOW,
            Is::Missing | Is::AtTheComputer | Is::Shut => {
                *asked = None;
                return Some(says(&state.said(), state.to_do()));
            }
        };
        Some(says(text, detail))
    }

    fn ask(&self) -> io::Result<UnixStream> {
        let mut owner = UnixStream::connect(path_in(&self.root, card::VOLD))?;
        owner.set_write_timeout(Some(Duration::from_millis(500)))?;
        owner.write_all(TAKE_BACK)?;
        owner.set_nonblocking(true)?;
        Ok(owner)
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

/// One of the goggles' files, elsewhere in tests.
fn path_in(root: &Path, path: &str) -> PathBuf {
    root.join(path.trim_start_matches('/'))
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

    const CABLE: &str = "sys/class/android_usb/android0/state";
    const LENT: &str = "sys/kernel/config/usb_gadget/g1/functions/mass_storage.0/lun.0/file";
    const MOUNTS: &str = "proc/mounts";
    const MOUNTED: &str = "/dev/block/vold/sdcard0 /mnt/media_rw/sdcard0 exfat rw 0 0\n";

    impl Goggles {
        fn new(name: &str) -> Self {
            let g = Goggles(std::env::temp_dir().join(format!("tgn{name}{}", std::process::id())));
            g.put(MOUNTS, "");
            g.put("proc/7/comm", "vold\n");
            g
        }
        fn card(&self, node: &str, at: usize, mark: &str) {
            let mut sector = vec![b' '; 512];
            sector[at..at + mark.len()].copy_from_slice(mark.as_bytes());
            self.put(
                &format!("dev/block/{node}"),
                std::str::from_utf8(&sector).unwrap(),
            );
        }
        fn owner(&self) -> UnixListener {
            fs::create_dir_all(self.0.join("dev/socket")).unwrap();
            let owner = UnixListener::bind(self.0.join(&card::VOLD[1..])).unwrap();
            owner.set_nonblocking(true).unwrap();
            owner
        }
    }

    fn says_now(needs: &Needs) -> String {
        let said = needs.card().map(|s| format!("{}. {}", s.text, s.detail));
        said.unwrap_or_default()
    }

    const GONE: &str = "No SD card. Insert a card";
    const LENDS: &str = "SD card in use by computer. Eject on computer";
    const COMES: &str = "Mounting SD card. Please wait";
    const AWAY: &str = "SD card not available. Unplug USB";

    /// Looks as the core does, ten times a second, until the card is asked for.
    fn asked(needs: &Needs, owner: &UnixListener, looks: u32) -> Option<UnixStream> {
        (0..looks).find_map(|_| {
            says_now(needs);
            std::thread::sleep(Duration::from_millis(100));
            let (mut from, _) = owner.accept().ok()?;
            from.set_nonblocking(false).unwrap();
            let mut said = [0; TAKE_BACK.len()];
            from.read_exact(&mut said).unwrap();
            assert_eq!(said, TAKE_BACK);
            Some(from)
        })
    }

    /// The number changes from start to start.
    #[test]
    fn an_ejected_card_is_taken_back_once_whatever_its_number() {
        std::thread::scope(|all| {
            for n in 1..=3 {
                all.spawn(move || taken_back(n));
            }
        });
    }

    fn taken_back(n: u32) {
        let g = Goggles::new(&n.to_string());
        let owner = g.owner();
        let needs = Needs::new(&g.0);
        g.put(CABLE, "CONFIGURED\n");
        g.put(LENT, "\n");
        assert!(asked(&needs, &owner, 35).is_none(), "there is none");
        assert_eq!(says_now(&needs), GONE);
        g.card(&format!("mmcblk{n}p1"), 3, "EXFAT   ");
        g.put(LENT, "/dev/block/vold/sdcard0\n");
        g.put("proc/7/comm", "exfatfsck\n");
        assert!(asked(&needs, &owner, 35).is_none(), "the computer's");
        assert_eq!(says_now(&needs), LENDS);
        g.put(LENT, "\n");
        assert!(asked(&needs, &owner, 35).is_none(), "being checked");
        assert_eq!(says_now(&needs), COMES);
        g.put("proc/7/comm", "vold\n");
        assert!(asked(&needs, &owner, 25).is_none(), "right after a check");
        let mut from = asked(&needs, &owner, 15).unwrap();
        assert_eq!(says_now(&needs), COMES);
        // more than the connection holds, if nobody read it
        for _ in 0..200 {
            from.write_all(&[b'x'; 1000]).unwrap();
            says_now(&needs);
        }
        from.write_all(b"\x00200 73").unwrap();
        assert_eq!(says_now(&needs), COMES);
        from.write_all(b"34 Command succeeded\0").unwrap();
        assert_eq!(says_now(&needs), AWAY);
        assert!(asked(&needs, &owner, 35).is_none(), "once");
        g.put(MOUNTS, MOUNTED);
        assert_eq!(says_now(&needs), "");
        // the next eject is another reason
        g.put(MOUNTS, "");
        assert!(asked(&needs, &owner, 40).is_some());
        // without a cable the system does it itself
        g.put(CABLE, "DISCONNECTED\n");
        assert!(asked(&needs, &owner, 35).is_none());
        fs::remove_file(g.0.join(format!("dev/block/mmcblk{n}p1"))).unwrap();
        assert_eq!(says_now(&needs), GONE);
    }

    /// No service needed the card for a while: the computer may have had it meanwhile.
    #[test]
    fn an_eject_that_nobody_saw_is_a_new_one() {
        let g = Goggles::new("unseen");
        let owner = g.owner();
        let needs = Needs::new(&g.0);
        g.put(CABLE, "CONFIGURED\n");
        g.put(LENT, "\n");
        g.card("mmcblk1p1", 3, "EXFAT   ");
        drop(asked(&needs, &owner, 45).unwrap());
        assert!(asked(&needs, &owner, 35).is_none(), "once");
        std::thread::sleep(Duration::from_millis(2700));
        assert!(asked(&needs, &owner, 45).is_some());
    }

    /// In Home's words, and nobody is told to insert a card that is there.
    #[test]
    fn one_that_does_not_open() {
        let g = Goggles::new("shut");
        let needs = Needs::new(&g.0);
        let until = |what: &str| {
            let end = Instant::now() + Duration::from_secs(12);
            loop {
                let now = says_now(&needs);
                if now == what {
                    break;
                }
                assert!(now == COMES && Instant::now() < end, "{now}, not {what}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        g.card("mmcblk1p1", 82, "FAT32   ");
        until("SD card is FAT32. exFAT required");
        fs::remove_file(g.0.join("dev/block/mmcblk1p1")).unwrap();
        until(GONE);
        g.card("mmcblk1p1", 3, "EXFAT   ");
        until("SD card error. Reinsert the card");
    }
}
