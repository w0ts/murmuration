//! The user's favourites among the recordings: Home never deletes them by itself. And whether it may delete the oldest others
//! by itself, what it has deleted, and a deletion that was begun. All in one file on the goggles, `data/home/favourites`, not on
//! the card: another card, or a new list of the recordings, takes no mark away. It is on the storage before anything counts, so
//! that a power cut leaves the file before it or the new one. One that cannot be read says so, and then nothing is deleted.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use home_ui::tg;

use crate::clips::{Clip, Now};

const HEAD: &str = "favourites=1";
/// So many favourites, of all cards. None is ever left out to make room: it would be deleted then
const MOST: usize = 2000;
const ROOM: u64 = 256 * 1024;
/// A card's times are read in the goggles' time zone: another zone moves them all by less than this
const ZONES_S: i64 = 26 * 3600;
/// A file that was written to so shortly ago is still being recorded: it will be a longer one
const STILL_S: i64 = 10;

const BROKEN: &str = "Favourites unreadable. See Settings, Recordings";
const NOT_SAVED: &str = "Not saved: storage error";

/// A file as it was: another one with its name is not it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// Below the card's folder, as in `Clip`
    pub name: PathBuf,
    pub when: i64,
    pub bytes: i64,
}

impl Mark {
    fn of(clip: &Clip) -> Self {
        Self { name: clip.name.clone(), when: clip.when, bytes: clip.bytes }
    }

    /// The recorder begins again with the same names on another card
    fn is(&self, other: &Self) -> bool {
        self.name == other.name && self.bytes == other.bytes && (self.when - other.when).abs() <= ZONES_S
    }

    /// `None`: a name that a line cannot have
    fn line(&self) -> Option<String> {
        let name = self.name.to_str().filter(|n| !n.contains(['\n', '\r']))?;
        Some(format!("{}|{}|{name}", self.when, self.bytes))
    }

    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.splitn(3, '|');
        let (when, bytes, name) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?);
        (!name.is_empty()).then(|| Self { name: name.into(), when, bytes })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Kept {
    /// The oldest are deleted by themselves
    clears: bool,
    deleted: u32,
    /// The last time, seconds of the clock
    last: i64,
    /// These files go: written before the first of them does
    begun: Vec<Mark>,
    stars: Vec<Mark>,
}

impl Kept {
    fn text(&self) -> Option<String> {
        let clears = if self.clears { "on" } else { "off" };
        let mut lines = vec![HEAD.to_owned(), format!("clears={clears}"), format!("deleted={}", self.deleted), format!("last={}", self.last)];
        for (key, marks) in [("begun", &self.begun), ("star", &self.stars)] {
            for mark in marks {
                lines.push(format!("{key}={}", mark.line()?));
            }
        }
        // one that was cut short has none, or another number
        lines.push(format!("end={}\n", lines.len()));
        Some(lines.join("\n"))
    }

    /// `None`: one line that is not understood is enough. A star may be in it
    fn parse(text: &str) -> Option<Self> {
        let lines: Vec<&str> = text.strip_suffix('\n')?.split('\n').collect();
        let (end, lines) = lines.split_last()?;
        if lines.first() != Some(&HEAD) || end.strip_prefix("end=")?.parse() != Ok(lines.len()) {
            return None;
        }
        let mut kept = Self::default();
        for line in &lines[1..] {
            match line.split_once('=')? {
                ("clears", value) => kept.clears = ["off", "on"].iter().position(|v| *v == value)? == 1,
                ("deleted", n) => kept.deleted = n.parse().ok()?,
                ("last", at) => kept.last = at.parse().ok()?,
                ("begun", mark) => kept.begun.push(Mark::parse(mark)?),
                ("star", mark) => kept.stars.push(Mark::parse(mark)?),
                _ => return None,
            }
        }
        Some(kept)
    }
}

#[derive(Debug, Default)]
pub struct Favourites {
    file: PathBuf,
    /// `None`: there is a list, and it cannot be read
    kept: Option<Kept>,
}

