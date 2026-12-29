//! The two files that stay: the rules, and the list of places.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use tg_sys::spare;

const RULES: &str = "rules.txt";
const PLACES: &str = "places.txt";
/// Both lists have an end, so a longer file is not ours.
const LONGEST: u64 = 256 * 1024;

pub struct Keep(PathBuf);

impl Keep {
    pub fn open(folder: &Path) -> io::Result<Self> {
        let made = fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder);
        made.map(|()| Keep(folder.into()))
    }
    pub fn rules(&self) -> io::Result<String> {
        self.read(RULES)
    }
    pub fn places(&self) -> io::Result<String> {
        self.read(PLACES)
    }
    pub fn keep_rules(&self, text: &str) -> io::Result<()> {
        self.write(RULES, text)
    }
    pub fn keep_places(&self, text: &str) -> io::Result<()> {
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
