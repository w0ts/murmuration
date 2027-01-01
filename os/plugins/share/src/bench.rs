//! What was tried on the bench, for each receiver and each picture: while it was not, the picture is not shown beside that receiver, and
//! so not in flight either. This is the only place that says so. Who sets one to `true` has the numbers of its test.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use crate::rules::Picture;

/// One receiver.
#[derive(Debug, PartialEq)]
pub struct Beside {
    /// Home's name for it.
    pub id: &'static str,
    /// For the user, while one is locked.
    pub not_tested: &'static str,
    /// For the user, while one is unlocked for its test.
    pub is_tested: &'static str,
    view: bool,
    feed: bool,
}

/// Passed: view, feed.
pub const LIST: [Beside; 4] = [
    Beside {
        id: "analog",
        not_tested: "Locked beside Analog",
        is_tested: "Test beside Analog",
        view: false,
        feed: false,
    },
    Beside {
        id: "raven",
        not_tested: "Locked beside Raven",
        is_tested: "Test beside Raven",
        view: false,
        feed: false,
    },
    Beside {
        id: "fpvos",
        not_tested: "Locked beside fpvOS",
        is_tested: "Test beside fpvOS",
        view: false,
        feed: false,
    },
    Beside {
        id: "open_ofdm",
        not_tested: "Locked beside HDZero",
        is_tested: "Test beside HDZero",
        view: false,
        feed: false,
    },
];

/// For the user, beside a receiver that is not in the list.
pub const ANOTHER: &str = "Locked beside this receiver";

/// Whether this is why there is no picture, and not something that passes by itself.
pub fn is_lock(why: &str) -> bool {
    why == ANOTHER || LIST.iter().any(|one| one.not_tested == why)
}

impl Beside {
    /// `None`: a receiver that is not one of ours.
    pub fn of(id: &str) -> Option<&'static Beside> {
        LIST.iter().find(|one| one.id == id)
    }

    pub fn has_passed(&self, picture: Picture) -> bool {
        match picture {
            Picture::View => self.view,
            Picture::Feed => self.feed,
        }
    }
}

/// One line, below `/` of the goggles: the number of this start (`/proc/sys/kernel/random/boot_id`), a receiver, a picture, and until when
/// it counts, in seconds since the goggles' start (`/proc/uptime`). It unlocks this one pair until then: who made it may be gone. No program of ours writes it, and nothing from the network gets there: it is made by hand
/// over the USB cable.
const KEY: &str = "data/tinkerglass/run/share/bench";
const LONGEST: u64 = 200;
const UPTIME: &str = "proc/uptime";
/// No end is farther away, in seconds: an hour with viewers, and its preparation.
const LASTS_MOST: u64 = 2 * 60 * 60;

/// The pair that is unlocked for its test.
pub fn unlocked(root: &Path, boot: &str) -> Option<(&'static Beside, Picture)> {
    let mut text = String::new();
    let file = File::open(root.join(KEY)).ok()?;
    file.take(LONGEST).read_to_string(&mut text).ok()?;
    let words: Vec<&str> = text.split_whitespace().collect();
    let [start, receiver, picture, end] = words[..] else {
        return None;
    };
    let now = fs::read_to_string(root.join(UPTIME)).ok()?;
    let now: u64 = now.split('.').next()?.parse().ok()?;
    let left = end.parse::<u64>().ok()?.checked_sub(now)?;
    if boot.is_empty() || start != boot || !(1..=LASTS_MOST).contains(&left) {
        return None;
    }
    Beside::of(receiver).zip(Picture::of(picture))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Goggles;

    #[test]
    fn nothing_has_passed_yet() {
        // with the first test that passes this one changes, too
        let passed = |one: &Beside| Picture::ALL.iter().any(|p| one.has_passed(*p));
        assert!(!LIST.iter().any(passed));
        assert!(LIST.iter().all(|one| Beside::of(one.id) == Some(one)));
        assert_eq!(Beside::of("another"), None);
        assert!(LIST.iter().all(|one| is_lock(one.not_tested)) && is_lock(ANOTHER));
        assert!(!["", "Paused: high temperature", LIST[0].is_tested]
            .into_iter()
            .any(is_lock));
    }

    #[test]
    fn one_pair_and_only_with_an_end() {
        let g = Goggles::new("key");
        let now = |text: &str| {
            g.write(KEY, text);
            unlocked(g.root(), "this-start").map(|(one, picture)| (one.id, picture))
        };
        assert_eq!(unlocked(g.root(), "this-start"), None);
        assert_eq!(
            now("this-start analog view 160\n"),
            Some(("analog", Picture::View))
        );
        for wrong in [
            "",
            "last-start analog view 160",
            "analog view 160",
            "this-start analog 160",
            "this-start another view 160",
            "this-start analog view 160\nthis-start fpvos view 160",
            // without an end, or with an odd one
            "this-start analog view",
            "this-start analog view soon",
            "this-start analog view -1",
            "this-start analog view 99999",
        ] {
            assert_eq!(now(wrong), None, "{wrong}");
        }
        g.write(KEY, "analog view 160\n");
        assert_eq!(unlocked(g.root(), ""), None);
    }

    #[test]
    fn it_ends_by_itself() {
        let g = Goggles::new("end");
        g.write(KEY, "this-start analog view 160\n");
        let is_open = |uptime: &str| {
            g.write(UPTIME, uptime);
            unlocked(g.root(), "this-start").is_some()
        };
        assert!(is_open("100.00 1.00\n") && is_open("159.99 1.00\n"));
        assert!(!is_open("160.00 1.00\n") && !is_open("5000.00 1.00\n"));
        assert!(!is_open("") && !is_open("odd\n"));
    }
}