fn read(file: &Path) -> Option<Kept> {
    match fs::metadata(file) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Some(Kept::default()),
        Ok(about) if about.len() <= ROOM => {}
        _ => return None,
    }
    Kept::parse(&fs::read_to_string(file).ok()?)
}

/// Whole and on the storage, or as it was
fn store(file: &Path, text: &str) -> io::Result<()> {
    let new = file.with_extension("new");
    tg::save(file, text.len(), || {
        let mut out = File::create(&new)?;
        out.write_all(text.as_bytes())?;
        out.sync_all()?;
        fs::rename(&new, file)
    })?;
    file.parent().map_or(Ok(()), |folder| File::open(folder)?.sync_all())
}

impl Favourites {
    pub fn load(file: PathBuf) -> Self {
        Self { kept: read(&file), file }
    }

    /// It counts only when it is kept
    fn change(&mut self, change: impl FnOnce(&mut Kept)) -> Result<(), &'static str> {
        let mut next = self.kept.clone().ok_or(BROKEN)?;
        change(&mut next);
        let text = next.text().filter(|t| t.len() as u64 <= ROOM).ok_or("Not possible: invalid name or list full")?;
        store(&self.file, &text).map_err(|_| NOT_SAVED)?;
        self.kept = Some(next);
        Ok(())
    }

    pub fn is_readable(&self) -> bool {
        self.kept.is_some()
    }

    pub fn has(&self, clip: &Clip) -> bool {
        self.keeps(&Mark::of(clip))
    }

    pub fn keeps(&self, file: &Mark) -> bool {
        self.kept.as_ref().is_some_and(|k| k.stars.iter().any(|m| m.is(file)))
    }

    pub fn count(&self) -> usize {
        self.kept.as_ref().map_or(0, |k| k.stars.len())
    }

    /// Whether it is one now, or why nothing has changed
    pub fn turn(&mut self, card: &Path, clip: &Clip, now: i64) -> Result<bool, &'static str> {
        if self.has(clip) {
            return self.forget(clip).map(|()| false);
        }
        if (0..STILL_S).contains(&(now - clip.when)) || clip.now(card) != Now::There(clip.clone()) {
            return Err("Recording in progress");
        }
        if self.count() >= MOST {
            return Err("Favourites list full");
        }
        self.change(|k| k.stars.push(Mark::of(clip))).map(|()| true)
    }

    /// Also after it was deleted by hand
    pub fn forget(&mut self, clip: &Clip) -> Result<(), &'static str> {
        if !self.has(clip) {
            return Ok(());
        }
        let gone = Mark::of(clip);
        self.change(|k| k.stars.retain(|m| !m.is(&gone)))
    }

    /// The recording has another name now
    pub fn is_named(&mut self, was: &Clip, name: &Path) -> Result<(), &'static str> {
        if !self.has(was) {
            return Ok(());
        }
        let was = Mark::of(was);
        self.change(|k| k.stars.iter_mut().filter(|m| m.is(&was)).for_each(|m| m.name = name.into()))
    }

    // ---- deleting the oldest ----

    pub fn clears(&self) -> bool {
        self.kept.as_ref().is_some_and(|k| k.clears)
    }

    /// In place of a list that cannot be read a new one begins, and that is all: it takes a second press to switch it on.
    /// Off: also what a power cut has left half done does not go any more
    pub fn set_clears(&mut self, on: bool) -> Result<(), &'static str> {
        if self.kept.is_none() {
            // for who wants to look at it on a computer
            fs::rename(&self.file, self.file.with_extension("broken")).map_err(|_| NOT_SAVED)?;
            self.kept = Some(Kept::default());
            return self.change(|_| {});
        }
        self.change(|k| {
            k.clears = on;
            k.begun.clear();
        })
    }

    /// How many, and when last
    pub fn deleted(&self) -> (u32, i64) {
        self.kept.as_ref().map_or((0, 0), |k| (k.deleted, k.last))
    }

    pub fn begun(&self) -> &[Mark] {
        self.kept.as_ref().map_or(&[], |k| &k.begun)
    }

    pub fn begin(&mut self, files: Vec<Mark>) -> Result<(), &'static str> {
        self.change(|k| k.begun = files)
    }

    /// `at`: when it went; `None`: it was not there any more, or is a favourite by now
    pub fn ended(&mut self, at: Option<i64>) -> Result<(), &'static str> {
        self.change(|k| {
            k.begun.clear();
            if let Some(at) = at {
                (k.deleted, k.last) = (k.deleted.saturating_add(1), at);
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stays_one_under_another_name() {
        let root = Folder::new("favourites-named");
        root.put("DCIM/100MEDIA/DJI_0001.MOV", "x", 1_800_000_000);
        let was = Clip { name: "100MEDIA/DJI_0001.MOV".into(), when: 1_800_000_000, bytes: 1, parts: 0 };
        let other = Clip { name: "100MEDIA/DJI_0002.MOV".into(), ..was.clone() };
        let mut f = Favourites::load(root.path("favourites"));
        f.turn(&root.path("DCIM"), &was, 1_800_001_000).unwrap();
        let name = Path::new("100MEDIA/2027-01-15 09-00 Whoop.MOV");
        f.is_named(&other, Path::new("100MEDIA/x.MOV")).unwrap();
        f.is_named(&was, name).unwrap();
        let f = Favourites::load(root.path("favourites"));
        assert!(f.has(&Clip { name: name.into(), ..was.clone() }) && !f.has(&was) && f.count() == 1);
    }
    use crate::testing::Folder;

    fn clip(name: &str, when: i64, bytes: i64) -> Clip {
        Clip { name: name.into(), when, bytes, parts: 0 }
    }

    #[test]
    fn a_mark_stays_with_its_recording() {
        let root = Folder::new("stars");
        root.put("DCIM/100MEDIA/DJI_0001.MOV", "123", 5000);
        let (card, file) = (root.path("DCIM"), root.path("favourites"));
        let one = clip("100MEDIA/DJI_0001.MOV", 5000, 3);
        let mut f = Favourites::load(file.clone());
        assert_eq!(f.turn(&card, &one, 5003), Err("Recording in progress"));
        assert_eq!(f.turn(&card, &clip("100MEDIA/DJI_0001.MOV", 5000, 2), 9000), Err("Recording in progress"));
        assert_eq!(f.turn(&card, &one, 9000), Ok(true));
        let mut f = Favourites::load(file.clone());
        // another time zone; the same number again
        assert!(f.has(&one) && f.has(&Clip { when: 5000 + 7200, ..one.clone() }));
        assert!(!f.has(&Clip { bytes: 4, ..one.clone() }) && !f.has(&Clip { when: 900_000, ..one.clone() }));
        assert_eq!((f.turn(&card, &one, 9000), f.count(), Favourites::load(file).count()), (Ok(false), 0, 0));
    }

    #[test]
    fn a_list_that_is_not_whole_is_none() {
        let root = Folder::new("broken");
        let file = root.path("favourites");
        let mut f = Favourites::load(file.clone());
        f.set_clears(true).unwrap();
        f.change(|k| k.stars.push(Mark { name: "a|b=c.MOV".into(), when: 1, bytes: 2 })).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(Kept::parse(&text), f.kept);
        for n in 0..text.len() {
            fs::write(&file, &text[..n]).unwrap();
            let mut f = Favourites::load(file.clone());
            assert!(!f.is_readable() && !f.clears(), "{n}");
            assert_eq!(f.turn(&root.path("DCIM"), &clip("x", 1, 1), 9000), Err("Recording in progress"));
            assert_eq!(f.begin(vec![]), Err(BROKEN));
        }
        for odd in [text.replace("star=1", "star=x"), text.replace("clears=on", "clears=yes"), text.replace("deleted", "delayed")] {
            assert_eq!(Kept::parse(&odd), None);
        }
        let mut f = Favourites::load(file.clone());
        assert!(f.set_clears(true).is_ok() && !f.clears() && f.set_clears(true).is_ok() && f.clears());
        assert!(file.with_extension("broken").exists());
    }

    #[test]
    fn what_is_not_kept_does_not_count() {
        let mut f = Favourites::load(PathBuf::from("/nowhere/at/all"));
        assert_eq!((f.set_clears(true), f.clears()), (Err(NOT_SAVED), false));
    }
}
