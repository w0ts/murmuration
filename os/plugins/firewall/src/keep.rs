//! The two files that stay: the rules, and the list of places.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use tg_sys::{aside, spare};

use crate::rules::{self, Lost, Rule};

const RULES: &str = "rules.txt";
const PLACES: &str = "places.txt";
/// Both lists have an end, so a longer file is not ours.
const LONGEST: u64 = 256 * 1024;

pub struct Keep(PathBuf);

pub enum Rules {
    /// With what was lost of them before, until the user has changed one.
    Whole(Vec<Rule>, Lost),
    /// Something is lost. These are left that block.
    Damaged(Vec<Rule>, Lost),
    /// They are there, and the storage does not give them: nothing is written over them.
    Unreadable(io::Error),
}

impl Keep {
    pub fn open(folder: &Path) -> io::Result<Self> {
        let made = fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder);
        made.map(|()| Keep(folder.into()))
    }
    pub fn rules(&self) -> Rules {
        let file = self.0.join(RULES);
        match self.read(RULES) {
            Err(e) => Rules::Unreadable(e),
            Ok(text) => {
                let (all, bad) = rules::read(&text);
                // one that is gone, but for a damaged one, or a link that leads to nothing
                let is_none = fs::metadata(&file).is_err();
                let is_lost = is_none && (aside::has(&file) || aside::is_there(&file));
                // versions up to 27 leave an empty one when the last rule is taken away, whole and synced
                let is_whole = text.is_empty() || text.ends_with('\n') && bad == 0;
                if !is_lost && (is_none || is_whole) {
                    Rules::Whole(all, Lost::noted(&text))
                } else {
                    let blocks = all.into_iter().filter(|r| !r.allow).collect();
                    Rules::Damaged(blocks, Lost::of(&text))
                }
            }
        }
    }
    pub fn places(&self) -> io::Result<String> {
        self.read(PLACES)
    }
    pub fn keep_rules(&self, text: &str) -> io::Result<()> {
        match self.rules() {
            Rules::Unreadable(e) => return Err(e),
            Rules::Damaged(..) => aside::put(&self.0.join(RULES))?,
            Rules::Whole(..) => {}
        }
        self.write(RULES, text)
    }
    pub fn keep_places(&self, text: &str) -> io::Result<()> {
        // not over one that only cannot be read
        self.read(PLACES)?;
        self.write(PLACES, text)
    }

    fn read(&self, file: &str) -> io::Result<String> {
        let mut text = vec![];
        match fs::File::open(self.0.join(file)) {
            Ok(from) => from.take(LONGEST).read_to_end(&mut text)?,
            Err(e) if e.kind() == ErrorKind::NotFound => 0,
            Err(e) => return Err(e),
        };
        Ok(String::from_utf8_lossy(&text).into_owned())
    }

    /// Whole or not at all, and for nobody else to read.
    fn write(&self, file: &str, text: &str) -> io::Result<()> {
        let part = self.0.join(file).with_extension("new");
        let whole = self.0.join(file);
        spare::save(&whole, text.len(), || {
            let mut options = OpenOptions::new();
            let mut to = options
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&part)?;
            to.write_all(text.as_bytes())?;
            to.sync_all()?;
            fs::rename(&part, &whole)
        })
    }
}
