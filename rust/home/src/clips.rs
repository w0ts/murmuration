//! The recordings on the card, newest first. The goggles' recorder writes them (DCIM, DJI_nnnn.MOV), whichever receiver
//! runs. HDZero's lossless ones, and the videos made of them, are in a folder next to it.

use std::borrow::Cow;
use std::ffi::OsStr;
use std::fs::{self, Metadata};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::cells;
use crate::movie::{self, Movie, State};

/// A file that was written to so shortly ago is still being recorded
const STILL_S: i64 = 10;
/// So many are listed
pub const MOST: usize = 200;
/// The longest name Home keeps, in bytes: longer than any that Home gives (naming.rs)
pub const NAME: usize = 255;
pub const BESIDE: &str = "OpenOFDM";

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Clip {
    /// Below the card's folder, "100MEDIA/DJI_0001.MOV", or next to it, "OpenOFDM/OFDM_0006.cells". As the card has it, which
    /// need not be UTF-8
    pub name: PathBuf,
    pub when: i64,
    pub bytes: i64,
    /// Of a lossless recording: how many files it has; `name` is the first one's. 0: a video
    pub parts: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Clips {
    pub list: Vec<Clip>,
    /// Also those that are not listed
    pub total: usize,
}

/// A recording as the card has it at this moment
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Now {
    There(Clip),
    Gone,
    /// Something else has its name
    NoFile,
}

/// The folder, the folders in it, and HDZero's next to it. No card: none
pub fn all(card: &Path) -> Vec<Clip> {
    let mut all = Vec::new();
    look(card, card, Path::new(""), &mut all);
    if let Some(next) = card.parent() {
        look(card, &next.join(BESIDE), Path::new(BESIDE), &mut all);
    }
    all.sort_by(|a, b| (b.when, b.name.as_os_str()).cmp(&(a.when, a.name.as_os_str())));
    all
}

/// The newest of them
pub fn load(card: &Path) -> Clips {
    let mut all = all(card);
    let total = all.len();
    all.truncate(MOST);
    Clips { list: all, total }
}

fn is_video(name: &Path) -> bool {
    name.extension().is_some_and(|end| end.eq_ignore_ascii_case("mov") || end.eq_ignore_ascii_case("mp4"))
}

/// What cannot be read is not there: a card may be pulled at any moment
fn look(card: &Path, folder: &Path, below: &Path, all: &mut Vec<Clip>) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let file = entry.file_name();
        if file.as_bytes().starts_with(b".") {
            continue;
        }
        let Ok(about) = entry.metadata() else { continue };
        if about.is_dir() && below.as_os_str().is_empty() {
            look(card, &entry.path(), Path::new(&file), all);
        } else if about.is_file() && about.len() > 0 {
            all.extend(clip(card, below, &file, &about));
        }
    }
}

fn clip(card: &Path, below: &Path, file: &OsStr, about: &Metadata) -> Option<Clip> {
    let name = below.join(file);
    if name.as_os_str().len() > NAME {
        return None;
    }
    let clip = Clip { name, when: about.mtime(), bytes: about.len() as i64, parts: 0 };
    match file.to_str().and_then(cells::part).filter(|_| below == Path::new(BESIDE)) {
        // its other files come with it
        Some(1) => match (Clip { parts: 1, ..clip }).now(card) {
            Now::There(whole) => Some(whole),
            _ => None,
        },
        Some(_) => None,
        None => is_video(&clip.name).then_some(clip),
    }
}

/// `when`: the last time that something was written to it
pub fn is_recorded(when: i64) -> bool {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    (0..STILL_S).contains(&(now - when))
}

impl Clip {
    /// Next to the card's folder, not in it
    pub fn is_beside(&self) -> bool {
        self.name.parent() == Some(Path::new(BESIDE))
    }

    /// What its files say of it
    pub fn movie(&self, card: &Path) -> Movie {
        let first = self.file(card, 1);
        let movie = if self.parts > 0 { cells::read(&first, &self.file(card, self.parts)) } else { movie::read(&first) };
        match self.now(card) {
            Now::There(on) if movie.state == State::Broken && is_recorded(on.when) => Movie { state: State::Recording, ..movie },
            _ => movie,
        }
    }

    /// The path of one of its files, 1 the first
    pub fn file(&self, card: &Path, part: usize) -> PathBuf {
        let base = card.parent().filter(|_| self.is_beside()).unwrap_or(card);
        let first = base.join(&self.name);
        match (first.file_stem(), first.extension()) {
            (Some(name), Some(end)) if part > 1 => {
                let mut name = name.to_owned();
                name.push(format!("_{part}."));
                name.push(end);
                first.with_file_name(name)
            }
            _ => first,
        }
    }

    pub fn now(&self, card: &Path) -> Now {
        let most = if self.parts > 0 { cells::PARTS } else { 1 };
        let mut files = Vec::new();
        for part in 1..=most {
            match fs::symlink_metadata(self.file(card, part)) {
                Ok(about) if about.is_file() => files.push(about),
                Ok(_) if part == 1 => return Now::NoFile,
                _ => break,
            }
        }
        let Some(when) = files.iter().map(Metadata::mtime).max() else { return Now::Gone };
        let bytes = files.iter().map(|f| f.len() as i64).sum();
        Now::There(Clip { name: self.name.clone(), when, bytes, parts: if self.parts > 0 { files.len() } else { 0 } })
    }

