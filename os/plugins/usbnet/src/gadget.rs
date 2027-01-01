//! Adds the network adapter to what the goggles are on USB: behind all that is there, so every other part keeps its number. For that the
//! kernel has to let go of USB for a moment, `adb` too. Whatever goes wrong on the way, what was there before comes back.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::dhcp::{hardware, Hardware};

pub const GADGET: &str = "sys/kernel/config/usb_gadget/g1";
pub const CONTROLLERS: &str = "sys/class/udc";
const FUNCTION: &str = "functions/ecm.tg";
/// DJI's adapter.
const RNDIS: &str = "functions/rndis.0";
/// tinkerglass' own mode has f1 to f10 (forks/tinkerglass/device/runtime/boot/boot.rc). DJI's modes have fewer.
const FIRST: &str = "configs/c.1/f1";
const LAST: &str = "configs/c.1/f10";
const OURS: &str = "configs/c.1/f11";
const OUR_NAME: &str = "f11";
const PARTS: &str = "configs/c.1";
const CARD: &str = "functions/mass_storage.0/lun.0/file";
const CONTROLLER: &str = "UDC";
/// The kernel takes an empty name as "let go".
const NONE: &str = "\n";
const LOOK: Duration = Duration::from_millis(100);
const TRIES: u32 = 20;
/// init writes the name of a mode before it puts its parts together.
const NAME: &str = "configs/c.1/strings/0x409/configuration";
pub const MODE: &str = "tinkerglass,rndis,mass_storage";
/// So often USB is taken until the computer sets it up. On the goggles it stayed connected and not set up after one in three times that USB was
/// let go; without a connection they switch themselves off after 4 minutes.
const ROUNDS: u32 = 3;
/// So many times [`Gadget::settles`] somebody else may go on changing the parts.
const CHANGES: u32 = 4;

/// The kernel's files. The tests have some that refuse.
pub trait Files {
    fn read(&self, path: &Path) -> Option<String>;
    fn write(&self, path: &Path, text: &str) -> io::Result<()>;
    fn link(&self, to: &Path, at: &Path) -> io::Result<()>;
    fn unlink(&self, at: &Path) -> io::Result<()>;
    /// The names of those in this folder, in the kernel's order.
    fn links(&self, folder: &Path) -> Vec<OsString>;
}

fn links(folder: &Path) -> Vec<fs::DirEntry> {
    let all = fs::read_dir(folder).into_iter().flatten().flatten();
    all.filter(|one| one.file_type().is_ok_and(|kind| kind.is_symlink()))
        .collect()
}

pub struct Kernel;

impl Files for Kernel {
    fn read(&self, path: &Path) -> Option<String> {
        Some(fs::read_to_string(path).ok()?.trim().into())
    }
    fn write(&self, path: &Path, text: &str) -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).truncate(true).open(path)?;
        file.write_all(text.as_bytes())
    }
    fn link(&self, to: &Path, at: &Path) -> io::Result<()> {
        symlink(to, at)
    }
    fn unlink(&self, at: &Path) -> io::Result<()> {
        fs::remove_file(at)
    }
    fn links(&self, folder: &Path) -> Vec<OsString> {
        links(folder).iter().map(fs::DirEntry::file_name).collect()
    }
}

pub struct Gadget<F = Kernel> {
    root: PathBuf,
    files: F,
    /// A computer that was there has to come back within this.
    pub comes_back: Duration,
    /// For so long nobody changed the parts: they are complete. Longer than tgd's pause between two modes, which is 1 s: "none" may leave some.
    pub settles: Duration,
    /// Between letting go and taking again, for a computer that did not set it up.
    pub pause: Duration,
    /// We end: nobody is waited for any more. What is still to do then is the keeper's.
    pub over: Arc<AtomicBool>,
    /// How often USB was let go once more at the last change.
    again: AtomicU32,
}

