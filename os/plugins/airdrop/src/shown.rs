//! Which of Home's pages is in the picture. Home (rust/app/src/point.rs) writes the page's number once the page is on the screen, and
//! drops a click for any other. A browser gets the number after the picture that has the page, and before that word that none is known: a
//! click in between counts for nothing.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Below `/` of the goggles.
const PAGE: &str = "data/tinkerglass/run/home/shown";
const LONGEST: usize = 19;
/// Looked at less often, it is not known when it changed.
const OFTEN: Duration = Duration::from_millis(100);
/// The page before was there for so long: nothing of its own coming is still on its way into the video.
const CALM: Duration = crate::delay::MOST;

pub struct Shown {
    file: PathBuf,
    last: String,
    since: Instant,
    looked: Instant,
    turned: Option<Instant>,
}

impl Shown {
    pub fn new(root: PathBuf) -> Self {
        Shown {
            file: root.join(PAGE),
            last: String::new(),
            since: Instant::now(),
            looked: Instant::now(),
            turned: None,
        }
    }

    /// Only once it has been there for `long`.
    pub fn page(&mut self, long: Duration, now: Instant) -> Option<&str> {
        // without Home there is none
        let text = fs::read_to_string(&self.file).unwrap_or_default();
        let is_number = text.len() <= LONGEST && text.bytes().all(|b| b.is_ascii_digit());
        let text = if is_number { text } else { String::new() };
        let is_often = now.saturating_duration_since(self.looked) <= OFTEN;
        self.looked = now;
        if text != self.last {
            let is_calm = now.saturating_duration_since(self.since) >= CALM;
            let is_turn = is_often && is_calm && !text.is_empty() && !self.last.is_empty();
            self.turned = is_turn.then_some(now);
            (self.last, self.since) = (text, now);
        }
        let is_old = now.saturating_duration_since(self.since) >= long;
        (is_old && !self.last.is_empty()).then_some(&*self.last)
    }

    /// When the page came after another one that had been there for a while. `None`: it did not, or it is not known.
    pub fn turned(&self) -> Option<Instant> {
        self.turned
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn only_when_the_picture_has_it() {
        let (all, long) = (Folder::new("shown"), Duration::from_millis(60));
        let (mut shown, start) = (Shown::new(all.path("")), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(shown.page(long, at(0)), None);
        all.write(PAGE, b"500");
        assert_eq!(shown.page(long, at(100)), None);
        assert_eq!(shown.page(long, at(159)), None);
        assert_eq!(shown.page(long, at(160)), Some("500"));
        all.write(PAGE, b"501");
        assert_eq!(shown.page(long, at(170)), None);
        assert_eq!(shown.page(long, at(230)), Some("501"));
        all.write(PAGE, b"5\n\nx");
        assert_eq!(shown.page(long, at(400)), None);
        assert_eq!(shown.page(long, at(500)), None);
    }

    #[test]
    fn when_it_came() {
        let (all, long) = (Folder::new("turned"), Duration::from_millis(60));
        let (mut shown, start) = (Shown::new(all.path("")), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        let mut look = |ms, page: &[u8]| {
            all.write(PAGE, page);
            shown.page(long, at(ms));
            shown.turned()
        };
        assert_eq!(look(0, b"500"), None);
        // one soon after another: the picture that comes next may be the first one's
        assert_eq!(look(90, b"501"), None);
        for ms in (190..1090).step_by(100) {
            assert_eq!(look(ms, b"501"), None);
        }
        assert_eq!(look(1090, b"502"), Some(at(1090)));
        assert_eq!(look(1190, b"502"), Some(at(1090)));
        assert_eq!(look(1280, b"503"), None);
        // nobody has looked for a while
        assert_eq!(look(3000, b"504"), None);
    }
}