    /// "DJI_0001", with "?" for what is no letter
    pub fn title(&self) -> Cow<'_, str> {
        match self.name.file_stem().unwrap_or_default().to_string_lossy() {
            Cow::Owned(mended) => mended.replace(char::REPLACEMENT_CHARACTER, "?").into(),
            whole => whole,
        }
    }

    /// "27 Dec 14:32, 310 MB"
    pub fn about(&self) -> String {
        let when = tg_sys::local_time(self.when).map_or(String::new(), |t| {
            let month = usize::try_from(t.month - 1).ok().and_then(|m| MONTHS.get(m)).unwrap_or(&"");
            format!("{} {month} {:02}:{:02}", t.day, t.hour, t.minute)
        });
        format!("{when}, {}", self.size())
    }

    /// "310 MB"
    pub fn size(&self) -> String {
        format!("{} MB", (self.bytes / 1_000_000).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn where_its_files_are() {
        let clip = |name: &str| Clip { name: name.into(), ..Clip::default() };
        let of = |name, part| clip(name).file(Path::new("/card/DCIM"), part);
        assert_eq!(of("100MEDIA/A.MOV", 1), Path::new("/card/DCIM/100MEDIA/A.MOV"));
        assert_eq!(of("OpenOFDM/OFDM_1.cells", 3), Path::new("/card/OpenOFDM/OFDM_1_3.cells"));
        assert!(!clip("OpenOFDM").is_beside() && !clip("OpenOFDM2/x").is_beside());
    }

    #[test]
    fn what_is_said_about_it() {
        // the middle of a month: the same month in every time zone
        let clip = |bytes| Clip { when: 1_000_000, bytes, ..Clip::default() };
        let about = clip(310_500_000).about();
        assert!(about.contains(" Jan ") && about.ends_with(", 310 MB"), "{about}");
        assert_eq!(clip(1).size(), "1 MB");
    }

    /// A Mac's disk refuses such a name, so no file here has it
    #[test]
    fn a_name_that_is_no_text() {
        let file = OsStr::from_bytes(b"caf\xe9 \xff.MOV");
        let root = Folder::new("odd");
        root.put("x", "12", 5);
        let about = fs::metadata(root.path("x")).unwrap();
        let clip = clip(Path::new("/card/DCIM"), Path::new("100MEDIA"), file, &about).unwrap();
        assert_eq!(clip.title(), "caf? ?");
        assert_eq!(clip.file(Path::new("/card/DCIM"), 1), Path::new("/card/DCIM/100MEDIA").join(file));
    }

    #[test]
    fn a_card() {
        let root = Folder::new("clips");
        for (name, when) in [
            ("DCIM/B.MOV", 5),
            ("DCIM/100MEDIA/A.mp4", 9),
            ("DCIM/100MEDIA/A.WAV", 9),
            ("DCIM/100MEDIA/A.SRT", 9),
            ("DCIM/._A.MOV", 9),
            ("DCIM/100MEDIA/deeper/C.MOV", 9),
        ] {
            root.put(name, "12", when);
        }
        for (name, when) in [("OFDM_1.cells", 6), ("OFDM_1_2.cells", 7), ("OFDM_1_4.cells", 8), ("OFDM_2.cells.new", 9)] {
            root.put(&format!("OpenOFDM/{name}"), "123", when);
        }
        root.put("OpenOFDM/OFDM_1.mp4", "12345", 8); // made of the lossless one
        root.put("DCIM/empty.MOV", "", 9);
        let card = root.path("DCIM");
        let seen = load(&card);
        let short: Vec<_> = seen.list.iter().map(|c| (c.name.to_str().unwrap(), c.when, c.bytes, c.parts)).collect();
        assert_eq!(short, [("100MEDIA/A.mp4", 9, 2, 0), ("OpenOFDM/OFDM_1.mp4", 8, 5, 0), ("OpenOFDM/OFDM_1.cells", 7, 6, 2), ("B.MOV", 5, 2, 0)]);
        let (video, lossless) = (&seen.list[1], &seen.list[2]);
        assert!(video.is_beside() && lossless.is_beside());
        assert_eq!((&*lossless.title(), lossless.now(&card)), ("OFDM_1", Now::There(lossless.clone())));
        fs::remove_file(root.path("OpenOFDM/OFDM_1_2.cells")).unwrap();
        let Now::There(shorter) = lossless.now(&card) else { panic!("its first file is still there") };
        assert_eq!((shorter.parts, shorter.bytes), (1, 3));
        fs::remove_file(root.path("OpenOFDM/OFDM_1.cells")).unwrap();
        assert_eq!((lossless.now(&card), video.now(&card)), (Now::Gone, Now::There(video.clone())));
        fs::create_dir(root.path("OpenOFDM/OFDM_1.cells")).unwrap();
        assert_eq!(lossless.now(&card), Now::NoFile);
        assert_eq!(load(&root.path("nowhere/at/all")).total, 0);
    }

    #[test]
    fn a_long_list_keeps_the_newest() {
        let root = Folder::new("many");
        for i in 0..MOST + 3 {
            root.put(&format!("{i:03}.MOV"), "x", 1000 + i as i64);
        }
        let seen = load(&root.path(""));
        assert_eq!((seen.list.len(), seen.total, seen.list[0].title()), (MOST, MOST + 3, format!("{:03}", MOST + 2).into()));
    }
}
