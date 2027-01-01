//! Every receiver, also one that came later than this. It is found in three ways: Home's own four, what each installed mod says
//! in `assets/receiver.txt`, and the files that every receiver leaves in its folder while it runs, whoever it is. What cannot
//! be read never means that nobody has the radio.

mod dji;
mod file;
pub mod modules;

use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rustix::fs::{flock, FlockOperation};

pub use dji::{dji_text, Dji};
pub use file::Receiver;

/// Below the goggles' root.
const MODS: &str = "vendor/tinkerglass/current/mods";
const FILE: &str = "assets/receiver.txt";
/// A line each: `1: FLOCK ADVISORY WRITE <process> <device>:<inode> 0 EOF`.
const LOCKS: &str = "proc/locks";
/// While its aircraft is armed.
const FLYING: &str = "flying";
/// With this start's number as long as its firmware is on the radio, also after it crashed.
const RADIO: &str = "radio";
/// What Home wants. (`run/radio/status` says nothing here: it has no start's number, and may be from a receiver that is gone.)
const WANT: &str = "run/radio/want";
/// Home's own folder: `flying` there is about DJI's link.
pub(crate) const HOMES: &str = "run/radio";
/// In `want`: DJI's firmware is to have the radio.
pub(crate) const NONE: &str = "none";
/// Its mark of the same name is about the Wi-Fi.
pub(crate) const NO_RECEIVER: &str = "run/backpack";

/// Who has the radio, and with it the screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Radio {
    Free,
    /// A receiver that is known.
    Receiver(Receiver),
    /// Somebody may have it. Why, for the user.
    Unclear(String),
}

pub struct Receivers {
    /// Every lock that is held, as the kernel lists it. To try a lock would take it for a moment, and a receiver that starts
    /// just then would give up.
    locks: Option<String>,
    all: Vec<Receiver>,
    /// The first file that cannot be used: a receiver of which nothing is known.
    fault: Option<String>,
}

impl Receivers {
    /// `root`: `/` on the goggles. To be asked anew each time: a mod may come at any time.
    pub fn installed(root: &Path) -> Self {
        let mut found = Receivers {
            locks: fs::read_to_string(root.join(LOCKS)).ok(),
            all: Receiver::built_in(),
            fault: None,
        };
        let mut mods = folders(&root.join(MODS)).unwrap_or_else(|e| {
            found.fault = Some(format!("Receiver list not readable: {e}"));
            vec![]
        });
        let modules = modules::running(root);
        mods.extend(modules.iter().map(|(_, folder)| folder.clone()));
        let mut seen: Vec<String> = vec![];
        for one in mods {
            // a module's folder is named after its version
            let module = modules.iter().find(|(_, folder)| *folder == one);
            let name = match module {
                Some((name, _)) => name.into(),
                None => one.file_name().unwrap_or_default().to_string_lossy(),
            };
            let said = match file::read(&one.join(FILE)) {
                Ok(None) => continue,
                Ok(Some(said)) if seen.contains(&said.id) => Err("duplicate name".into()),
                other => other,
            };
            match said {
                Ok(Some(said)) => {
                    seen.push(said.id.clone());
                    found.add(said, &name);
                }
                Ok(None) => {}
                Err(why) => found.is_unclear(&name, &why),
            }
        }
        found
    }

    fn add(&mut self, said: Receiver, by: &str) {
        match self.all.iter().find(|r| r.id == said.id) {
            None => self.all.push(said),
            Some(ours) if ours.folder == said.folder && ours.lock == said.lock => {}
            Some(_) => self.is_unclear(by, "unexpected folder"),
        }
    }

    fn is_unclear(&mut self, name: &str, why: &str) {
        let text = || format!("Receiver status unknown ({name}): {why}");
        self.fault.get_or_insert_with(text);
    }

    /// Whether any receiver, or Home for DJI's link, says that an aircraft is armed. `home`: tinkerglass' data folder.
    pub fn any_armed(&self, home: &Path, boot: &str) -> bool {
        let mut known = self.all.iter().map(|r| home.join(&r.folder));
        if known.any(|f| is_there(&f.join(FLYING))) || is_there(&home.join(HOMES).join(FLYING)) {
            return true;
        }
        // One that was removed leaves its file for good: here only a note of this start makes it count.
        let now = |f: &PathBuf| is_there(&f.join(FLYING)) && is_marked(&f.join(RADIO), boot);
        places(home).map_or(true, |all| all.iter().any(now))
    }

    /// Whether Home wants a receiver on the radio: it says so before the receiver starts. A file that says nothing of it counts.
    pub fn is_wanted(home: &Path, boot: &str) -> bool {
        let want = home.join(WANT);
        value(&want, "boot")
            .filter(|b| b == boot || b.is_empty() || boot.is_empty())
            .and_then(|_| value(&want, "source"))
            .is_some_and(|id| id != NONE)
    }

