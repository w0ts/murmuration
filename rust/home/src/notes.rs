//! The small files with which Home and the receivers tell each other something: key=value lines, written whole or not at all.

use std::borrow::Cow;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use home_ui::tg;

use crate::keeper;

/// `None`: it is not there, or longer than `most`
pub fn read(path: &Path, most: u64) -> Option<String> {
    bytes(path, most).map(|b| String::from_utf8_lossy(&b).into_owned())
}

pub fn bytes(path: &Path, most: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let n = File::open(path).ok()?.take(most + 1).read_to_end(&mut bytes).ok()?;
    (n as u64 <= most).then_some(bytes)
}

/// As much as `most` of it. `None`: it is not there
pub fn beginning(path: &Path, most: u64) -> Option<String> {
    beginning_of(File::open(path).ok()?, most)
}

pub fn beginning_of(file: File, most: u64) -> Option<String> {
    let mut bytes = Vec::new();
    file.take(most).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// What is on the disk of a file with something that the user has typed or chosen. One that cannot be read is not a missing one
#[derive(Debug, PartialEq, Eq)]
pub enum OnDisk {
    Missing,
    Text(String),
    /// Cut off, or not all of it is text: what can be read. There is a copy before the first write ([`make_way`])
    Damaged(String),
    /// None of its lines is one, or it is longer than it can be: that does not go by itself. Nobody writes over it, and the user can
    /// begin with an empty one (afresh.rs)
    Spoilt,
    /// The storage does not give it. Nobody writes over it, and it is read again
    Unreadable,
}

impl OnDisk {
    /// `None`: nobody knows what was in it. A missing one is empty
    pub fn text(self) -> Option<String> {
        match self {
            OnDisk::Missing => Some(String::new()),
            OnDisk::Text(text) | OnDisk::Damaged(text) => Some(text),
            OnDisk::Spoilt | OnDisk::Unreadable => None,
        }
    }

    pub fn is_shut(&self) -> bool {
        matches!(self, OnDisk::Spoilt | OnDisk::Unreadable)
    }
}

/// `is_key`: a line of this file can begin with that. Home ends every line, so the last one has its end, too
pub fn on_disk(path: &Path, most: u64, is_key: impl Fn(&str) -> bool) -> OnDisk {
    if let Some(text) = keeper::pending(path) {
        return OnDisk::Text(text);
    }
    let mut bytes = Vec::new();
    match File::open(path).and_then(|f| f.take(most + 1).read_to_end(&mut bytes)) {
        Err(why) if why.kind() == io::ErrorKind::NotFound => return OnDisk::Missing,
        Err(_) => return OnDisk::Unreadable,
        Ok(n) if n as u64 > most => return OnDisk::Spoilt,
        Ok(_) => {}
    }
    let text = String::from_utf8_lossy(&bytes);
    let has_line = text.lines().any(|l| l.split_once('=').is_some_and(|(key, _)| is_key(key)));
    let is_whole = text.ends_with('\n') && !text.contains('\0') && matches!(text, Cow::Borrowed(_));
    match (has_line, is_whole) {
        (true, true) => OnDisk::Text(text.into_owned()),
        (true, false) => OnDisk::Damaged(text.into_owned()),
        // a power cut leaves such ones, and nothing is lost with it
        _ if text.is_empty() => OnDisk::Damaged(String::new()),
        _ => OnDisk::Spoilt,
    }
}

/// Before a file is written: an error over one that is to stay; of a damaged one there is a copy from then on
pub fn make_way(path: &Path, was: &OnDisk) -> io::Result<()> {
    match was {
        OnDisk::Spoilt | OnDisk::Unreadable => Err(io::ErrorKind::InvalidData.into()),
        OnDisk::Damaged(_) => copy_beside(path),
        _ => Ok(()),
    }
}

/// For a file whose lines somebody else knows: only one that the storage does not give stands in the way
pub fn make_way_for_anything(path: &Path, most: u64) -> io::Result<()> {
    match on_disk(path, most, |_| true) {
        OnDisk::Unreadable => Err(io::ErrorKind::InvalidData.into()),
        OnDisk::Spoilt | OnDisk::Damaged(_) => copy_beside(path),
        _ => Ok(()),
    }
}

fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    name.into()
}

