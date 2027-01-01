//! Asks a receiver to listen on the other channels beside its picture: while the panel of the channels is open Home says so
//! again and again. Without such a word, or with an old one, the receiver keeps all antennas on the picture. One that cannot do
//! it does not look; what it hears, and that it does, it says in run/radio/levels (`levels.rs`).

use std::path::Path;
use std::{fs, io};

use crate::levels::Levels;
use crate::notes;

/// The receivers let a word count for 1500
const AGAIN_MS: i64 = 400;
/// Analog lets this one count for 5000
const ARMED_AGAIN_MS: i64 = 1000;
/// They answer within 500
const ANSWER_MS: i64 = 2000;

/// The file run/radio/beside
#[derive(Debug, Default)]
pub struct Word {
    said: Option<i64>,
    /// The first of the words that stand now
    since: Option<i64>,
    /// Not said, because something is armed
    pub armed: bool,
    /// Said with it: this drone is surely disarmed, by a word of Backpack's of this second (`SURE_MS`). Analog loads a radio in doubt anew only then, or without a picture
    pub disarmed: bool,
    /// Whether this receiver listens beside its picture, by what it answered to the last word
    scans: Option<(String, bool)>,
}

impl Word {
    /// What the receiver has written while the word stood
    pub fn hears(&mut self, engine: &str, levels: &Levels, now: i64) {
        let scans = match (&*levels.live, &*levels.say) {
            (live, _) if live == engine => true,
            ("", say) if !say.is_empty() => false,
            // one whose scan is off does not answer at all
            _ if self.since.is_some_and(|at| now - at >= ANSWER_MS) => false,
            _ => return,
        };
        if self.said.is_some() && self.scans.as_ref().is_none_or(|(of, was)| of != engine || *was != scans) {
            self.scans = Some((engine.into(), scans));
        }
    }

    /// Whether the panel says that the scan is paused: not of a receiver whose scan is off, as Analog's is
    /// as delivered
    pub fn is_paused(&self, engine: &str) -> bool {
        self.armed && self.scans.as_ref().is_some_and(|(of, scans)| of == engine && *scans)
    }

    /// The next `say` writes it
    pub fn is_due(&self, now: i64) -> bool {
        !self.said.is_some_and(|at| (0..AGAIN_MS).contains(&(now - at)))
    }

    /// Every round. `now`: since power-on, the clock that the receivers have too
    pub fn say(&mut self, root: &Path, open: bool, now: i64) -> io::Result<()> {
        let file = root.join("run/radio/beside");
        if !open {
            self.since = None;
            return match self.said.take() {
                Some(_) => fs::remove_file(file),
                None => Ok(()),
            };
        }
        if !self.is_due(now) {
            return Ok(());
        }
        // noted before: one that cannot be written is not tried again every round
        self.said = Some(now);
        self.since = self.since.or(Some(now));
        notes::store(&file, &format!("at={now}\n{}", if self.disarmed { "disarmed=1\n" } else { "" }))
    }
}

/// The file run/radio/beside.armed: Backpack says "armed", whether or not the panel is open. Analog loads no radio anew then, not even
/// without a picture. No permission for anything: without it nothing is known
#[derive(Debug, Default)]
pub struct Armed {
    said: Option<i64>,
}

impl Armed {
    /// Some times a second
    pub fn say(&mut self, root: &Path, armed: bool, now: i64) -> io::Result<()> {
        let file = root.join("run/radio/beside.armed");
        if !armed {
            return match self.said.take() {
                Some(_) => fs::remove_file(file),
                None => Ok(()),
            };
        }
        if self.said.is_some_and(|at| (0..ARMED_AGAIN_MS).contains(&(now - at))) {
            return Ok(());
        }
        self.said = Some(now);
        notes::store(&file, &format!("at={now}\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::levels::parse;
    use crate::testing::Folder;

    #[test]
    fn paused_only_where_there_is_a_scan() {
        let d = Folder::new("beside-paused");
        d.put("run/radio/want", "", 1);
        let (mut word, root) = (Word { armed: true, ..Word::default() }, d.path(""));
        // nothing is known yet
        assert!(!word.is_paused("analog"));
        word.say(&root, true, 1000).unwrap();
        // one that says it cannot
        word.hears("analog", &parse("say No scan: radio setting\n"), 1100);
        assert!(!word.is_paused("analog"));
        word.hears("analog", &parse("live analog\nnow 5733\n"), 1100);
        assert!(word.is_paused("analog"));
        // Analog with scan_beside=0 does not answer
        word.hears("analog", &parse(""), 1000 + ANSWER_MS - 1);
        assert!(word.is_paused("analog"));
        word.hears("analog", &parse("5806 -50 1\n"), 1000 + ANSWER_MS);
        assert!(!word.is_paused("analog"));
        word.hears("analog", &parse("live analog\n"), 1000 + ANSWER_MS);
        word.armed = false;
        assert!(!word.is_paused("analog"));
    }

    #[test]
    fn armed_is_said_as_long_as_it_is() {
        let d = Folder::new("beside-armed");
        d.put("run/radio/want", "", 1);
        let read = || notes::read(&d.path("run/radio/beside.armed"), 99);
        let (mut word, root) = (Armed::default(), d.path(""));
        word.say(&root, false, 900).unwrap();
        assert_eq!(read(), None);
        word.say(&root, true, 1000).unwrap();
        word.say(&root, true, 999 + ARMED_AGAIN_MS).unwrap();
        assert_eq!(read().as_deref(), Some("at=1000\n"));
        word.say(&root, true, 1000 + ARMED_AGAIN_MS).unwrap();
        assert_eq!(read().as_deref(), Some("at=2000\n"));
        word.say(&root, false, 2001).unwrap();
        word.say(&root, false, 2002).unwrap();
        assert_eq!(read(), None);
    }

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
        word.disarmed = true;
        word.say(&root, true, 1400 + AGAIN_MS).unwrap();
        assert_eq!(read().as_deref(), Some("at=1800\ndisarmed=1\n"));
        word.disarmed = false;
        word.say(&root, true, 1800 + AGAIN_MS).unwrap();
        assert_eq!(read().as_deref(), Some("at=2200\n"));
        word.say(&root, false, 2201).unwrap();
        word.say(&root, false, 2202).unwrap();
        assert_eq!(read(), None);
    }
}
