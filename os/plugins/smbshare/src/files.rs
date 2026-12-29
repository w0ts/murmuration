//! From a name that a client sent to a file on the card. A name counts only when the card lists it, so there is no second way
//! to a file: no `..`, no link, no hidden folder under the short name that FAT gives it. Only for reading.

use std::ffi::OsStr;
use std::fs::File;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use plugin_airdrop::path::{open_file, open_folder, part_ok, FOLDER, LEVELS};
use rustix::fs::{openat, statat, AtFlags, Dir, FileType, Mode, OFlags, Stat};
use sha2::{Digest, Sha256};

use crate::status::{Status, BAD_NAME, CARD, CLOSED, NOT_FOUND, NO_FOLDER};

/// More are not shown, so that a folder's names always fit into the memory.
const NAMES_MAX: usize = 4000;
/// A client asks for one file after the other: the names are not read anew each time.
const KEPT_FOR: Duration = Duration::from_secs(1);
const KEPT_MAX: usize = 4;
const HIDDEN_MAX: usize = 64;
const NAME_MAX: usize = 255;
/// 1601, where Windows begins to count, to 1970, in its steps of 100 ns.
pub const TO_1970: i128 = 116_444_736_000_000_000;

/// The names in a folder, as the card has them.
pub type Names = Arc<[Box<str>]>;
/// From the shared folder to a file or a folder, as the card has the names. The shared folder itself: nothing.
pub type Path = Vec<Box<str>>;

#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub is_folder: bool,
    pub size: u64,
    pub on_card: u64,
    /// As Windows counts it.
    pub changed: u64,
    /// The same as long as the name is. The numbers that FAT has change.
    pub id: u64,
}

pub struct Files {
    folder: PathBuf,
    kept: Vec<(Path, Instant, Names)>,
    /// Files with a hidden name that a client made. Only these can be opened again, to give them another name.
    hidden: Vec<Path>,
}

impl Files {
    pub fn new(folder: PathBuf) -> Self {
        Files {
            folder,
            kept: vec![],
            hidden: vec![],
        }
    }

    /// The shared folder. An error: the card is gone.
    pub fn root(&self) -> Result<OwnedFd, Status> {
        open_folder(&self.folder).ok_or(CARD)
    }

    /// `sent`: with `\` between its parts.
    pub fn find(&mut self, sent: &str) -> Result<(Path, Meta), Status> {
        let mut path = Path::new();
        let mut at = self.root()?;
        let mut meta = meta(&stat_of(&at)?, &path).ok_or(CARD)?;
        if sent.is_empty() {
            return Ok((path, meta));
        }
        let parts: Vec<&str> = sent.split('\\').collect();
        if parts.iter().any(|p| matches!(*p, "" | "." | "..")) {
            return Err(BAD_NAME);
        }
        let last = parts.len() - 1;
        for (i, part) in parts.into_iter().enumerate() {
            let missing = if i == last { NOT_FOUND } else { NO_FOLDER };
            let is_known = i == last && self.knows(&path, part);
            if i > LEVELS || !(is_known || part_ok(part.as_bytes())) {
                return Err(missing);
            }
            let names = self.names(&path, &at)?;
            let name = named(&names, part).ok_or(missing)?;
            path.push(name.into());
            meta = below(&at, name, &path).ok_or(missing)?;
            if i < last {
                at = go_into(&at, name).ok_or(NO_FOLDER)?;
            }
        }
        Ok((path, meta))
    }

    /// `known`: how it was when the client opened it. Another one in its place is not the same file.
    pub fn open(&self, path: &Path, known: &Meta) -> Result<File, Status> {
        let (name, parent) = path.split_last().ok_or(NOT_FOUND)?;
        let file = if self.knows(parent, name) {
            open_hidden(&self.go(&parent.to_vec())?, name)
        } else {
            open_file(&self.root()?, path.join("/").as_bytes())
        };
        let file = file.ok_or(NOT_FOUND)?;
        let now = rustix::fs::fstat(&file).ok().and_then(|s| meta(&s, path));
        now.filter(|m| (m.size, m.changed) == (known.size, known.changed))
            .map(|_| file)
            .ok_or(CLOSED)
    }

    /// The folder, and the names in it. New ones, also when some are kept.
    pub fn list(&mut self, path: &Path) -> Result<Names, Status> {
        self.kept.retain(|(kept, ..)| kept != path);
        let at = self.go(path)?;
        self.names(path, &at)
    }