/// The names of the copies of a damaged file, for who wants to look at it on a computer. None is ever written over
fn names(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    std::iter::once(".broken".to_owned()).chain((2..100).map(|n| format!(".broken{n}"))).map(move |end| beside(path, &end))
}

/// What the copies hold, all of them: something may be only there. An error when one of them cannot be read
pub fn copies(path: &Path) -> io::Result<Vec<Vec<u8>>> {
    names(path).map(fs::read).filter(|copy| !copy.as_ref().is_err_and(|why| why.kind() == io::ErrorKind::NotFound)).collect()
}

fn free_name(path: &Path) -> io::Result<PathBuf> {
    names(path).find(|name| fs::symlink_metadata(name).is_err()).ok_or_else(|| io::ErrorKind::AlreadyExists.into())
}

fn sync_folder(path: &Path) -> io::Result<()> {
    path.parent().map_or(Ok(()), |folder| File::open(folder)?.sync_all())
}

/// Nothing for a missing or an empty one, or when there is one like it. Its rights are those of the file
pub fn copy_beside(path: &Path) -> io::Result<()> {
    let bytes = match fs::read(path) {
        Err(why) if why.kind() == io::ErrorKind::NotFound => return Ok(()),
        bytes => bytes?,
    };
    let is_there = || names(path).take_while(|name| name.exists()).any(|name| fs::read(name).is_ok_and(|was| was == bytes));
    if bytes.is_empty() || is_there() {
        return Ok(());
    }
    let (to, new) = (free_name(path)?, beside(path, ".copy"));
    let whole = || {
        fs::copy(path, &new)?;
        File::open(&new)?.sync_all()?;
        fs::rename(&new, &to)
    };
    tg::save(&to, bytes.len(), whole).inspect_err(|_| {
        // it may not be there at all
        let _ = fs::remove_file(&new);
    })?;
    tg::log('W', &format!("{} was damaged, a copy is in {}", path.display(), to.display()));
    sync_folder(path)
}

/// The file itself gets such a name: there is none any more
pub fn move_aside(path: &Path) -> io::Result<()> {
    let to = free_name(path)?;
    fs::rename(path, &to)?;
    tg::log('W', &format!("{} was damaged, and is {} now", path.display(), to.display()));
    sync_folder(path)
}

/// The value of the first line with this key
pub fn field<'t>(text: &'t str, key: &str) -> Option<&'t str> {
    text.split('\n').find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
}

/// The same, of a file that belongs to this start of the goggles
pub fn of_boot<'t>(text: &'t str, boot: &str) -> Option<&'t str> {
    (!boot.is_empty() && field(text, "boot") == Some(boot)).then_some(text)
}

/// The file before it stands when this fails
pub fn store(path: &Path, text: &str) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let whole = || {
        let mut file = OpenOptions::new().write(true).create(true).truncate(true).mode(0o644).open(&tmp)?;
        file.write_all(text.as_bytes())?;
        fs::rename(&tmp, path)
    };
    tg::save(path, text.len(), whole).inspect_err(|_| {
        // it may not be there at all
        let _ = fs::remove_file(&tmp);
    })
}

/// The same, and it outlasts a power cut in the next moment. After an error it may be there or not
pub fn store_for_good(path: &Path, text: &str) -> io::Result<()> {
    store(path, text)?;
    File::open(path)?.sync_all()?;
    path.parent().map_or(Ok(()), |folder| File::open(folder)?.sync_all())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn lines() {
        let text = "boot=a\nseq=7\nseq=8\nsequence=9\nwhy=\n";
        assert_eq!((field(text, "seq"), field(text, "why"), field(text, "se"), field(text, "x")), (Some("7"), Some(""), None, None));
        assert_eq!((of_boot(text, "a"), of_boot(text, "b"), of_boot("boot=\n", "")), (Some(text), None, None));
    }

    #[test]
    fn a_file() {
        let d = Folder::new("notes");
        let path = d.path("x");
        assert_eq!(read(&path, 9), None);
        store(&path, "a=1\n").unwrap();
        assert_eq!((read(&path, 4).as_deref(), read(&path, 3)), (Some("a=1\n"), None));
        assert!(store(&d.path("nowhere/x"), "").is_err());
        assert_eq!(fs::read_dir(d.path("")).unwrap().count(), 1);
    }
}
