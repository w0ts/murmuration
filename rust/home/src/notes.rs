//! The small files with which Home and the receivers tell each other something: key=value lines, written whole or not at all.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use home_ui::tg;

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
