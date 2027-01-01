//! What a round reads

use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use home_radio::{self as radio, Reason, Rx, Sure};

use crate::text::{field, first_line, number, read};

/// Where a receiver keeps its lock, its note that its firmware is on the radio, and "a DJI aircraft is armed"
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub source: &'static str,
    pub dir: &'static str,
    pub lock: &'static str,
    /// It can take the radio at rest from another one, and leave it so (radio_between.h has the same list)
    pub quick: bool,
}

/// The four receivers that Home always looks at, installed or not, and DJI's own radio while it is switched off (rust/app/src/rest.rs): as long
/// as that is so no receiver begins, and nobody asks for it by this name
pub const PLACES: [Place; 5] = [
    Place { source: "analog", dir: "data/analog", lock: "service.lock", quick: true },
    Place { source: "raven", dir: "run/twotoz_analog", lock: "view.lock", quick: false },
    Place { source: "fpvos", dir: "run/fpvos", lock: "view.lock", quick: false },
    Place { source: "open_ofdm", dir: "run/open_ofdm", lock: "view.lock", quick: true },
    Place { source: "dji_off", dir: "run/radio", lock: "rest.lock", quick: false },
];

/// Of a file that could not be opened
fn without(e: &io::Error) -> Sure {
    if e.kind() == ErrorKind::NotFound {
        Sure::No
    } else {
        Sure::Unknown
    }
}

/// By taking it for a moment, together with others who only look
fn is_held(path: &Path) -> Sure {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) => return without(&e),
    };
    match file.try_lock_shared() {
        Ok(()) => Sure::No,
        Err(TryLockError::WouldBlock) => Sure::Yes,
        Err(TryLockError::Error(_)) => Sure::Unknown,
    }
}

fn is_there(path: &Path) -> Sure {
    match fs::metadata(path) {
        Ok(_) => Sure::Yes,
        Err(e) => without(&e),
    }
}

/// A receiver that was killed leaves this power-on's id: DJI's firmware is not back yet
fn is_noted(path: &Path, boot: &str) -> Sure {
    match read(path, 80) {
        Ok(text) if first_line(&text) == boot => Sure::Yes,
        Ok(_) => Sure::No,
        Err(e) => without(&e),
    }
}

/// Such a note has a second line
fn is_between(path: &Path, boot: &str) -> bool {
    read(path, 80).is_ok_and(|text| text.lines().eq([boot, "between"]))
}

fn index(places: &[Place], source: &str) -> Option<Rx> {
    places.iter().position(|p| p.source == source).map(Rx)
}

pub struct Files {
    pub root: PathBuf,
    pub boot: String,
    pub places: Vec<Place>,
}

impl Files {
    pub fn of(&self, name: &str) -> PathBuf {
        self.root.join("run/radio").join(name)
    }

    fn place(&self, p: &Place) -> radio::Place {
        let dir = self.root.join(p.dir);
        let note = dir.join("radio");
        radio::Place {
            lock: is_held(&dir.join(p.lock)),
            note: is_noted(&note, &self.boot),
            between: is_between(&note, &self.boot),
            quick: p.quick && self.goes_straight_on(),
            flying: is_there(&dir.join("flying")),
        }
    }

    /// From one receiver to the next without DJI's firmware in between: only with this file, and only while the core's guard runs. It
    /// puts DJI's firmware back when all others are gone
    pub fn goes_straight_on(&self) -> bool {
        is_there(&self.of("quick_change")) == Sure::Yes && is_held(&self.root.join("run/core/guard.lock")) == Sure::Yes
    }

    fn reason(&self) -> Option<Reason> {
        let text = read(&self.of("why"), 200).ok()?;
        let why = field(&text, "why", 80).filter(|w| !w.is_empty())?;
        Some(Reason {
            seq: number(field(&text, "seq", 16)?),
            rx: index(&self.places, field(&text, "source", 24)?)?,
            stays: field(&text, "stays", 4).is_some(),
            text: why.into(),
        })
    }

    /// Without a look at the locks: that takes them for a moment, and not every receiver tries twice
    pub fn says_armed(&self) -> bool {
        let of = |p: &Place| self.root.join(p.dir).join("flying");
        self.places.iter().map(of).chain([self.of("flying")]).any(|f| is_there(&f) == Sure::Yes)
    }

    pub fn look(&self, link: radio::Link, now: i64) -> radio::Look {
        let left = read(&self.of("left"), 24).ok().and_then(|text| index(&self.places, first_line(&text)));
        radio::Look {
            places: self.places.iter().map(|p| self.place(p)).collect(),
            flying: is_there(&self.of("flying")),
            reason: self.reason(),
            left,
            link,
            now,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_on_only_with_the_file_and_a_guard_that_runs() {
        let root = std::env::temp_dir().join(format!("home-disk-look-{}", std::process::id()));
        for dir in ["run/radio", "run/core"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        let files = Files { root: root.clone(), boot: "b".into(), places: PLACES.to_vec() };
        fs::write(files.of("quick_change"), "").unwrap();
        assert!(!files.goes_straight_on(), "no guard ever ran");
        let guard = File::create(root.join("run/core/guard.lock")).unwrap();
        assert!(!files.goes_straight_on(), "it has ended");
        guard.try_lock().unwrap();
        assert!(files.goes_straight_on());
        fs::remove_file(files.of("quick_change")).unwrap();
        assert!(!files.goes_straight_on());
        fs::remove_dir_all(root).unwrap();
    }
}