    /// Whether this one says that a DJI aircraft on DJI's own link is armed.
    pub fn is_armed(receiver: &Receiver, home: &Path) -> bool {
        is_there(&home.join(&receiver.folder).join(FLYING))
    }

    /// `boot`: this start's number.
    pub fn radio(&self, home: &Path, boot: &str) -> Radio {
        let marked = |r: &&Receiver| is_marked(&home.join(&r.folder).join(RADIO), boot);
        let held = |r: &&Receiver| self.is_held(&home.join(&r.folder).join(&r.lock));
        let mut all = self.all.iter();
        if let Some(one) = all.find(marked).or_else(|| self.all.iter().find(held)) {
            return Radio::Receiver(one.clone());
        }
        let unclear = self.fault.clone().or_else(|| self.stranger(home, boot));
        unclear.map_or(Radio::Free, Radio::Unclear)
    }

    /// By a program, or in a state that nobody can tell.
    fn is_held(&self, lock: &Path) -> bool {
        let Some(locks) = &self.locks else {
            return cannot_be_taken(lock);
        };
        let inode = match fs::metadata(lock) {
            Ok(about) => format!(":{}", about.ino()),
            Err(e) => return e.kind() != ErrorKind::NotFound,
        };
        // without the device: some file systems name another one here. The same number on two disks only makes us wait.
        let mut held = locks.lines().filter(|line| !is_a_look(line));
        held.any(|line| line.split_whitespace().any(|field| field.ends_with(&inode)))
    }

    /// One that left its traces, but said nothing of itself.
    fn stranger(&self, home: &Path, boot: &str) -> Option<String> {
        let places = match places(home) {
            Ok(places) => places,
            Err(e) => return Some(format!("Receiver status unknown: {e}")),
        };
        let mark = |folder: &&PathBuf| {
            **folder != home.join(NO_RECEIVER) && is_marked(&folder.join(RADIO), boot)
        };
        if let Some(folder) = places.iter().find(mark) {
            let name = folder.file_name().unwrap_or_default().to_string_lossy();
            return Some(format!("Unknown receiver running: {name}"));
        }
        let unknown = |id: &String| id != NONE && self.all.iter().all(|r| r.id != *id);
        let want = home.join(WANT);
        let id = value(&want, "boot")
            .filter(|b| b == boot || b.is_empty() || boot.is_empty())
            .and_then(|_| value(&want, "source"))
            .filter(unknown)?;
        if id.is_empty() {
            return Some("Radio status unknown: file damaged".into());
        }
        Some(format!("Unknown receiver may be running: {id}"))
    }
}

/// Each folder where a receiver may leave its files.
fn places(home: &Path) -> io::Result<Vec<PathBuf>> {
    let mut all = folders(&home.join("data"))?;
    all.extend(folders(&home.join("run"))?);
    Ok(all)
}

/// None when `above` is not there.
fn folders(above: &Path) -> io::Result<Vec<PathBuf>> {
    let all = match fs::read_dir(above) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
        all => all?,
    };
    let mut paths = vec![];
    for one in all {
        let path = one?.path();
        match fs::metadata(&path) {
            Ok(about) if about.is_dir() => paths.push(path),
            Ok(_) => {}
            // removed just now, or a link to nowhere
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    paths.sort();
    Ok(paths)
}

/// The value of one line. A file that is there but says nothing of it has an empty one.
fn value(file: &Path, key: &str) -> Option<String> {
    match fs::read_to_string(file) {
        Ok(text) => {
            let mut all = text.lines().filter_map(|l| l.split_once('='));
            let found = all.find(|(k, _)| *k == key);
            Some(found.map_or(String::new(), |(_, v)| v.trim().into()))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(_) => Some(String::new()),
    }
}

/// Also when nobody can tell.
fn is_there(path: &Path) -> bool {
    path.try_exists().unwrap_or(true)
}

/// `boot` is empty when it cannot be read: then each mark may be of this start.
fn is_marked(file: &Path, boot: &str) -> bool {
    match fs::read_to_string(file) {
        Ok(mark) => boot.is_empty() || mark.lines().next().unwrap_or_default().trim() == boot,
        // a folder of that name is no mark
        Err(e) => e.kind() != ErrorKind::NotFound && !file.is_dir(),
    }
}

/// Who only looks whether a receiver runs (Home, the camera view's part) shares its lock for a moment. A receiver has it alone.
fn is_a_look(line: &str) -> bool {
    let has = |word| line.split_whitespace().any(|field| field == word);
    has("FLOCK") && has("READ")
}

/// Without the kernel's list only a try can tell.
fn cannot_be_taken(lock: &Path) -> bool {
    match File::open(lock) {
        Ok(file) => flock(file, FlockOperation::NonBlockingLockShared).is_err(),
        Err(e) => e.kind() != ErrorKind::NotFound,
    }
}

#[cfg(test)]
mod tests;
