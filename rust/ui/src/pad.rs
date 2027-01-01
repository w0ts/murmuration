//! The goggles' own buttons, pressed for somebody who does not have them in the hand: for DJI's menus, which nothing else can press.
//! What is written into a button's device comes out of it for everybody who reads it, as from the button, as with `tg dev key`.
//!
//! - The kernel does not let a key go when who pressed it has ended. So a small program of its own presses ([`serve`]): it is not
//!   told to press and later to let go, but to tap, and lets go also when Home has crashed meanwhile
//! - Before it presses it notes which button ([`Mark`]). When it is killed in the middle, the next such program lets go: Home starts
//!   one for it, also a Home that was started later
//! - A tap is short: nothing that begins with holding a button can come of it
//! - The devices are found by their names, and without the name nothing is written: numbers change when DJI's program starts again
//! - Our own presses come back to us, too: [`Watch`] tells them from the wearer's

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::mem::size_of;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode};
use std::thread::sleep;
use std::time::Duration;

use crate::contract::PATH_INPUT_DIR;
use crate::{child, tg, Key};

/// As `key_hold_ms` in tinkerglass's contract, tried on the goggles with `tg dev key`
pub const TAP_MS: i64 = 100;
/// A tap that begins later than this after it was asked for is not meant any more
const LATE_MS: i64 = 150;
/// The program that taps does not answer
const HANGS_MS: i64 = 600;
/// Nor does it end, though it was told to: with a tap, and closing the devices, which takes the kernel 0.2 s each
const ENDS_MS: i64 = 1000;
/// The one before still ends
const BEFORE_MS: i64 = 500;
/// Letting go has failed: again then
const MEND_MS: i64 = 1000;
/// `home --tap <folder of the devices> <file of the mark>`
pub const TAP_ARG: &str = "--tap";
const DEVICES: usize = 32;
/// A device that is not there is looked for again then
const AGAIN_MS: i64 = 2000;
/// Something that we have written comes back at once
const OWN_MS: i64 = 1000;

pub(crate) const EV_SYN: u16 = 0;
pub(crate) const EV_KEY: u16 = 1;
pub(crate) const SYN_DROPPED: u16 = 3;
/// All keys the kernel knows, a bit each
const KEYS: usize = 0x300 / 8;

/// Back and OK
const GOGGLES: &str = "gpio_keys";
/// DJI's program makes it from what the joystick says
const JOYSTICK: &str = "omc_keys";
/// Of the Motion 3, only read
const MOTION: [&str; 2] = ["ext_key", "wheel_keys"];

/// The device and the number of each button (TG_KEY_*_CODE). The joystick is built in turned: its Up says "down"
const BUTTONS: [(Key, &str, u16); 6] = [
    (Key::Up, JOYSTICK, 108),
    (Key::Down, JOYSTICK, 103),
    (Key::Left, JOYSTICK, 106),
    (Key::Right, JOYSTICK, 105),
    (Key::Ok, GOGGLES, 28),
    (Key::Back, GOGGLES, 158),
];

fn button(key: Key) -> Option<(&'static str, u16)> {
    BUTTONS.iter().find(|(k, ..)| *k == key).map(|(_, device, code)| (*device, *code))
}

/// `struct input_event`: the time, and three numbers in 8 bytes
pub(crate) const EVENT: usize = size_of::<libc::timeval>() + 8;

fn bytes(kind: u16, code: u16, value: i32) -> [u8; EVENT] {
    let mut all = [0; EVENT];
    // the time is the kernel's
    all[EVENT - 8..EVENT - 6].copy_from_slice(&kind.to_ne_bytes());
    all[EVENT - 6..EVENT - 4].copy_from_slice(&code.to_ne_bytes());
    all[EVENT - 4..].copy_from_slice(&value.to_ne_bytes());
    all
}

/// When it came, ms. 0: nobody has said
pub(crate) fn came(all: &[u8; EVENT]) -> i64 {
    const WORD: usize = (EVENT - 8) / 2;
    let word = |at: usize| all[at..at + WORD].iter().rev().fold(0i64, |sum, byte| (sum << 8) | i64::from(*byte));
    word(0).saturating_mul(1000).saturating_add(word(WORD) / 1000)
}

/// Its kind, code and value
pub(crate) fn event(all: &[u8; EVENT]) -> (u16, u16, i32) {
    let two = |at: usize| u16::from_ne_bytes([all[at], all[at + 1]]);
    let value = [all[EVENT - 4], all[EVENT - 3], all[EVENT - 2], all[EVENT - 1]];
    (two(EVENT - 8), two(EVENT - 6), i32::from_ne_bytes(value))
}

