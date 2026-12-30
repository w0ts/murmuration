//! A full restore that was begun, in the goggles' own storage: written before the first command, gone when all of it was read
//! back. So a break in the middle is told also after the goggles were off.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::keep::store;
use crate::record::sum;

const HEAD: &str = "betaflight restore 1";

#[derive(Clone, Debug, PartialEq)]
pub struct Journal {
    /// The command to save may have been taken over. Before it nothing is kept: a restart brings everything back.
    pub saving: bool,
    /// The names of the backups: what was to come, and what was there.
    pub target: String,
    pub before: String,
    /// Settings that this build of Betaflight does not have: their value says nothing.
    pub left_out: Vec<String>,
}

/// The number is only hexadecimal digits, see `fc::uid`.
fn file(folder: &Path, uid: &str) -> PathBuf {
    folder.join(format!("restore-{uid}.txt"))
}

impl Journal {
    fn text(&self) -> String {
        let Journal {
            saving,
            target,
            before,
            left_out,
        } = self;
        let left_out = left_out.join(",");
        let all = format!("{HEAD}\n{saving}\n{target}\n{before}\n{left_out}\n");
        format!("{all}{:08x}\n", sum(&all))
    }

    fn read(text: &str) -> Option<Self> {
        let lines: Vec<&str> = text.lines().collect();
        let [HEAD, saving, target, before, left_out, _] = lines[..] else {
            return None;
        };
        let journal = Journal {
            saving: saving != "false",
            target: target.into(),
            before: before.into(),
            left_out: left_out
                .split(',')
                .filter(|n| !n.is_empty())
                .map(String::from)
                .collect(),
        };
        (journal.text() == text).then_some(journal)
    }

    pub fn store(&self, folder: &Path, uid: &str) -> io::Result<()> {
        store(folder, &file(folder, uid), &self.text())
    }

    /// One that cannot be read still says that something was begun.
    pub fn load(folder: &Path, uid: &str) -> Option<Self> {
        let text = fs::read(file(folder, uid)).ok()?;
        let text = String::from_utf8_lossy(&text);
        Some(Journal::read(&text).unwrap_or(Journal {
            saving: true,
            target: String::new(),
            before: String::new(),
            left_out: vec![],
        }))
    }

    pub fn forget(folder: &Path, uid: &str) -> io::Result<()> {
        match fs::remove_file(file(folder, uid)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn it_is_kept_and_a_damaged_one_counts_as_begun() {
        let folder = Folder::new("journal");
        let journal = Journal {
            saving: false,
            target: "a.txt".into(),
            before: "b.txt".into(),
            left_out: vec!["feature GPS".into(), "feature OSD".into()],
        };
        assert_eq!(Journal::load(&folder.0, "ab"), None);
        journal.store(&folder.0, "ab").unwrap();
        assert_eq!(Journal::load(&folder.0, "ab"), Some(journal));
        assert_eq!(
            Journal::load(&folder.0, "cd"),
            None,
            "another flight controller"
        );
        folder.put("restore-ab.txt", "betaflight restore 1\nfalse\na.txt\n");
        assert!(Journal::load(&folder.0, "ab").unwrap().saving);
        Journal::forget(&folder.0, "ab").unwrap();
        Journal::forget(&folder.0, "ab").unwrap();
        assert_eq!(Journal::load(&folder.0, "ab"), None);
    }
}
