//! Asks a receiver to listen on the other channels beside its picture: while the panel of the channels is open Home says so
//! again and again. Without such a word, or with an old one, the receiver keeps all antennas on the picture. One that cannot do
//! it does not look; what it hears, and that it does, it says in run/radio/levels (`levels.rs`).

use std::path::Path;
use std::{fs, io};

use crate::notes;

/// The receivers let a word count for 1500
const AGAIN_MS: i64 = 400;

/// The file run/radio/beside
#[derive(Debug, Default)]
pub struct Word {
    said: Option<i64>,
}

impl Word {
    /// Every round. `now`: since power-on, the clock that the receivers have too
    pub fn say(&mut self, root: &Path, open: bool, now: i64) -> io::Result<()> {
        let file = root.join("run/radio/beside");
        if !open {
            return match self.said.take() {
                Some(_) => fs::remove_file(file),
                None => Ok(()),
            };
        }
        if self.said.is_some_and(|at| (0..AGAIN_MS).contains(&(now - at))) {
            return Ok(());
        }
        // noted before: one that cannot be written is not tried again every round
        self.said = Some(now);
        notes::store(&file, &format!("at={now}\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn it_is_said_again_and_taken_back() {
        let d = Folder::new("beside");
        d.put("run/radio/want", "", 1);
        let read = || notes::read(&d.path("run/radio/beside"), 99);
        let (mut word, root) = (Word::default(), d.path(""));
        word.say(&root, false, 900).unwrap();
        assert_eq!(read(), None);
        word.say(&root, true, 1000).unwrap();
        word.say(&root, true, 1000 + AGAIN_MS - 1).unwrap();
        assert_eq!(read().as_deref(), Some("at=1000\n"));
        word.say(&root, true, 1000 + AGAIN_MS).unwrap();
        assert_eq!(read().as_deref(), Some("at=1400\n"));
        word.say(&root, false, 1401).unwrap();
        word.say(&root, false, 1402).unwrap();
        assert_eq!(read(), None);
    }
}
