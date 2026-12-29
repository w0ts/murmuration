//! From what a browser asks for to a file on the card. Nothing outside the served folder can be reached: every part of a
//! name is checked, and no link is followed.

use std::ffi::OsStr;
use std::fs::File;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use rustix::fs::{open, openat, Mode, OFlags};

/// Folders below the served one.
pub const LEVELS: usize = 3;
const NAME_MAX: usize = 255;
pub const FOLDER: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
/// Without waiting: opening a pipe would else wait for its writer.
const FILE: OFlags = OFlags::RDONLY
    .union(OFlags::NONBLOCK)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

/// Whether one part of a path is listed and served. Not a hidden one, which also rules out `.` and `..`.
pub fn part_ok(name: &[u8]) -> bool {
    let bad = |b: &u8| b.is_ascii_control() || matches!(b, b'/' | b'\\');
    !name.is_empty() && name.len() <= NAME_MAX && name[0] != b'.' && !name.iter().any(bad)
}

/// The path that a browser sent, without its escapes. `None` for one that is not served.
pub fn decode(sent: &[u8]) -> Option<Vec<u8>> {
    let mut path = Vec::with_capacity(sent.len());
    let mut rest = sent;
    while let [first, tail @ ..] = rest {
        rest = tail;
        if *first != b'%' {
            path.push(*first);
            continue;
        }
        let [high, low, tail @ ..] = rest else {
            return None;
        };
        rest = tail;
        match digit(*high)? * 16 + digit(*low)? {
            // a second way to write what separates the parts
            b'/' => return None,
            byte => path.push(byte),
        }
    }
    let parts: Vec<&[u8]> = path.split(|b| *b == b'/').collect();
    (parts.len() <= LEVELS + 1 && parts.into_iter().all(part_ok)).then_some(path)
}

fn digit(hex: u8) -> Option<u8> {
    char::from(hex)
        .to_digit(16)
        .and_then(|d| u8::try_from(d).ok())
}

/// `None`: there is none, or a link in its place.
pub fn open_folder(folder: &Path) -> Option<OwnedFd> {
    open(folder, FOLDER, Mode::empty()).ok()
}

/// A regular file below `folder`. The system only refuses a link as the last part of a path, so this goes part by part.
pub fn open_file(folder: &OwnedFd, path: &[u8]) -> Option<File> {
    let mut parts: Vec<&[u8]> = path.split(|b| *b == b'/').collect();
    if !parts.iter().all(|part| part_ok(part)) {
        return None;
    }
    let name = parts.pop()?;
    let mut at = folder.as_fd().try_clone_to_owned().ok()?;
    for part in parts {
        at = openat(&at, OsStr::from_bytes(part), FOLDER, Mode::empty()).ok()?;
    }
    let file = File::from(openat(&at, OsStr::from_bytes(name), FILE, Mode::empty()).ok()?);
    file.metadata().is_ok_and(|m| m.is_file()).then_some(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;
    use std::os::unix::fs::symlink;

    fn decoded(sent: &str) -> Option<String> {
        decode(sent.as_bytes()).map(|p| String::from_utf8(p).unwrap())
    }

    #[test]
    fn plain_names_stay_and_escapes_are_read() {
        for (sent, name) in [
            ("DJI_0001.MP4", "DJI_0001.MP4"),
            ("100MEDIA/DJI_0001.MP4", "100MEDIA/DJI_0001.MP4"),
            ("100MEDIA/my%20clip%2b1.MP4", "100MEDIA/my clip+1.MP4"),
            ("a%2Bb", "a+b"),
            ("1/2/3/ok.MP4", "1/2/3/ok.MP4"),
        ] {
            assert_eq!(decoded(sent).as_deref(), Some(name));
        }
    }

    #[test]
    fn names_that_are_not_served() {
        let outside = [
            "..",
            "../x",
            "a/../b",
            "a/..",
            ".",
            "a/./b",
            "%2e%2e/x",
            "a/%2E%2E/b",
            "/etc/passwd",
            "a//b",
            "a/",
            "",
        ];
        let hidden = [
            ".hidden.MP4",
            ".trash/x.MP4",
            "a/.b/c.MP4",
            "a/.c.MP4",
            "%2ehidden",
            "1/2/3/4/deep.MP4",
        ];
        let broken = [
            "a%2fb", "a%2Fb", "a%5cb", "a\\b", "a%00b", "a%0ab", "a%7fb", "a%", "a%2", "a%zz",
            "a%+1",
        ];
        for bad in outside.iter().chain(&hidden).chain(&broken) {
            assert_eq!(decoded(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_regular_files_below_the_folder_open() {
        let all = Folder::new("path");
        let (card, outside) = (all.path("card"), all.path("outside"));
        all.write("card/100MEDIA/clip.MP4", b"12345");
        all.write("outside/secret", b"s");
        symlink(outside.join("secret"), card.join("leak")).unwrap();
        symlink(&outside, card.join("dirlink")).unwrap();
        symlink(card.join("100MEDIA/clip.MP4"), card.join("inside")).unwrap();
        assert!(std::process::Command::new("mkfifo")
            .arg(card.join("pipe.MP4"))
            .status()
            .unwrap()
            .success());
        let folder = open_folder(&card).unwrap();
        let open = |path: &str| open_file(&folder, path.as_bytes());
        assert_eq!(
            open("100MEDIA/clip.MP4").unwrap().metadata().unwrap().len(),
            5
        );
        let long = "x".repeat(300);
        for bad in [
            "leak",
            "dirlink/secret",
            "inside",
            "100MEDIA",
            "100MEDIA/none.MP4",
            "pipe.MP4",
            "../outside/secret",
            &long,
        ] {
            assert!(open(bad).is_none(), "{bad}");
        }
        assert!(open_folder(&card.join("dirlink")).is_none());
    }
}