    /// Where a new one would be: its folder has to be there.
    pub fn place(&mut self, sent: &str) -> Result<Path, Status> {
        let (parent, name) = sent.rsplit_once('\\').unwrap_or(("", sent));
        let (mut path, meta) = self.find(parent).map_err(|e| match e {
            NOT_FOUND => NO_FOLDER,
            e => e,
        })?;
        // one that is deeper would not be shown
        if !meta.is_folder || path.len() > LEVELS {
            return Err(NO_FOLDER);
        }
        path.push(name.into());
        Ok(path)
    }

    /// A client made this file, with a hidden name.
    pub fn know(&mut self, path: Path) {
        self.hidden.retain(|p| *p != path);
        if self.hidden.len() >= HIDDEN_MAX {
            self.hidden.remove(0);
        }
        self.hidden.push(path);
        self.forget();
    }

    fn knows(&self, parent: &[Box<str>], name: &str) -> bool {
        let is_it = |p: &Path| {
            let last = p.split_last();
            last.is_some_and(|(n, folder)| folder == parent && is_same_name(n, name))
        };
        self.hidden.iter().any(is_it)
    }

    /// Something changed.
    pub fn forget(&mut self) {
        self.kept.clear();
    }

    pub fn go(&self, path: &Path) -> Result<OwnedFd, Status> {
        let mut at = self.root()?;
        for name in path {
            at = go_into(&at, name).ok_or(NOT_FOUND)?;
        }
        Ok(at)
    }

    fn names(&mut self, path: &Path, at: &OwnedFd) -> Result<Names, Status> {
        self.kept.retain(|(_, read, _)| read.elapsed() < KEPT_FOR);
        if let Some((.., names)) = self.kept.iter().find(|(kept, ..)| kept == path) {
            return Ok(names.clone());
        }
        let mut names = read(at).map_err(|_| CARD)?;
        let known = self.hidden.iter().filter_map(|p| p.split_last());
        let here = known.filter(|(_, folder)| folder == path);
        names.extend(
            here.filter(|(n, _)| is_there(at, n))
                .map(|(n, _)| n.clone()),
        );
        names.sort_unstable();
        let names: Names = names.into();
        if self.kept.len() >= KEPT_MAX {
            self.kept.remove(0);
        }
        self.kept
            .push((path.clone(), Instant::now(), names.clone()));
        Ok(names)
    }
}

fn is_there(at: &OwnedFd, name: &str) -> bool {
    let name = OsStr::from_bytes(name.as_bytes());
    statat(at, name, AtFlags::SYMLINK_NOFOLLOW).is_ok()
}

/// `open_file` refuses such a name. A regular file, and no link.
fn open_hidden(folder: &OwnedFd, name: &str) -> Option<File> {
    let how = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let name = OsStr::from_bytes(name.as_bytes());
    let file = File::from(openat(folder, name, how, Mode::empty()).ok()?);
    file.metadata().is_ok_and(|m| m.is_file()).then_some(file)
}

/// What can be shown: no hidden ones, and none that is not text.
fn read(at: &OwnedFd) -> rustix::io::Result<Vec<Box<str>>> {
    let mut names = vec![];
    for item in Dir::read_from(at)? {
        let item = item?;
        let name = item.file_name().to_bytes();
        let is_shown = part_ok(name)
            && matches!(
                item.file_type(),
                FileType::RegularFile | FileType::Directory | FileType::Unknown
            );
        if let Some(name) = std::str::from_utf8(name).ok().filter(|_| is_shown) {
            names.push(name.into());
        }
        if names.len() == NAMES_MAX {
            break;
        }
    }
    names.sort_unstable();
    Ok(names)
}

/// As it is written, or else in other letter case, as Windows does it.
fn named<'a>(names: &'a [Box<str>], wanted: &str) -> Option<&'a str> {
    let exact = names.binary_search_by(|n| (**n).cmp(wanted)).ok();
    let small = |text: &str| {
        text.chars()
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let found = exact.or_else(|| {
        let wanted = small(wanted);
        names.iter().position(|n| small(n) == wanted)
    })?;
    names.get(found).map(|n| &**n)
}

fn go_into(at: &OwnedFd, name: &str) -> Option<OwnedFd> {
    openat(
        at.as_fd(),
        OsStr::from_bytes(name.as_bytes()),
        FOLDER,
        Mode::empty(),
    )
    .ok()
}

fn stat_of(folder: &OwnedFd) -> Result<Stat, Status> {
    rustix::fs::fstat(folder).map_err(|_| CARD)
}

