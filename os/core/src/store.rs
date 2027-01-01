//! What the user chose for the plugins: their settings, and which start at power-on.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tg_plugin::Settings;
use tg_sys::{aside, spare};

/// Beside it, empty: the choices have been saved once, so goggles without them have lost them. The core's other notes do not say that:
/// they are written also when the storage had no room for the choices.
const ONCE: &str = "chosen";

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Choices {
    #[serde(default)]
    pub at_power_on: BTreeSet<String>,
    #[serde(default)]
    pub settings: BTreeMap<String, Settings>,
    /// The file was damaged, and the user has chosen nothing for the network since.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lost: bool,
    /// The user has deleted or changed a password: what was put aside before may still have it, and is to go.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clears: bool,
}

/// What the file was like when it was last looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// There is none yet.
    New,
    Whole,
    /// Nobody can tell what was in it. The next that is kept puts it aside first.
    Damaged,
    /// It is there, and the storage does not give it: nothing is written over it.
    Unreadable,
}

pub struct Store {
    path: PathBuf,
    pub now: Choices,
    pub found: Found,
}

impl Store {
    pub fn open(path: &Path) -> Self {
        let mut store = Store {
            path: path.into(),
            now: Choices::default(),
            found: Found::New,
        };
        // of one that ended while it wrote: there are passwords in it
        if let Err(e) = gone(&store.part()) {
            eprintln!("an unfinished file of the settings is not removed yet: {e}");
        }
        store.look();
        store
    }

    /// Reads it. Nothing is chosen when it is not whole.
    fn look(&mut self) {
        let path = self.path.display();
        (self.found, self.now) = match fs::read(&self.path) {
            Ok(text) => match serde_json::from_slice(&text) {
                Ok(now) => (Found::Whole, now),
                Err(e) => {
                    // not its text: that may have a word of the file in it
                    let (line, column) = (e.line(), e.column());
                    eprintln!("{path}: damaged, line {line}, column {column}");
                    (Found::Damaged, Choices::default())
                }
            },
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                eprintln!("{path}: {e}");
                (Found::Unreadable, Choices::default())
            }
            // put aside, and then the power went or there was no room for a new one; or lost
            Err(_) if self.was_there() => {
                eprintln!("{path}: gone");
                (Found::Damaged, Choices::default())
            }
            Err(_) => (Found::New, Choices::default()),
        };
        if self.found == Found::Whole {
            self.note();
            self.clear();
        }
    }

    fn part(&self) -> PathBuf {
        self.path.with_extension("new")
    }

    /// Goggles of an earlier version have no note yet.
    fn note(&self) {
        let once = self.path.with_file_name(ONCE);
        if aside::is_there(&once) {
            return;
        }
        // the choices first, also when the power goes now
        let noted = self.settled().and_then(|()| {
            spare::save(&once, 0, || {
                let mut new = OpenOptions::new();
                new.write(true).create_new(true).mode(0o600).open(&once)
            })
        });
        if let Err(e) = noted {
            // tried again with the next that is kept
            eprintln!("{}: {e}", once.display());
        }
    }

    /// The new name of the file is on the storage.
    fn settled(&self) -> io::Result<()> {
        let folder = self.path.parent().unwrap_or(Path::new("."));
        File::open(folder)?.sync_all()
    }

    fn was_there(&self) -> bool {
        // itself: a link that leads to nothing
        let once = self.path.with_file_name(ONCE);
        aside::has(&self.path) || [&once, &self.path].iter().any(|path| aside::is_there(path))
    }

    /// Of one that could not be read. True: it is no longer so.
    pub fn look_again(&mut self) -> bool {
        // quietly: it may stay so for long
        let still = |e: io::Error| e.kind() != io::ErrorKind::NotFound;
        if fs::read(&self.path).is_err_and(still) {
            return false;
        }
        self.look();
        if self.found == Found::New {
            // there was one
            self.found = Found::Damaged;
        }
        self.found != Found::Unreadable
    }

    /// The user gives it up: the next that is kept takes its place.
    pub fn give_up(&mut self) {
        if self.found == Found::Unreadable {
            self.found = Found::Damaged;
        }
    }

    /// All or nothing: the old choices stay when the new ones cannot be written.
    pub fn keep(&mut self, new: Choices) -> io::Result<()> {
        match self.found {
            Found::Unreadable => return Err(io::Error::other("settings unreadable")),
            Found::Damaged => aside::put(&self.path)?,
            Found::New | Found::Whole => {}
        }
        let part = self.part();
        let text = serde_json::to_vec_pretty(&new)?;
        spare::save(&self.path, text.len(), || {
            // 0600: there are passwords in it
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&part)?;
            file.write_all(&text)?;
            file.sync_all()?;
            fs::rename(&part, &self.path)
        })
        .inspect_err(|_| {
            // there may be a part of a password in it. Else it goes at the next start
            let _ = gone(&part);
        })?;
        self.now = new;
        self.found = Found::Whole;
        self.note();
        Ok(())
    }

    /// The user has deleted or changed a password: it does not stay in what was put aside.
    pub fn keep_and_clear(&mut self, new: Choices) -> io::Result<()> {
        // that keeping it puts one aside
        let clears = aside::has_any(&self.path) || self.found == Found::Damaged;
        self.keep(Choices { clears, ..new })?;
        self.clear();
        Ok(())
    }

    /// After the new file is safely there. What fails is tried again at the next start.
    fn clear(&mut self) {
        if !self.now.clears {
            return;
        }
        let cleared = self.settled().and_then(|()| aside::clear(&self.path));
        if let Err(e) = cleared {
            eprintln!("the old copies of the settings are not removed yet: {e}");
            return;
        }
        eprintln!("the old copies of the settings are removed");
        let done = Choices {
            clears: false,
            ..self.now.clone()
        };
        if let Err(e) = self.keep(done) {
            eprintln!("that they are removed is not saved yet: {e}");
        }
    }
}

fn gone(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