// ---- the devices ----

/// Where they are. Elsewhere than in /dev/input they are made up, for tests: files, each with its name and, while a key is down,
/// that beside it
#[derive(Clone, Debug)]
pub struct Devices(PathBuf);

impl Default for Devices {
    fn default() -> Self {
        Self(PATH_INPUT_DIR.into())
    }
}

impl Devices {
    pub fn at(folder: &Path) -> Self {
        Self(folder.into())
    }

    fn is_real(&self) -> bool {
        self.0 == Path::new(PATH_INPUT_DIR)
    }

    /// Which start of the goggles this is
    fn boot(&self) -> String {
        let file = if self.is_real() { "/proc/sys/kernel/random/boot_id".into() } else { self.0.join("boot_id") };
        // nobody knows: then every mark is of this one, and to let go too often does no harm
        fs::read_to_string(file).map_or_else(|_| "-".into(), |id| id.trim_end().into())
    }

    /// Without opening one: closing it again takes the kernel 0.2 s
    fn find(&self, name: &str) -> io::Result<PathBuf> {
        let is = |i: &usize| {
            let file = if self.is_real() { format!("/sys/class/input/event{i}/device/name").into() } else { self.0.join(format!("event{i}.name")) };
            fs::read_to_string(file).is_ok_and(|n| n.trim_end() == name)
        };
        let i = (0..DEVICES).find(is).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no device {name}")))?;
        Ok(self.0.join(format!("event{i}")))
    }

    fn open(&self, name: &str, writes: bool) -> io::Result<File> {
        // only the made-up ones have an end
        OpenOptions::new().read(true).append(writes).custom_flags(libc::O_NONBLOCK).open(self.find(name)?)
    }