/// `path`: with the name. `None`: gone, a link, or no file.
pub fn below(at: &OwnedFd, name: &str, path: &[Box<str>]) -> Option<Meta> {
    let stat = statat(
        at,
        OsStr::from_bytes(name.as_bytes()),
        AtFlags::SYMLINK_NOFOLLOW,
    )
    .ok()?;
    meta(&stat, path)
}

fn meta(stat: &Stat, path: &[Box<str>]) -> Option<Meta> {
    let is_folder = match FileType::from_raw_mode(stat.st_mode) {
        FileType::RegularFile => false,
        FileType::Directory => true,
        _ => return None,
    };
    let size = |n: i64| {
        if is_folder {
            0
        } else {
            u64::try_from(n).unwrap_or_default()
        }
    };
    // the types differ between systems
    let (seconds, parts) = (i128::from(stat.st_mtime), i128::from(stat.st_mtime_nsec));
    Some(Meta {
        is_folder,
        size: size(stat.st_size),
        on_card: size(stat.st_blocks).saturating_mul(512),
        changed: windows_time(seconds, parts),
        id: id(path),
    })
}

// the types differ between systems
pub fn unsigned(n: i128) -> u64 {
    u64::try_from(n).unwrap_or_default()
}

/// `\` between their parts. The card makes no difference between small and capital letters.
pub fn is_same_name(one: &str, other: &str) -> bool {
    small_letters(one) == small_letters(other)
}

pub fn windows_time(seconds: i128, nanos: i128) -> u64 {
    u64::try_from(TO_1970 + seconds * 10_000_000 + nanos / 100).unwrap_or_default()
}

pub fn id(path: &[Box<str>]) -> u64 {
    let hash = Sha256::digest(path.join("/"));
    // 0 would say that there is none
    hash.iter()
        .take(8)
        .fold(0, |id, b| id << 8 | u64::from(*b))
        .max(1)
}