/// What the computer sees of us (Linux' `usb_state_string`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seen {
    /// No cable, or only power.
    Nobody,
    /// A computer is there, and did not set the connection up yet.
    Asked,
    Ready,
    /// The computer sleeps, or gives USB a rest. It is still there.
    Asleep,
}

impl Seen {
    /// A computer that is awake: after a change it has to set USB up again.
    pub fn is_awake(self) -> bool {
        matches!(self, Seen::Asked | Seen::Ready)
    }
}

/// The parts besides ours, with what each leads to.
type Parts = Vec<(OsString, PathBuf)>;

/// Puts USB back however the change ends.
struct Undo<'a, F: Files> {
    gadget: &'a Gadget<F>,
    controller: &'a str,
    parts: &'a Parts,
    was_there: bool,
    is_done: bool,
}

impl<F: Files> Drop for Undo<'_, F> {
    fn drop(&mut self) {
        if !self.is_done {
            let how = self
                .gadget
                .put_back(self.controller, self.parts, self.was_there);
            eprintln!("the change of USB crashed. {how}");
        }
    }
}

impl Gadget {
    /// `root`: `/` on the goggles.
    pub fn new(root: &Path) -> Self {
        Self::with(root, Kernel)
    }
}

impl<F: Files> Gadget<F> {
    pub fn with(root: &Path, files: F) -> Self {
        Gadget {
            root: root.into(),
            files,
            comes_back: Duration::from_secs(8),
            settles: Duration::from_secs(3),
            pause: Duration::from_secs(2),
            over: Arc::default(),
            again: AtomicU32::new(0),
        }
    }

    /// How often USB was let go once more at the last change, until the computer set it up.
    pub fn rounds(&self) -> u32 {
        self.again.load(Ordering::Relaxed)
    }

    fn at(&self, part: &str) -> PathBuf {
        self.root.join(GADGET).join(part)
    }

    fn has(&self, part: &str) -> bool {
        self.at(part).symlink_metadata().is_ok()
    }

    /// The controller that has us now. `None`: USB is let go.
    fn bound(&self) -> Option<String> {
        let name = self.files.read(&self.at(CONTROLLER));
        name.filter(|c| !c.is_empty())
    }

    fn parts(&self) -> Parts {
        let mut parts: Parts = links(&self.at(PARTS))
            .into_iter()
            .filter(|part| part.file_name() != OUR_NAME)
            .filter_map(|part| Some((part.file_name(), fs::read_link(part.path()).ok()?)))
            .collect();
        parts.sort();
        parts
    }

    /// USB is in tinkerglass' mode, and complete.
    pub fn is_our_mode(&self) -> bool {
        let is_named = self.files.read(&self.at(NAME)).as_deref() == Some(MODE);
        is_named && self.has(FIRST) && self.has(LAST)
    }

    pub fn is_added(&self) -> bool {
        self.has(OURS)
    }

    /// The computer numbers the parts in the order they were linked: if ours came before others, those have other numbers than they
    /// should. The kernel lists the newest first (`configfs_new_dirent`); its numbers for links say nothing, each processor has its own.
    pub fn is_last(&self) -> bool {
        let links = self.files.links(&self.at(PARTS));
        links.first().is_some_and(|newest| newest == OUR_NAME)
    }

    /// Since the goggles were switched on this was here: before, USB is only init's.
    pub fn is_known(&self) -> bool {
        self.has(FUNCTION)
    }

    pub fn is_bound(&self) -> bool {
        self.bound().is_some()
    }

    /// Surely: not when that cannot be read.
    pub fn is_let_go(&self) -> bool {
        let name = self.files.read(&self.at(CONTROLLER));
        name.is_some_and(|c| c.is_empty())
    }

    /// Besides ours. init's mode "none" has none.
    pub fn has_parts(&self) -> bool {
        !self.parts().is_empty()
    }

    /// The computer would lose it in the middle of a copy. Also when it is there and cannot be read.
    pub fn is_card_lent(&self) -> bool {
        let card = self.files.read(&self.at(CARD));
        card.map_or_else(|| self.has(CARD), |file| !file.is_empty())
    }