    /// Its times are then those of [`tg::now`]. Only for who has this file open
    pub(crate) fn has_our_clock(&self, device: &File) -> io::Result<()> {
        if !self.is_real() {
            return Ok(());
        }
        let clock = libc::CLOCK_MONOTONIC as libc::c_int; // another type on the Mac
                                                          // EVIOCSCLOCKID
        let ask = (1u32 << 30) | ((size_of::<libc::c_int>() as u32) << 16) | (0x45 << 8) | 0xa0;
        // SAFETY: an open file, and a number of the size that the request itself has in it
        if unsafe { libc::ioctl(device.as_raw_fd(), ask as _, &raw const clock) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Whether any key of it is down
    fn is_down(&self, name: &str, device: &File) -> io::Result<bool> {
        if !self.is_real() {
            return Ok(self.find(name)?.with_extension("down").exists());
        }
        let mut keys = [0u8; KEYS];
        // EVIOCGKEY
        let ask = (2u32 << 30) | ((KEYS as u32) << 16) | (0x45 << 8) | 0x18;
        // SAFETY: an open file, and `keys` with the size that the request itself has in it
        if unsafe { libc::ioctl(device.as_raw_fd(), ask as _, keys.as_mut_ptr()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(keys.iter().any(|k| *k != 0))
    }
}

/// One change of a key, in one write: all of it, or it is an error
fn turn(device: &mut File, code: u16, is_down: bool) -> io::Result<()> {
    let both = [bytes(EV_KEY, code, i32::from(is_down)), bytes(EV_SYN, 0, 0)].concat();
    match device.write(&both)? {
        n if n == both.len() => Ok(()),
        _ => Err(io::ErrorKind::WriteZero.into()),
    }
}

// ---- the mark ----

/// Which button is down, in a file that is empty while none is, with the start of the goggles that it is about: normally the file is in
/// memory, but where it is not, it is still there after a restart, and the button is not.
/// Who may press has it locked, so that the next one waits until that one has ended
struct Mark {
    file: File,
    boot: String,
}

impl Mark {
    fn open(path: &Path, boot: String) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
        let until = tg::now() + BEFORE_MS;
        while !tg::lock(&file) {
            if tg::now() >= until {
                // it hangs, and Home ends it: letting go does no harm meanwhile
                tg::log('W', "button of the web page: another one is still there");
                break;
            }
            sleep(Duration::from_millis(5));
        }
        Ok(Self { file, boot })
    }

    fn is_set(path: &Path) -> bool {
        fs::metadata(path).is_ok_and(|m| m.len() > 0)
    }

    fn set(&self, name: &str, code: u16) -> io::Result<()> {
        self.file.write_all_at(self.text(name, code).as_bytes(), 0)
    }

    fn text(&self, name: &str, code: u16) -> String {
        format!("{} {name} {code}\n", self.boot)
    }

    fn clear(&self) -> io::Result<()> {
        self.file.set_len(0)
    }

    /// Lets go what the one before has left down, in this start of the goggles
    fn let_go(&self, at: &Devices) -> io::Result<()> {
        let mut text = [0; 128];
        let long = self.file.read_at(&mut text, 0)?;
        let text = String::from_utf8_lossy(&text[..long]);
        let button = BUTTONS.iter().find(|(_, name, code)| *text == self.text(name, *code));
        if let Some((_, name, code)) = button {
            match at.open(name, true).and_then(|mut device| turn(&mut device, *code, false)) {
                // with its device the button is gone, too
                Err(why) if why.kind() != io::ErrorKind::NotFound => return Err(why),
                _ => {}
            }
        }
        self.clear()
    }
}

// ---- the program that taps ----

/// What it says to each tap
const DONE: u8 = b'+';
/// Not pressed: another button is down, or it came too late
const NOT: u8 = b'-';
const FAILED: u8 = b'!';

struct Tapper {
    at: Devices,
    mark: Mark,
    all: [(&'static str, File); 2],
}

impl Tapper {
    fn open(at: Devices, mark: &Path) -> io::Result<Self> {
        let mark = Mark::open(mark, at.boot())?;
        mark.let_go(&at)?;
        let all = [(GOGGLES, at.open(GOGGLES, true)?), (JOYSTICK, at.open(JOYSTICK, true)?)];
        Ok(Self { at, mark, all })
    }

    /// Whether it was pressed. It is let go in any case
    fn tap(&mut self, key: Key, until: i64) -> io::Result<bool> {
        let (name, code) = button(key).ok_or(io::ErrorKind::InvalidInput)?;
        for (name, device) in &self.all {
            if self.at.is_down(name, device)? {
                return Ok(false);
            }
        }
        if tg::now() > until {
            return Ok(false);
        }
        let device = self.all.iter_mut().find(|(n, _)| *n == name).map(|(_, device)| device).ok_or(io::ErrorKind::NotFound)?;
        self.mark.set(name, code)?;
        let pressed = turn(device, code, true);
        if pressed.is_ok() {
            sleep(Duration::from_millis(TAP_MS as u64));
        }
        // also when the press has failed: half of it may have come
        let let_go = turn(device, code, false).or_else(|_| turn(device, code, false));
        // when that has failed the mark stays, and the next one does it
        let_go.and_then(|()| self.mark.clear()).and(pressed).map(|()| true)
    }
}

/// `<key's number> <until>` in a line each, until nobody is there any more. One that fails ends it: the next one opens the devices anew
fn listen(asks: impl Read, mut says: impl Write, tapper: &mut Tapper) -> io::Result<()> {
    for line in BufReader::new(asks).lines() {
        let line = line?;
        let word = line.split_once(' ').and_then(|(key, until)| Some((Key::from_number(key.parse().ok()?)?, until.parse().ok()?)));
        let (key, until) = word.ok_or(io::ErrorKind::InvalidData)?;
        let done = tapper.tap(key, until);
        // nobody may be there to hear it
        says.write_all(&[match done {
            Ok(true) => DONE,
            Ok(false) => NOT,
            Err(_) => FAILED,
        }])?;
        says.flush()?;
        done?;
    }
    Ok(())
}

/// All that would end it and can be told not to. Not those that come of a fault of its own
const ENDS: [libc::c_int; 15] = [
    libc::SIGHUP,
    libc::SIGINT,
    libc::SIGQUIT,
    libc::SIGUSR1,
    libc::SIGUSR2,
    libc::SIGPIPE,
    libc::SIGALRM,
    libc::SIGTERM,
    libc::SIGTSTP,
    libc::SIGTTIN,
    libc::SIGTTOU,
    libc::SIGXCPU,
    libc::SIGVTALRM,
    libc::SIGPROF,
    libc::SIGIO,
];

/// `home --tap <folder> <mark>`, with a line from Home and one back
pub fn serve(folder: &Path, mark: &Path) -> ExitCode {
    // SAFETY: two calls that take numbers. Who ends Home and all that belongs to it must not end this one between down and up: it
    // ends by itself, when Home is gone
    unsafe {
        libc::setsid();
        for signal in ENDS {
            libc::signal(signal, libc::SIG_IGN);
        }
    }
    let done = Tapper::open(Devices::at(folder), mark).and_then(|mut t| listen(io::stdin().lock(), io::stdout(), &mut t));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            tg::log('W', &format!("button of the web page: {why}"));
            ExitCode::FAILURE
        }
    }
}

// ---- Home's side ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    Done,
    /// Another button was down
    Not,
    /// Nothing can be pressed
    Failed,
}

/// Who presses for Home, one after the other
pub trait Taps {
    /// Somebody may press soon
    fn ready(&mut self) -> io::Result<()>;
    /// It is not waited for: `heard` says what came of it
    fn tap(&mut self, key: Key) -> io::Result<()>;
    /// A tap is on its way
    fn is_busy(&self) -> bool;
    fn heard(&mut self) -> Option<Said>;
    /// Nobody presses for now
    fn rest(&mut self);
    /// Every round, whatever is on the screen: lets go what was left down
    fn mend(&mut self) {}
}

/// The program is started once, before the first tap, and ends when Home is on the screen again
pub struct Helper {
    program: PathBuf,
    at: Devices,
    mark: PathBuf,
    child: Option<Child>,
    /// Those that end, and until when they may
    old: Vec<(Child, i64)>,
    /// One is on its way, and since when
    waits: Option<i64>,
    /// A button may be down that nobody lets go
    owes: bool,
    next: i64,
}

impl Helper {
    /// `mark`: a file in memory
    pub fn new(program: &Path, at: Devices, mark: &Path) -> Self {
        // the Home before this one may have been killed
        Self { program: program.into(), at, mark: mark.into(), child: None, old: vec![], waits: None, owes: true, next: 0 }
    }

    /// Home itself, also after its file was replaced
    pub fn of_home(mark: &Path) -> Self {
        Self::new(Path::new("/proc/self/exe"), Devices::default(), mark)
    }

    /// Its number, for a test that ends it
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    /// A button may still have to be let go, for a test
    pub fn is_owing(&self) -> bool {
        self.owes
    }

    fn start(&self) -> io::Result<Child> {
        child::start(Command::new(&self.program).arg(TAP_ARG).arg(&self.at.0).arg(&self.mark))
    }

    /// It is not waited for: that would hold Home up
    fn leave(&mut self, mut child: Child) {
        // that is its end, after what it does now
        child.stdin = None;
        self.old.push((child, tg::now() + ENDS_MS));
        self.owes = true;
    }

    fn collect(&mut self) {
        let now = tg::now();
        self.old.retain_mut(|(child, until)| {
            if now >= *until {
                // it hangs. It may have ended by itself
                let _ = child.kill();
            }
            matches!(child.try_wait(), Ok(None))
        });
    }

    /// It has ended or hangs. The next one lets go what it may have left down, before all else
    fn lost(&mut self) -> Said {
        if let Some(mut child) = self.child.take() {
            // it may have ended by itself
            let _ = child.kill();
            self.leave(child);
        }
        if let Err(why) = self.ready() {
            tg::log('E', &format!("button of the web page: {why}"));
        }
        Said::Failed
    }

    fn write(&mut self, line: &str) -> io::Result<()> {
        let to = self.child.as_mut().and_then(|c| c.stdin.as_mut()).ok_or(io::ErrorKind::BrokenPipe)?;
        // so short a line goes at once or not at all
        to.write_all(line.as_bytes())
    }
}

impl Taps for Helper {
    fn ready(&mut self) -> io::Result<()> {
        if self.child.is_none() {
            self.collect();
            self.child = Some(self.start()?);
        }
        Ok(())
    }

    fn tap(&mut self, key: Key) -> io::Result<()> {
        if self.waits.is_some() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.ready()?;
        let now = tg::now();
        if let Err(why) = self.write(&format!("{} {}\n", key.number(), now + LATE_MS)) {
            self.rest();
            return Err(why);
        }
        self.waits = Some(now);
        Ok(())
    }

    fn is_busy(&self) -> bool {
        self.waits.is_some()
    }

    fn heard(&mut self) -> Option<Said> {
        self.collect();
        let since = self.waits?;
        let mut word = [0];
        let said = match self.child.as_mut().and_then(|c| c.stdout.as_mut()).map(|from| from.read(&mut word)) {
            Some(Ok(1)) if word[0] == DONE => Said::Done,
            Some(Ok(1)) if word[0] == NOT => Said::Not,
            Some(Err(why)) if matches!(why.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => {
                if tg::now() - since < HANGS_MS {
                    return None;
                }
                self.lost()
            }
            _ => self.lost(),
        };
        self.waits = None;
        Some(said)
    }

    fn rest(&mut self) {
        if let Some(child) = self.child.take() {
            self.leave(child);
        }
        self.waits = None;
        self.collect();
    }

    fn mend(&mut self) {
        if !self.owes {
            return;
        }
        self.collect();
        // while it has something to do, `heard` finds out
        if self.waits.is_none() && self.child.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
            self.child = None;
        }
        // the one that is there does it, or the end of one is waited for
        if self.child.is_some() || !self.old.is_empty() {
            return;
        }
        let now = tg::now();
        if !Mark::is_set(&self.mark) {
            self.owes = false;
        } else if now >= self.next {
            self.next = now + MEND_MS;
            match self.start() {
                Ok(child) => self.leave(child),
                Err(why) => tg::log('E', &format!("button of the web page: not let go: {why}")),
            }
        }
    }
}

// ---- the wearer ----

/// Whether the wearer uses the buttons, while Home is hidden. Nobody loses an event by it. They are read only around the page's
/// presses: what came before then waits in the kernel, with its time
#[derive(Default)]
pub struct Watch {
    at: Devices,
    /// They stay open: closing one takes the kernel 0.2 s
    all: Vec<(&'static str, File)>,
    next: i64,
    /// What our own taps will bring, and until when
    own: VecDeque<(u16, i32, i64)>,
    /// One was opened then: what was pressed on it before is not known
    opened: Option<i64>,
    reads: u64,
}

impl Watch {
    pub fn new(at: Devices) -> Self {
        Self { at, ..Self::default() }
    }

    /// Somebody may press soon
    pub fn open(&mut self, now: i64) {
        if now < self.next {
            return;
        }
        self.next = now + AGAIN_MS;
        for name in [GOGGLES, JOYSTICK].into_iter().chain(MOTION) {
            if self.all.iter().any(|(n, _)| *n == name) {
                continue;
            }
            if let Ok(mut device) = self.at.open(name, false) {
                if let Err(why) = self.at.has_our_clock(&device) {
                    tg::log('W', &format!("button of the web page: {name}: {why}"));
                }
                if !self.at.is_real() {
                    // as a device: only what comes from now on
                    let _ = io::copy(&mut device, &mut io::sink());
                }
                self.all.push((name, device));
                self.opened = Some(now);
            }
        }
    }

    /// How often they were read, for a test
    pub fn reads(&self) -> u64 {
        self.reads
    }

    /// Whether both of the goggles' own are looked at: else nobody knows what the wearer does
    pub fn sees(&self) -> bool {
        [GOGGLES, JOYSTICK].iter().all(|name| self.all.iter().any(|(n, _)| n == name))
    }

    /// We are about to tap it
    pub fn expect(&mut self, key: Key, now: i64) {
        if let Some((_, code)) = button(key) {
            self.own.extend([1, 0].map(|value| (code, value, now + OWN_MS)));
        }
    }

    /// It was not tapped
    pub fn forget(&mut self) {
        self.own.clear();
    }

    /// Whether one of these events was the wearer's
    fn is_wearers(own: &mut VecDeque<(u16, i32, i64)>, (kind, code, value): (u16, u16, i32)) -> bool {
        match kind {
            EV_KEY => match own.iter().position(|(c, v, _)| (*c, *v) == (code, value)) {
                Some(i) => {
                    own.remove(i);
                    false
                }
                None => true,
            },
            // some were lost: they may have been
            _ => (kind, code) == (EV_SYN, SYN_DROPPED),
        }
    }

    /// When the wearer has last used a button since the last look, or may have
    pub fn look(&mut self, now: i64) -> Option<i64> {
        self.open(now);
        self.own.retain(|(_, _, until)| now < *until);
        self.reads += 1;
        let mut used = self.opened.take();
        let own = &mut self.own;
        self.all.retain_mut(|(_, device)| {
            let mut one = [0; EVENT];
            loop {
                match device.read(&mut one) {
                    Ok(EVENT) if Self::is_wearers(own, event(&one)) => {
                        let at = Some(came(&one)).filter(|at| (1..now).contains(at)).unwrap_or(now);
                        used = used.max(Some(at));
                    }
                    Ok(EVENT) => {}
                    Ok(_) => return true,
                    Err(why) if matches!(why.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => return true,
                    // DJI's program was started again, and the joystick with it
                    Err(_) => return false,
                }
            }
        });
        used
    }
}

#[cfg(test)]
#[path = "pad/tests.rs"]
mod tests;
