//! What macOS leaves next to everything: `.DS_Store`, how a window looks, and `._name`, its own notes about a file. It reads
//! them again right after it wrote them, and says that a copy failed when they are gone. So they are kept in memory for a
//! minute, and never come to the card.

use std::time::{Duration, Instant};

use crate::files::{id, is_same_name, Meta, Path};
use crate::status::{Status, TOO_BIG};

const KEPT_FOR: Duration = Duration::from_secs(60);
const EACH_MAX: usize = 64 * 1024;
/// Of all together, in bytes and in number.
const ALL_MAX: usize = 512 * 1024;
const MOST: usize = 256;

pub fn is_litter(name: &str) -> bool {
    name.starts_with("._") || name == ".DS_Store"
}

/// What a client hears about one.
pub fn of_litter(long: usize, path: &Path) -> Meta {
    Meta {
        is_folder: false,
        size: long as u64,
        on_card: long as u64,
        changed: crate::conn::now(),
        id: id(path),
    }
}

struct Note {
    path: String,
    bytes: Vec<u8>,
    used: Instant,
}

#[derive(Default)]
pub struct Litter(Vec<Note>);

impl Litter {
    fn note(&mut self, path: &str) -> Option<&mut Note> {
        self.0.retain(|n| n.used.elapsed() < KEPT_FOR);
        let note = self.0.iter_mut().find(|n| is_same_name(&n.path, path))?;
        note.used = Instant::now();
        Some(note)
    }

    /// `None`: there is none.
    pub fn get(&mut self, path: &str) -> Option<&[u8]> {
        self.note(path).map(|n| &n.bytes[..])
    }

    /// An empty one.
    pub fn make(&mut self, path: &str) {
        self.remove(path);
        self.0.push(Note {
            path: path.into(),
            bytes: vec![],
            used: Instant::now(),
        });
        self.make_room();
    }

    pub fn write(&mut self, path: &str, at: u64, new: &[u8]) -> Result<(), Status> {
        let at = usize::try_from(at).or(Err(TOO_BIG))?;
        let end = at.checked_add(new.len()).filter(|e| *e <= EACH_MAX);
        let end = end.ok_or(TOO_BIG)?;
        // one that had to make room meanwhile: it is not missed
        if let Some(note) = self.note(path) {
            let long = note.bytes.len().max(end);
            note.bytes.resize(long, 0);
            note.bytes[at..end].copy_from_slice(new);
        }
        self.make_room();
        Ok(())
    }

    pub fn set_size(&mut self, path: &str, size: u64) -> Result<(), Status> {
        let size = usize::try_from(size).ok().filter(|s| *s <= EACH_MAX);
        let size = size.ok_or(TOO_BIG)?;
        if let Some(note) = self.note(path) {
            note.bytes.resize(size, 0);
        }
        self.make_room();
        Ok(())
    }

    pub fn rename(&mut self, from: &str, to: &str) {
        self.remove(to);
        if let Some(note) = self.note(from) {
            note.path = to.into();
        }
    }

    pub fn remove(&mut self, path: &str) {
        self.0.retain(|n| !is_same_name(&n.path, path));
    }

    /// The one that was not used for the longest time goes first.
    fn make_room(&mut self) {
        self.0.sort_by_key(|n| n.used);
        while self.0.len() > MOST || self.0.iter().map(|n| n.bytes.len()).sum::<usize>() > ALL_MAX {
            self.0.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_takes_only_so_much() {
        let mut litter = Litter::default();
        for n in 0..1000 {
            let path = format!("._{n}");
            litter.make(&path);
            litter.write(&path, 10, &[1; 5000]).unwrap();
            assert_eq!(litter.get(&path).unwrap().len(), 5010);
        }
        assert!(litter.0.len() <= ALL_MAX / 5010);
        assert_eq!(litter.write("._999", u64::MAX, b"x"), Err(TOO_BIG));
        assert_eq!(litter.set_size("._999", 1 << 40), Err(TOO_BIG));
        litter.rename("._999", "._new");
        assert!(litter.get("._999").is_none() && litter.get("._NEW").is_some());
    }
}
