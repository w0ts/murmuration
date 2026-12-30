//! What was tried on the bench, for each receiver and each picture: while it was not, the picture is not shown beside that receiver, and
//! so not in flight either. This is the only place that says so. Who sets one to `true` has the numbers of its test.

use std::fs::File;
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
        not_tested: "Not tested beside Analog yet",
        is_tested: "Bench test beside Analog",
        view: false,
        feed: false,
    },
    Beside {
        id: "raven",
        not_tested: "Not tested beside Raven yet",
        is_tested: "Bench test beside Raven",
        view: false,
        feed: false,
    },
    Beside {
        id: "fpvos",
        not_tested: "Not tested beside fpvOS yet",
        is_tested: "Bench test beside fpvOS",
        view: false,
        feed: false,
    },
    Beside {
        id: "open_ofdm",
        not_tested: "Not tested beside HDZero yet",
        is_tested: "Bench test beside HDZero",
        view: false,
        feed: false,
    },
];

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

/// One line, below `/` of the goggles: the number of this start (`/proc/sys/kernel/random/boot_id`), a receiver, a picture. It unlocks
/// this one pair until the goggles start again. No program of ours writes it, and nothing from the network gets there: it is made by hand
/// over the USB cable.
const KEY: &str = "data/tinkerglass/run/share/bench";
const LONGEST: u64 = 200;

/// The pair that is unlocked for its test.
pub fn unlocked(root: &Path, boot: &str) -> Option<(&'static Beside, Picture)> {
    let mut text = String::new();
    let file = File::open(root.join(KEY)).ok()?;
    file.take(LONGEST).read_to_string(&mut text).ok()?;
    let words: Vec<&str> = text.split_whitespace().collect();
    let [start, receiver, picture] = words[..] else {
        return None;
    };
    if boot.is_empty() || start != boot {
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
    }

    #[test]
    fn one_pair_until_the_next_start() {
        let g = Goggles::new("key");
        let now = |text: &str| {
            g.write(KEY, text);
            unlocked(g.root(), "this-start").map(|(one, picture)| (one.id, picture))
        };
        assert_eq!(unlocked(g.root(), "this-start"), None);
        assert_eq!(
            now("this-start analog view\n"),
            Some(("analog", Picture::View))
        );
        for wrong in [
            "",
            "last-start analog view",
            "analog view",
            "this-start analog",
            "this-start another view",
            "this-start analog view\nthis-start fpvos view",
        ] {
            assert_eq!(now(wrong), None, "{wrong}");
        }
        g.write(KEY, "analog view\n");
        assert_eq!(unlocked(g.root(), ""), None);
    }
}