/// Fewer bytes than asked for: the file has become shorter.
pub fn read_at(file: &File, from: u64, count: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes = vec![0; count];
    let mut done = 0;
    while done < count {
        match file.read_at(&mut bytes[done..], from + done as u64) {
            Ok(0) => break,
            Ok(n) => done += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    bytes.truncate(done);
    Ok(bytes)
}

/// The system keeps what was read, and would give up other things for it. A little stays for what comes out of order.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn forget_behind(file: &File, from: u64) {
    const KEEPS: u64 = 4 * 1024 * 1024;
    let Some(end) = from.checked_sub(KEEPS) else {
        return;
    };
    let begins = end.saturating_sub(KEEPS);
    let long = std::num::NonZeroU64::new(end - begins);
    // only a hint: without it the system does as always
    let _ = rustix::fs::fadvise(file, begins, long, rustix::fs::Advice::DontNeed);
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn forget_behind(_: &File, _: u64) {}

/// What was written is on the card.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn forget_all(file: &File) {
    // only a hint: without it the system does as always
    let _ = rustix::fs::fadvise(file, 0, None, rustix::fs::Advice::DontNeed);
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn forget_all(_: &File) {}

/// What a client looks for, in small letters.
pub struct Wanted(Vec<char>);

impl Wanted {
    /// `None`: longer than any name.
    pub fn new(sent: &str) -> Option<Self> {
        (sent.len() <= NAME_MAX).then(|| Wanted(small_letters(sent)))
    }
}

fn small_letters(text: &str) -> Vec<char> {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// Whether a name is one that a client looks for. `*` any part, `?` any letter; `<`, `>` and `"` are what Windows makes of
/// `*`, `?` and `.` for old programs (MS-FSA 2.1.4.4).
pub fn fits(name: &str, wanted: &Wanted) -> bool {
    let (name, wanted) = (small_letters(name), &wanted.0);
    let (mut at, mut want) = (0, 0);
    // after the last star: where to go on when it has to be longer
    let mut star = None;
    while let Some(letter) = name.get(at) {
        match wanted.get(want) {
            Some('*' | '<') => {
                want += 1;
                star = Some((at, want));
            }
            Some(w) if w == letter || matches!(w, '?' | '>') || (*w == '"' && *letter == '.') => {
                at += 1;
                want += 1;
            }
            _ => {
                let Some((from, after)) = star else {
                    return false;
                };
                at = from + 1;
                want = after;
                star = Some((at, after));
            }
        }
    }
    wanted
        .iter()
        .skip(want)
        .all(|w| matches!(w, '*' | '<' | '>' | '"'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;
    use std::os::unix::fs::symlink;

    fn card(name: &str) -> (Folder, Files) {
        let all = Folder::new(name);
        all.write("DCIM/100MEDIA/DJI_0001.MP4", b"12345");
        all.write("DCIM/1/2/3/ok.MP4", b"1");
        all.write("DCIM/1/2/3/4/deep.MP4", b"1");
        all.write("DCIM/.trash/x.MP4", b"1");
        all.write("DCIM/.hidden.MP4", b"1");
        all.write("outside/secret", b"1");
        symlink(all.path("outside/secret"), all.path("DCIM/leak")).unwrap();
        symlink(all.path("outside"), all.path("DCIM/dirlink")).unwrap();
        let files = Files::new(all.path("DCIM"));
        (all, files)
    }

    #[test]
    fn files_are_found_as_the_card_has_them() {
        let (_all, mut files) = card("find");
        for sent in ["100MEDIA\\DJI_0001.MP4", "100media\\dji_0001.mp4"] {
            let (path, meta) = files.find(sent).unwrap();
            assert_eq!(path.join("/"), "100MEDIA/DJI_0001.MP4");
            assert_eq!((meta.is_folder, meta.size), (false, 5));
            assert_eq!(
                files.open(&path, &meta).unwrap().metadata().unwrap().len(),
                5
            );
        }
        assert!(files.find("").unwrap().1.is_folder && files.find("100MEDIA").unwrap().1.is_folder);
        assert!(files.find("1\\2\\3\\ok.MP4").is_ok());
    }

    #[test]
    fn nothing_else_is_reached() {
        let (_all, mut files) = card("outside");
        let long = "x".repeat(300);
        for bad in [
            "..",
            "..\\outside\\secret",
            "100MEDIA\\..\\..\\outside\\secret",
            ".",
            "\\100MEDIA",
            "100MEDIA\\",
            "a\\\\b",
            "../outside/secret",
            "100MEDIA/DJI_0001.MP4",
            "/etc/passwd",
            "leak",
            "dirlink",
            "dirlink\\secret",
            ".trash",
            ".trash\\x.MP4",
            ".hidden.MP4",
            "TRASH~1",
            "100MEDIA.",
            "100MEDIA ",
            "100MEDIA\\DJI_0001.MP4::$DATA",
            "a\0b",
            "1\\2\\3\\4\\deep.MP4",
            "100MEDIA\\DJI_0001.MP4\\x",
            &long,
        ] {
            assert!(files.find(bad).is_err(), "{bad}");
        }
        let names = files.list(&vec![]).unwrap();
        assert_eq!(
            names.iter().map(|n| &**n).collect::<Vec<_>>(),
            ["1", "100MEDIA"]
        );
        let known = files.find("").unwrap().1;
        for made_up in [
            &["leak"][..],
            &["dirlink", "secret"],
            &["..", "outside", "secret"],
        ] {
            let path: Path = made_up.iter().map(|p| (*p).into()).collect();
            assert_eq!(
                files.open(&path, &known).err(),
                Some(NOT_FOUND),
                "{made_up:?}"
            );
        }
    }

    #[test]
    fn a_card_that_is_gone_is_told() {
        let (all, mut files) = card("gone");
        std::fs::rename(all.path("DCIM"), all.path("other")).unwrap();
        assert_eq!(files.find("100MEDIA"), Err(CARD));
    }

    #[test]
    fn names_fit() {
        for (name, wanted) in [
            ("a.MP4", "*"),
            ("a.MP4", "*.mp4"),
            ("a.MP4", "A.MP4"),
            ("DJI_0001.MP4", "dji_*1.*"),
            ("abc", "a?c"),
            ("a.b.MP4", "<.MP4"),
            ("a.b", "a\"b"),
            ("aab", "*ab"),
            ("a", "a*"),
        ] {
            assert!(fits(name, &Wanted::new(wanted).unwrap()), "{name} {wanted}");
        }
        for (name, wanted) in [
            ("a.MP4", "*.WAV"),
            ("a", ""),
            ("ab", "a"),
            ("ab", "a?c"),
            ("", "a"),
        ] {
            assert!(
                !fits(name, &Wanted::new(wanted).unwrap()),
                "{name} {wanted}"
            );
        }
        assert!(
            !fits(
                &"a".repeat(255),
                &Wanted::new(&("*a".repeat(60) + "b")).unwrap()
            ),
            "and it ends"
        );
    }

    #[test]
    fn times_are_windows_times() {
        assert_eq!(windows_time(0, 0), 116_444_736_000_000_000);
        assert_eq!(
            windows_time(1_782_000_000, 500),
            116_444_736_000_000_000 + 17_820_000_000_000_005
        );
        assert_eq!(windows_time(i64::MIN.into(), 0), 0);
    }
}
