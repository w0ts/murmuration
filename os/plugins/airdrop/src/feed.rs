//! Whether a receiver's picture, and nothing else, is in the display's video layer now. DJI's cameras, the player of the recordings and
//! the Mac's picture use the same layer, each from a program of its own, and only one program can have it at a time: the display
//! itself says which one. The receiver has to say the same. When anything is missing, or not as it always is, the answer is no.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use rustix::time::{clock_gettime, ClockId};

/// The receivers' names, and the programs that show their picture.
const RECEIVERS: [(&str, &str); 4] = [
    ("analog", "analog_view"),
    // the same with its scanners, when one of them is switched on
    ("analog", "analog_view_side"),
    ("fpvos", "fpvos_view"),
    ("open_ofdm", "open_ofdm_view"),
];
/// What Home and the receivers tell each other, below `/` of the goggles.
const RADIO: &str = "data/tinkerglass/run/radio";
const BOOT: &str = "proc/sys/kernel/random/boot_id";
/// A receiver says at least every 2 s how it is.
const OLD_MS: i64 = 3500;
/// It has the layer for so long, and still said that it has a picture. And it has put another one there: see [`Feed::first`].
const SETTLED_MS: i64 = 1000;
/// Not looked at for so long: it may have lent the layer meanwhile.
const GAP_MS: i64 = 500;

#[derive(Debug, PartialEq)]
pub enum Is {
    /// Not any more, and not again: a new one has to begin.
    Over,
    /// It has just begun.
    Soon,
    Sure,
}

pub struct Feed {
    root: PathBuf,
    program: u32,
    since: i64,
    looked: i64,
    /// Where the picture lay when it was first seen with this program: who had the layer before may have left it there.
    first: Option<u64>,
    has_drawn: bool,
    /// When the receiver last spoke.
    said: i64,
    is_over: bool,
}

impl Feed {
    /// `root`: `/` on the goggles. `None`: no receiver's picture.
    pub fn find(root: &Path) -> Option<Self> {
        let now = now();
        let (program, _) = holder(root)?;
        Some(Feed {
            root: root.into(),
            program,
            since: now,
            looked: now,
            first: tg_panel::video_at(root),
            has_drawn: false,
            said: 0,
            is_over: false,
        })
    }

    /// The number of the receiver's program.
    pub fn program(&self) -> u32 {
        self.program
    }

    /// At the last look: whether it has said that it has a picture since it was first seen with the layer. A word from before may be
    /// the last one of a program that is gone.
    pub fn has_said(&self) -> bool {
        !self.is_over && self.said > self.since
    }

    /// Ask before a picture is read, and once more before it is given away.
    pub fn look(&mut self) -> Is {
        let now = now();
        let at = tg_panel::video_at(&self.root);
        let same = holder(&self.root).filter(|(program, _)| *program == self.program);
        let (Some((_, said)), false) = (same, self.is_over) else {
            self.is_over = true;
            return Is::Over;
        };
        if now - self.looked > GAP_MS {
            (self.since, self.first, self.has_drawn) = (now, at, false);
        }
        (self.looked, self.said) = (now, said);
        self.has_drawn |= at.is_some() && self.first.is_some() && at != self.first;
        if self.has_drawn && said >= self.since + SETTLED_MS {
            Is::Sure
        } else {
            Is::Soon
        }
    }
}

/// As the receivers count.
fn now() -> i64 {
    let now = clock_gettime(ClockId::Monotonic);
    now.tv_sec * 1000 + now.tv_nsec / 1_000_000
}

/// The receiver's program whose picture is in the layer, and when it last said so.
fn holder(root: &Path) -> Option<(u32, i64)> {
    let program = tg_panel::video_user(root)?;
    let file = fs::read_link(root.join(format!("proc/{program}/exe"))).ok()?;
    let name = file.file_name()?.to_str()?;
    let (receiver, _) = RECEIVERS.iter().find(|(_, view)| *view == name)?;
    let read = |file: &str| fs::read_to_string(root.join(file)).ok();
    let boot = read(BOOT)?;
    // Home takes this away before the receiver says that it ends
    let want = read(&format!("{RADIO}/want"))?;
    let status = read(&format!("{RADIO}/status"))?;
    let said: i64 = value(&status, "at")?.parse().ok()?;
    let is_on = value(&want, "boot")? == boot.trim()
        && value(&want, "source")? == *receiver
        && value(&status, "source")? == *receiver
        && value(&status, "video")? == "1"
        && (0..=OLD_MS).contains(&(now() - said))
        && is_missing(&root.join(RADIO).join("paused"));
    // the layer once more: all this took its time
    (is_on && tg_panel::video_user(root) == Some(program)).then_some((program, said))
}

/// Of a line `key=value`. A line without its end is not whole.
fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let line = |line: &'a str| {
        line.strip_suffix('\n')?
            .strip_prefix(key)?
            .strip_prefix('=')
    };
    text.split_inclusive('\n').find_map(line)
}

/// It is there while a receiver has lent the layer. Not known: it is there.
fn is_missing(file: &Path) -> bool {
    matches!(fs::symlink_metadata(file), Err(e) if e.kind() == ErrorKind::NotFound)
}

#[cfg(test)]
#[path = "feed_tests.rs"]
pub mod tests;