    pub fn seen(&self) -> Seen {
        self.bound().map_or(Seen::Nobody, |c| self.seen_by(&c))
    }

    fn seen_by(&self, controller: &str) -> Seen {
        let state = self.root.join(CONTROLLERS).join(controller).join("state");
        match self.files.read(&state).as_deref() {
            Some("configured") => Seen::Ready,
            Some("default" | "addressed") => Seen::Asked,
            Some("suspended") => Seen::Asleep,
            _ => Seen::Nobody,
        }
    }

    /// The function's name of the network interface. Before it was bound once the kernel says a pattern.
    pub fn interface(&self) -> Option<String> {
        let name = self.files.read(&self.at(FUNCTION).join("ifname"))?;
        (!name.is_empty() && !name.contains(['%', '/', ' '])).then_some(name)
    }

    /// The address that a computer's adapter has at this interface: the kernel tells it to the computer.
    pub fn computer(&self, interface: &str) -> Option<Hardware> {
        [FUNCTION, RNDIS].iter().find_map(|function| {
            let has = |file| self.files.read(&self.at(function).join(file));
            let is_it = has("ifname").as_deref() == Some(interface);
            is_it.then(|| hardware(&has("host_addr")?)).flatten()
        })
    }

    /// The driver makes the rest of the folder. `device`, `host`: hardware addresses, of the goggles' end and of the computer's.
    pub fn make(&self, device: &str, host: &str) -> io::Result<()> {
        match fs::create_dir(self.at(FUNCTION)) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(()),
            done => done?,
        }
        let set = |file, text| self.files.write(&self.at(FUNCTION).join(file), text);
        set("dev_addr", device)?;
        set("host_addr", host)
    }

    /// Behind all others, also when it is there already in another place. `Err`: all is as before, unless it says otherwise.
    pub fn add(&self) -> Result<(), String> {
        let controller = self.bound().ok_or("USB is let go already")?;
        let parts = self.parts();
        let was_there = self.seen_by(&controller).is_awake();
        let mut undo = Undo {
            gadget: self,
            controller: &controller,
            parts: &parts,
            was_there,
            is_done: false,
        };
        let done = self.change(&controller, &parts, was_there);
        undo.is_done = true;
        done.map_err(|why| {
            let how = self.put_back(&controller, &parts, was_there);
            format!("{why}. {how}")
        })
    }

    /// Never binds what somebody else is putting together: half of it could stay, without `adb`.
    fn change(&self, controller: &str, parts: &Parts, was_there: bool) -> Result<(), String> {
        let is_same = || {
            let is = self.is_our_mode() && self.parts() == *parts;
            is.then_some(()).ok_or("USB gets another mode")
        };
        is_same()?;
        let to = self.at(CONTROLLER);
        let let_go = self.files.write(&to, NONE);
        let_go.map_err(|e| format!("letting go: {e}"))?;
        if self.is_added() {
            let out = self.files.unlink(&self.at(OURS));
            out.map_err(|e| format!("taking out the old one: {e}"))?;
        }
        let linked = self.files.link(&self.at(FUNCTION), &self.at(OURS));
        linked.map_err(|e| format!("adding: {e}"))?;
        is_same()?;
        let taken = self.files.write(&to, controller);
        taken.map_err(|e| format!("taking USB again: {e}"))?;
        is_same()?;
        if was_there {
            self.comes(controller, parts)?;
        }
        Ok(())
    }

    /// Until the computer has set USB up. When it does not: let go, a pause, taken again, a few times. Only as long as nobody else changes it.
    fn comes(&self, controller: &str, parts: &Parts) -> Result<(), String> {
        let is_same = || {
            let is = self.is_our_mode() && self.parts() == *parts;
            is.then_some(()).ok_or("USB gets another mode")
        };
        for round in 0..ROUNDS {
            self.again.store(round, Ordering::Relaxed);
            if round > 0 {
                let let_go = self.files.write(&self.at(CONTROLLER), NONE);
                let_go.map_err(|e| format!("letting go once more: {e}"))?;
                sleep(self.pause);
                is_same()?;
                self.bind(controller)
                    .map_err(|e| format!("taking USB once more: {e}"))?;
            }
            let end = Instant::now() + self.comes_back;
            while Instant::now() < end {
                is_same()?;
                let is_over = self.over.load(Ordering::Acquire);
                if is_over || self.seen_by(controller) == Seen::Ready {
                    return Ok(());
                }
                sleep(LOOK);
            }
        }
        Err("the computer did not come back".into())
    }

    /// Without ours. Says how it ended.
    fn put_back(&self, controller: &str, parts: &Parts, was_there: bool) -> String {
        let is_same = || self.is_our_mode() && self.parts() == *parts;
        let done = self.take_out().and_then(|()| {
            if is_same() {
                self.bind(controller)
            } else {
                self.bind_what_settles(controller)
            }
        });
        if let Err(e) = done {
            return format!("USB off, retrying: {e}");
        }
        if was_there && is_same() {
            if let Err(e) = self.comes_or_settles(controller, parts) {
                return format!("USB has the old parts, but {e}");
            }
        }
        "USB is as before".into()
    }

    /// [`Self::comes`], and USB is not left let go when somebody else changes it meanwhile.
    fn comes_or_settles(&self, controller: &str, parts: &Parts) -> Result<(), String> {
        self.comes(controller, parts).inspect_err(|_| {
            if let Err(e) = self.bind_what_settles(controller) {
                eprintln!("USB is still off: {e}");
            }
        })
    }

    /// It cannot go while the kernel has USB. Then USB is let go.
    fn take_out(&self) -> io::Result<()> {
        if !self.is_added() {
            return Ok(());
        }
        if self.is_bound() {
            self.files.write(&self.at(CONTROLLER), NONE)?;
        }
        let mut done = Ok(());
        for _ in 0..TRIES {
            done = self.files.unlink(&self.at(OURS));
            if done.is_ok() || !self.is_added() {
                return Ok(());
            }
            sleep(LOOK);
        }
        // the others are worth more than that ours is gone
        eprintln!("the network adapter stays in USB: {done:?}");
        Ok(())
    }

    fn bind(&self, controller: &str) -> io::Result<()> {
        let mut done = Ok(());
        for _ in 0..TRIES {
            if self.is_bound() {
                return Ok(());
            }
            done = self.files.write(&self.at(CONTROLLER), controller);
            if done.is_ok() {
                return Ok(());
            }
            sleep(LOOK);
        }
        done
    }

    /// Somebody else has USB in hand, usually init: it takes USB itself at the end. Only if it could not, because we had it, we do.
    fn bind_what_settles(&self, controller: &str) -> io::Result<()> {
        let (mut before, mut since) = (self.parts(), Instant::now());
        let end = since + CHANGES * self.settles;
        while Instant::now() < end {
            sleep(LOOK.min(self.settles));
            let now = self.parts();
            // with no parts at all it is in init's mode "none"
            if self.is_bound() || now.is_empty() {
                return Ok(());
            }
            if now != before {
                (before, since) = (now, Instant::now());
            } else if since.elapsed() >= self.settles {
                return self.bind(controller);
            }
        }
        Err(io::Error::other("USB keeps changing"))
    }

    pub fn controller(&self) -> io::Result<String> {
        if let Some(bound) = self.bound() {
            return Ok(bound);
        }
        let mut all = fs::read_dir(self.root.join(CONTROLLERS))?.flatten();
        let first = all.next().and_then(|c| c.file_name().into_string().ok());
        first.ok_or_else(|| ErrorKind::NotFound.into())
    }

    /// Takes ours out, and leaves USB with somebody who has it, in whatever mode it is. `waits`: a computer was there, and it is waited for.
    pub fn remove(&self, waits: bool) -> io::Result<()> {
        if !self.is_added() && self.is_bound() {
            return Ok(());
        }
        let controller = self.controller()?;
        let is_complete = self.is_our_mode() && self.is_added();
        self.take_out()?;
        if !is_complete {
            return self.bind_what_settles(&controller);
        }
        self.bind(&controller)?;
        self.waits(waits, &controller)
    }

    fn waits(&self, waits: bool, controller: &str) -> io::Result<()> {
        if !waits {
            return Ok(());
        }
        let done = self.comes_or_settles(controller, &self.parts());
        done.map_err(io::Error::other)
    }

    /// USB is let go though our mode is complete: a program that holds a part of USB started again, or is not there. Without this nothing
    /// would take it before the next restart. One try, first with ours: whoever asks for it does so until it is taken.
    /// `waits`: as for [`Self::remove`].
    pub fn bind_again(&self, waits: bool) -> io::Result<()> {
        if !self.is_our_mode() || self.is_bound() {
            return Ok(());
        }
        let controller = self.controller()?;
        let take = || self.files.write(&self.at(CONTROLLER), &controller);
        let taken = take();
        if taken.is_err() {
            if !self.is_added() {
                return taken;
            }
            self.take_out()?;
            take()?;
        }
        self.waits(waits, &controller)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::cmp::Reverse;
    use std::os::unix::fs::MetadataExt;

    const USB: &str = "f9100000.usb";

    /// `refuses`: which steps fail, counted from 1. `leaves`: the computer is gone as long as the adapter is there.
    struct Fake {
        steps: RefCell<Vec<String>>,
        refuses: Vec<usize>,
        /// So often the computer does not set USB up after it was taken.
        stuck: std::cell::Cell<usize>,
        leaves: bool,
        root: PathBuf,
        /// After this step init changes the mode to one with these parts.
        meanwhile: RefCell<Option<(usize, Vec<&'static str>)>>,
    }

    impl Fake {
        fn step(&self, what: String) -> io::Result<()> {
            let mut steps = self.steps.borrow_mut();
            steps.push(what);
            if self.refuses.contains(&steps.len()) {
                return Err(ErrorKind::Other.into());
            }
            Ok(())
        }

        fn changes(&self) -> io::Result<()> {
            let steps = self.steps.borrow().len();
            if let Some((_, parts)) = self
                .meanwhile
                .borrow_mut()
                .take_if(|(step, _)| *step == steps)
            {
                let at = |part: &str| self.root.join(GADGET).join(part);
                for part in [FIRST, "configs/c.1/f2", LAST] {
                    fs::remove_file(at(part))?;
                }
                fs::write(at(NAME), "rndis,mass_storage,bulk")?;
                for part in parts {
                    symlink("dji", at(part))?;
                }
            }
            Ok(())
        }
    }

    impl Files for Fake {
        fn read(&self, path: &Path) -> Option<String> {
            let is_gone = self.root.join(GADGET).join(OURS).symlink_metadata().is_ok();
            if self.leaves && path.ends_with("state") && is_gone {
                return Some("default".into());
            }
            if self.stuck.get() > 0 && path.ends_with("state") {
                return Some("addressed".into());
            }
            Kernel.read(path)
        }
        fn write(&self, path: &Path, text: &str) -> io::Result<()> {
            self.step(format!("USB {:?}", text.trim()))?;
            Kernel.write(path, text)?;
            if text == NONE {
                self.stuck.set(self.stuck.get().saturating_sub(1));
            }
            self.changes()
        }
        fn link(&self, to: &Path, at: &Path) -> io::Result<()> {
            self.step("link".into())?;
            Kernel.link(to, at)?;
            self.changes()
        }
        fn unlink(&self, at: &Path) -> io::Result<()> {
            self.step("unlink".into())?;
            Kernel.unlink(at)?;
            self.changes()
        }
        /// This computer's disk counts files up.
        fn links(&self, folder: &Path) -> Vec<OsString> {
            let mut all = links(folder);
            all.sort_by_key(|one| Reverse(one.metadata().unwrap().ino()));
            all.iter().map(fs::DirEntry::file_name).collect()
        }
    }

    struct Bench(Gadget<Fake>);

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0.root);
        }
    }

    fn bench(name: &str, refuses: &[usize], leaves: bool) -> Bench {
        let root = std::env::temp_dir().join(format!("tg-usbnet-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let put = |file: &str, text: &str| {
            let file = root.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        };
        put(&format!("{GADGET}/{NAME}"), MODE);
        put(&format!("{GADGET}/{CONTROLLER}"), USB);
        put(&format!("{GADGET}/{CARD}"), "\n");
        put(&format!("{GADGET}/functions/x"), "");
        put(&format!("{CONTROLLERS}/{USB}/state"), "configured\n");
        let fake = Fake {
            steps: RefCell::default(),
            refuses: refuses.into(),
            stuck: std::cell::Cell::new(0),
            leaves,
            root: root.clone(),
            meanwhile: RefCell::default(),
        };
        let mut gadget = Gadget::with(&root, fake);
        gadget.comes_back = Duration::from_millis(250);
        gadget.settles = Duration::from_millis(30);
        gadget.pause = Duration::from_millis(10);
        for part in [FIRST, "configs/c.1/f2", LAST] {
            symlink("x", gadget.at(part)).unwrap();
        }
        Bench(gadget)
    }

    impl Bench {
        fn steps(&self) -> String {
            self.0.files.steps.borrow().join(", ")
        }
        fn is_as_before(&self) -> bool {
            self.0.is_bound() && !self.0.is_added() && self.0.is_our_mode()
        }
        fn write(&self, part: &str, text: &str) {
            fs::write(self.0.at(part), text).unwrap();
        }
        /// As init does for DJI's modes: `parts` of them.
        fn djis(&self, parts: &[&str]) {
            for part in [FIRST, "configs/c.1/f2", LAST] {
                let _ = fs::remove_file(self.0.at(part));
            }
            self.write(NAME, "rndis,mass_storage,bulk");
            for part in parts {
                symlink("dji", self.0.at(part)).unwrap();
            }
        }
    }

    #[test]
    fn it_is_added_behind_all_others() {
        let b = bench("adds", &[], false);
        assert!(b.is_as_before() && b.0.seen() == Seen::Ready && !b.0.is_card_lent());
        b.0.add().unwrap();
        assert_eq!(b.steps(), format!("USB \"\", link, USB {USB:?}"));
        assert!(b.0.is_added() && b.0.is_bound() && b.0.is_last());
        // init took all parts out and put them in again, behind ours
        fs::remove_file(b.0.at(LAST)).unwrap();
        symlink("x", b.0.at(LAST)).unwrap();
        assert!(!b.0.is_last());
        b.0.add().unwrap();
        assert!(b.0.is_last() && b.0.is_bound());
        b.0.remove(true).unwrap();
        assert!(b.is_as_before());
    }

    #[test]
    fn whatever_is_refused_usb_comes_back() {
        for refuses in [&[1][..], &[2], &[3], &[3, 4], &[3, 5, 6, 7], &[2, 3, 4]] {
            let b = bench("refused", refuses, false);
            let why = b.0.add().unwrap_err();
            assert!(b.is_as_before(), "{refuses:?}: {why}: {}", b.steps());
        }
    }

    #[test]
    fn a_computer_that_stays_away_gets_the_old_ones() {
        let b = bench("away", &[], true);
        let why = b.0.add().unwrap_err();
        assert_eq!(why, "the computer did not come back. USB is as before");
        assert!(b.is_as_before() && b.0.seen() == Seen::Ready);
        // nobody was there: nobody is waited for
        let b = bench("nobody", &[], true);
        fs::write(b.0.root.join(CONTROLLERS).join(USB).join("state"), "x").unwrap();
        b.0.add().unwrap();
    }

    /// Connected, and not set up: once in three on the goggles. `stuck`: at so many turns, with the first letting go.
    #[test]
    fn a_computer_that_does_not_set_it_up_gets_it_again() {
        let off_on = format!("USB \"\", USB {USB:?}");
        for stuck in [2, 3] {
            let b = bench("again-add", &[], false);
            b.0.files.stuck.set(stuck);
            b.0.add().unwrap();
            let first = format!("USB \"\", link, USB {USB:?}");
            let more = vec![off_on.as_str(); stuck - 1].join(", ");
            assert_eq!(b.steps(), format!("{first}, {more}"));
            assert!(b.0.is_added() && b.0.seen() == Seen::Ready);
            assert_eq!(b.0.rounds() as usize, stuck - 1);
        }
        // when ours is taken out, and when a part of USB started again
        for is_out in [true, false] {
            let b = bench("again-out", &[], false);
            if is_out {
                symlink("x", b.0.at(OURS)).unwrap();
                b.0.files.stuck.set(2);
                b.0.remove(true).unwrap();
            } else {
                b.write(CONTROLLER, "\n");
                b.0.files.stuck.set(1);
                b.0.bind_again(true).unwrap();
            }
            assert!(b.is_as_before() && b.0.seen() == Seen::Ready, "{is_out}");
            assert!(b.steps().ends_with(&off_on), "{}", b.steps());
        }
    }

    /// With ours it never does: the old ones come, and they are waited for as well. In the end it is said.
    #[test]
    fn a_computer_that_never_sets_it_up() {
        let b = bench("never", &[], false);
        b.0.files.stuck.set(5);
        let why = b.0.add().unwrap_err();
        assert_eq!(why, "the computer did not come back. USB is as before");
        assert!(b.is_as_before() && b.0.seen() == Seen::Ready);
        b.0.files.stuck.set(100);
        let why = b.0.add().unwrap_err();
        assert!(why.ends_with("the old parts, but the computer did not come back"));
        assert!(b.is_as_before(), "but USB is taken");
        symlink("x", b.0.at(OURS)).unwrap();
        assert!(b.0.remove(true).is_err() && b.is_as_before());
    }

    /// At the end of the goggles or of the program there is no time for that.
    #[test]
    fn nobody_is_waited_for_at_the_end() {
        let b = bench("over", &[], false);
        symlink("x", b.0.at(OURS)).unwrap();
        b.0.files.stuck.set(100);
        b.0.remove(false).unwrap();
        assert!(b.is_as_before());
        assert_eq!(b.steps(), format!("USB \"\", unlink, USB {USB:?}"));
        b.0.over.store(true, Ordering::Release);
        b.0.remove(true).unwrap();
        b.0.add().unwrap();
    }

    /// init begins with another mode while we wait for the computer, or in the pause: its own is bound, and is not let go once more.
    #[test]
    fn a_change_of_mode_while_the_computer_is_waited_for() {
        for step in [2, 3] {
            let b = bench("mode-wait", &[], false);
            b.write(CONTROLLER, "\n");
            b.0.files.stuck.set(100);
            *b.0.files.meanwhile.borrow_mut() =
                Some((step, vec!["configs/c.1/f1", "configs/c.1/f3"]));
            assert!(b.0.bind_again(true).is_err());
            assert!(b.0.is_bound() && !b.0.is_our_mode(), "{}", b.steps());
            assert!(b.steps().matches(USB).count() <= 2, "{}", b.steps());
        }
    }

    /// At each step init begins with another mode: what it has at the end is bound, all of it and without ours.
    #[test]
    fn a_change_of_mode_in_the_middle() {
        for step in 1..=3 {
            let b = bench("mode", &[], step == 3);
            *b.0.files.meanwhile.borrow_mut() =
                Some((step, vec!["configs/c.1/f1", "configs/c.1/f3"]));
            let why = b.0.add().unwrap_err();
            assert!(why.contains("another mode"), "{step}: {why}");
            assert!(b.0.is_bound() && !b.0.is_added(), "{step}: {}", b.steps());
            assert_eq!(b.0.parts().len(), 2);
        }
        // or with none: it is init's
        let b = bench("none", &[], false);
        *b.0.files.meanwhile.borrow_mut() = Some((1, vec![]));
        b.0.add().unwrap_err();
        assert!(!b.0.is_bound() && !b.0.is_added());
    }

    #[test]
    fn an_end_in_the_middle_is_mended() {
        // before it was linked, after it, and when it was bound
        for (is_linked, is_bound) in [(false, false), (true, false), (true, true)] {
            let b = bench("middle", &[], false);
            if is_linked {
                symlink("x", b.0.at(OURS)).unwrap();
            }
            if !is_bound {
                b.write(CONTROLLER, "\n");
                assert!(b.0.add().is_err());
            }
            b.0.remove(true).unwrap();
            assert!(b.is_as_before(), "{is_linked} {is_bound}");
        }
        // a part's program started again, and ours is what does not fit any more
        let b = bench("again", &[1], false);
        symlink("x", b.0.at(OURS)).unwrap();
        b.write(CONTROLLER, "\n");
        b.0.bind_again(false).unwrap();
        assert!(b.is_as_before());
        // it is refused for a long time: each try says so, and the first that can be done is done
        let b = bench("long", &(1..=30).collect::<Vec<_>>(), false);
        b.write(CONTROLLER, "\n");
        for _ in 0..30 {
            assert!(b.0.bind_again(false).is_err() && !b.0.is_bound());
        }
        b.0.bind_again(false).unwrap();
        assert!(b.is_as_before());
    }

    #[test]
    fn djis_modes_stay_djis() {
        for bound in [USB, "\n"] {
            let b = bench("leaves", &[], false);
            b.0.add().unwrap();
            b.djis(&["configs/c.1/f1", "configs/c.1/f2"]);
            b.write(CONTROLLER, bound);
            b.0.remove(true).unwrap();
            assert!(b.0.is_bound() && !b.0.is_added() && !b.0.is_our_mode());
            // and what is not ours is not taken
            b.write(CONTROLLER, "\n");
            b.0.bind_again(false).unwrap();
            assert!(!b.0.is_bound());
        }
    }

    /// init's "none" may leave parts there, and tgd waits 1 s before it asks for the next mode. With the goggles' own time.
    #[test]
    fn what_is_left_between_two_modes_is_not_taken() {
        let b = bench("between", &[], false);
        symlink("x", b.0.at(OURS)).unwrap();
        b.djis(&[FIRST]);
        b.write(CONTROLLER, "\n");
        let gadget = Gadget::new(&b.0.root);
        std::thread::scope(|threads| {
            let takes = threads.spawn(|| gadget.remove(true));
            sleep(Duration::from_millis(2500));
            assert!(!b.0.is_bound() && !b.0.is_added());
            // the next mode begins: from now on again
            b.djis(&[FIRST, "configs/c.1/f3"]);
            let begins = Instant::now();
            takes.join().unwrap().unwrap();
            assert!(begins.elapsed() > Duration::from_millis(2500));
        });
        assert!(b.0.is_bound() && b.0.parts().len() == 2);
    }

    #[test]
    fn a_name_that_is_no_name_yet() {
        let b = bench("name", &[], false);
        assert_eq!(b.0.interface(), None);
        fs::create_dir(b.0.at(FUNCTION)).unwrap();
        for (said, is) in [("usb%d\n", None), ("\n", None), ("usb0\n", Some("usb0"))] {
            fs::write(b.0.at(FUNCTION).join("ifname"), said).unwrap();
            assert_eq!(b.0.interface().as_deref(), is);
        }
    }
}
