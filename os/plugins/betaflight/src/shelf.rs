//! The backups on the SD card, in a folder of their own. A file under its good name is whole: it was written beside it, read
//! back from the card and compared first.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use tg_sys::card::{Is, Slot, CARD};

use crate::backup::{self, About, Backup};

const FOLDER: &str = "Betaflight";
const END: &str = ".txt";
const DUMP: &str = "_dump.txt";
const PART: &str = ".part";
/// A card that was just put in is still checked.
const COMES: Duration = Duration::from_secs(2);
const LOOK_AGAIN: Duration = Duration::from_millis(100);
/// More than both files: folders and names need room too.
const ROOM: u64 = 512 << 10;
/// A dump has 40 KB.
const LONGEST: u64 = 1 << 20;
const HEAD: u64 = 512;
/// The page shows a few at a time, the newest first.
const MOST: usize = 200;

/// One that is there, for the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub file: String,
    pub about: About,
}

pub struct Shelf {
    root: PathBuf,
    folder: PathBuf,
    /// The card's file system: without the card the same folder is in the goggles' own storage.
    device: u64,
}

/// What the card itself says is wrong with it.
fn card(root: &Path) -> Result<(), String> {
    let mut slot = Slot::new(|path| root.join(path.trim_start_matches('/')));
    let start = Instant::now();
    loop {
        let now = start.elapsed().as_millis() as i64 + 1;
        let state = slot.look(now);
        match state.is {
            Is::Ready => return state.cannot_write().map_or(Ok(()), |why| Err(why.into())),
            Is::Looks if start.elapsed() < COMES => sleep(LOOK_AGAIN),
            _ => return Err(state.why()),
        }
    }
}

fn synced(folder: &Path) -> io::Result<()> {
    match File::open(folder)?.sync_all() {
        // not every kind of card can do this for a folder
        Err(e) if matches!(e.kind(), ErrorKind::InvalidInput | ErrorKind::Unsupported) => Ok(()),
        done => done,
    }
}

fn read(path: &Path, most: u64) -> io::Result<String> {
    let mut bytes = vec![];
    File::open(path)?.take(most).read_to_end(&mut bytes)?;
    // a head may end in the middle of a letter
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(any(target_os = "android", target_os = "linux"))]
fn forget(file: &File) {
    use rustix::fs::{fadvise, Advice};
    if let Err(e) = fadvise(file, 0, None, Advice::DontNeed) {
        eprintln!("the copy in memory stays: {e}");
    }
}

/// Only the tests run elsewhere.
#[cfg(not(any(target_os = "android", target_os = "linux")))]
fn forget(_: &File) {}

/// Written, and read back from the card itself.
fn write(path: &Path, text: &str) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    // else the memory answers, not the card
    forget(&file);
    drop(file);
    if read(path, LONGEST)? != text {
        return Err(io::Error::other("not the same when read back"));
    }
    Ok(())
}

/// Its name is not told: it goes into the log, and a craft's name can be a person's.
fn remove(path: &Path) {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => eprintln!("a file on the card stays: {e}"),
        _ => {}
    }
}

fn with(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    name.into()
}

impl Shelf {
    pub fn open(root: &Path) -> Result<Self, String> {
        card(root)?;
        let card = root.join(CARD.trim_start_matches('/'));
        let device = fs::metadata(&card)
            .map_err(|e| format!("SD card error: {e}"))?
            .dev();
        let folder = card.join(FOLDER);
        Ok(Shelf {
            root: root.into(),
            folder,
            device,
        })
    }

    /// Room and folder, before the flight controller is asked for anything.
    pub fn prepare(&self) -> Result<(), String> {
        fs::create_dir_all(&self.folder).map_err(|e| self.told(&e))?;
        self.is_card()?;
        // from a card that was pulled out before
        for old in self.names().unwrap_or_default() {
            if old.ends_with(&format!("{END}{PART}")) {
                remove(&self.folder.join(old));
            }
        }
        match tg_sys::left(&self.folder) {
            Ok(left) if left < ROOM => Err("SD card full".into()),
            Ok(_) => Ok(()),
            Err(e) => Err(self.told(&e)),
        }
    }

    fn is_card(&self) -> Result<(), String> {
        card(&self.root)?;
        match fs::metadata(&self.folder) {
            Ok(m) if m.dev() == self.device => Ok(()),
            _ => Err("SD card removed".into()),
        }
    }

    fn told(&self, error: &io::Error) -> String {
        if matches!(
            error.kind(),
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded
        ) {
            return "SD card full".into();
        }
        eprintln!("{}: {error}", self.folder.display());
        self.is_card().err().unwrap_or("SD card write error".into())
    }

    fn names(&self) -> io::Result<Vec<String>> {
        let all = fs::read_dir(&self.folder)?;
        Ok(all
            .flatten()
            .filter_map(|f| f.file_name().into_string().ok())
            .collect())
    }

    /// Both lists. The one that goes back takes its good name last. Its name.
    pub fn save(&self, about: &About, diff: &str, dump: &str) -> Result<String, String> {
        self.is_card()?;
        let stem = self.free_name(&about.file_name());
        let one = self.folder.join(format!("{stem}{END}"));
        let all = self.folder.join(format!("{stem}{DUMP}"));
        let (one_part, all_part) = (with(&one, PART), with(&all, PART));
        let write = || {
            write(&all_part, &backup::file(about, dump))?;
            write(&one_part, &backup::file(about, diff))?;
            fs::rename(&all_part, &all)?;
            fs::rename(&one_part, &one)?;
            synced(&self.folder)
        };
        let done = write()
            .map_err(|e| self.told(&e))
            .and_then(|()| self.is_card());
        if let Err(why) = done {
            [&one, &all, &one_part, &all_part]
                .into_iter()
                .for_each(|f| remove(f));
            return Err(why);
        }
        Ok(format!("{stem}{END}"))
    }

    /// Two in one minute: none goes.
    fn free_name(&self, stem: &str) -> String {
        let is_free = |s: &String| {
            let is_there = |end| self.folder.join(format!("{s}{end}")).exists();
            !is_there(END) && !is_there(DUMP)
        };
        let more = (2..).map(|n| format!("{stem}-{n}"));
        let mut all = std::iter::once(stem.to_string()).chain(more);
        all.find(is_free).unwrap_or_default()
    }

    /// The newest first. Files that are none of ours are left out.
    pub fn list(&self) -> Result<Vec<Entry>, String> {
        let names = match self.names() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
            names => names.map_err(|e| self.told(&e))?,
        };
        let is_ours = |n: &String| n.ends_with(END) && !n.ends_with(DUMP) && !n.starts_with('.');
        let entry = |file: String| {
            let head = read(&self.folder.join(&file), HEAD).ok()?;
            Some(Entry {
                about: About::read(&head)?,
                file,
            })
        };
        let mut all: Vec<Entry> = names
            .into_iter()
            .filter(is_ours)
            .filter_map(entry)
            .collect();
        // of two in one minute the later one has a longer name
        let when = |e: &Entry| (e.about.date.clone(), e.file.len(), e.file.clone());
        all.sort_by_key(|e| std::cmp::Reverse(when(e)));
        all.truncate(MOST);
        Ok(all)
    }

    pub fn load(&self, file: &str) -> Result<Backup, String> {
        if file.contains('/') {
            return Err("Backup not found".into());
        }
        match read(&self.folder.join(file), LONGEST) {
            Ok(text) => backup::read(&text),
            Err(e) if e.kind() == ErrorKind::NotFound => Err("Backup not found".into()),
            Err(_) => Err(card(&self.root)
                .err()
                .unwrap_or("SD card read error".into())),
        }
    }
}

#[cfg(test)]
#[path = "shelf_tests.rs"]
mod tests;
