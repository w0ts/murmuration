//! Whether a picture may be shown now. Only this program asks here: files, buttons and settings have their own rule
//! (`plugins/airdrop/src/may.rs`), which this one does not touch.

use std::fs;
use std::path::Path;

use tg_air::{Air, Question, Radio};

use crate::bench::{self, Beside};
use crate::client::NOT_THERE;
use crate::guard::{Guard, Level};
use crate::rules::Picture;

/// Home makes this file, below `/` of the goggles, before it shows a password or the user name (`rust/app/src/secret.rs`), and takes it
/// away when the picture has none any more, also DJI's video of it.
const SECRET: &str = "data/tinkerglass/run/home/secret";
const BOOT: &str = "proc/sys/kernel/random/boot_id";
const ARMED: &str = "Drone armed";
const ANOTHER: &str = "Not tested beside this receiver yet";

/// What there is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Now {
    /// Why each picture is not shown, for the user. `None`: it is.
    view: Option<&'static str>,
    feed: Option<&'static str>,
    pub beside: Option<&'static Beside>,
    /// The receiver is there, and a picture beside it is unlocked for its test.
    pub is_bench: bool,
    pub is_less: bool,
}

impl Now {
    /// While nobody knows.
    pub const UNKNOWN: Now = Now {
        view: Some(NOT_THERE),
        feed: Some(NOT_THERE),
        beside: None,
        is_bench: false,
        is_less: false,
    };

    pub fn why_not(&self, picture: Picture) -> Option<&'static str> {
        match picture {
            Picture::View => self.view,
            Picture::Feed => self.feed,
        }
    }

    pub fn look(root: &Path, guard: &mut Guard) -> Now {
        let beside = match air(root) {
            Ok(beside) => beside,
            Err(why) => {
                // it goes on counting
                guard.look(false);
                return Now {
                    view: Some(why),
                    feed: Some(why),
                    ..Now::UNKNOWN
                };
            }
        };
        let level = guard.look(beside.is_some());
        let boot = fs::read_to_string(root.join(BOOT)).unwrap_or_default();
        let open = beside.and_then(|_| bench::unlocked(root, boot.trim()));
        let open = open.filter(|(one, _)| Some(*one) == beside);
        let why = |picture| {
            let locked = beside.filter(|one| {
                let is_open = open.is_some_and(|(_, open)| open == picture);
                !one.has_passed(picture) && !is_open
            });
            match (locked, level) {
                (Some(one), _) => Some(one.not_tested),
                (None, Level::Stop(why)) => Some(why),
                _ => None,
            }
        };
        Now {
            view: why(Picture::View),
            feed: why(Picture::Feed),
            beside,
            is_bench: open.is_some(),
            is_less: level != Level::Fine,
        }
    }
}

/// The receiver that runs, if any: its own drone may be armed. `Err`: something else is in the air, or nobody knows. A drone on DJI's
/// link always is.
fn air(root: &Path) -> Result<Option<&'static Beside>, &'static str> {
    let air = Air::look(root);
    match air {
        Air::Clear => return Ok(None),
        Air::Ask(Question::Unknown) => return Err(NOT_THERE),
        Air::Ask(Question::Connected(_)) => return Err("DJI drone connected"),
        Air::Ask(Question::Lost(_)) => return Err("DJI drone: connection lost"),
        Air::Ask(Question::Receiver(_)) | Air::Armed => {}
    }
    let is_armed = air == Air::Armed;
    match Radio::look(root) {
        Radio::Receiver { lost: true, .. } => Err("DJI drone: connection lost"),
        // the armed one is this receiver's, not another's
        Radio::Receiver { id, armed, .. } if armed || !is_armed => {
            Beside::of(id).map(Some).ok_or(ANOTHER)
        }
        _ if is_armed => Err(ARMED),
        _ => Err(ANOTHER),
    }
}

/// Not known: it is.
pub fn is_secret(root: &Path) -> bool {
    root.join(SECRET).try_exists().unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::testing::Goggles;

    fn both(g: &Goggles) -> [Option<&'static str>; 2] {
        let mut guard = Guard::new(g.root(), Duration::ZERO);
        let now = Now::look(g.root(), &mut guard);
        Picture::ALL.map(|p| now.why_not(p))
    }

    #[test]
    fn nothing_with_a_dji_drone() {
        let g = Goggles::new("may");
        assert_eq!(both(&g), [None; 2]);
        for (says, why) in [
            ("linked=1\narmed=0\nlost=0\nlosses=1", "DJI drone connected"),
            ("linked=1\narmed=1\nlost=0\nlosses=1", ARMED),
            ("linked=0\narmed=0\nlost=1", "DJI drone: connection lost"),
            ("", "Starting"),
        ] {
            g.dji(says);
            assert_eq!(both(&g), [Some(why); 2], "{says}");
            // nor beside a receiver, whatever is unlocked
            g.receiver("fpvos", true);
            g.unlock("fpvos view");
            assert!(both(&g)[0].is_some(), "{says}");
            g.receiver("fpvos", false);
        }
    }

    #[test]
    fn beside_a_receiver_only_what_has_passed_or_is_unlocked() {
        let g = Goggles::new("beside");
        g.receiver("fpvos", true);
        let locked = Some("Not tested beside fpvOS yet");
        assert_eq!(both(&g), [locked; 2]);
        g.unlock("analog view");
        assert_eq!(both(&g), [locked; 2], "another receiver");
        g.unlock("fpvos view");
        assert_eq!(both(&g), [None, locked]);
        g.unlock("fpvos feed");
        assert_eq!(both(&g), [locked, None]);
        // its own drone is armed: people watching is what it is for
        g.write("data/tinkerglass/run/fpvos/flying", "");
        assert_eq!(both(&g), [locked, None]);
        // another one's
        g.write("data/tinkerglass/data/analog/flying", "");
        assert_eq!(both(&g), [locked, None]);
        g.receiver("fpvos", false);
        assert_eq!(both(&g), [Some(ARMED); 2]);
    }

    #[test]
    fn a_strange_receiver_is_never_unlocked() {
        let g = Goggles::new("strange");
        g.write("data/tinkerglass/run/a_fifth_one/radio", "this-start\n");
        g.unlock("a_fifth_one view");
        assert_eq!(both(&g), [Some(ANOTHER); 2]);
        g.write("data/tinkerglass/run/a_fifth_one/flying", "");
        assert_eq!(both(&g), [Some(ARMED); 2]);
    }

    #[test]
    fn heat_stops_both_with_and_without_a_receiver() {
        let g = Goggles::new("hot");
        g.state(60_000, 80);
        assert_eq!(both(&g), [Some("Paused: high temperature"); 2]);
        g.receiver("analog", true);
        g.unlock("analog feed");
        assert_eq!(
            both(&g),
            [
                Some("Not tested beside Analog yet"),
                Some("Paused: high temperature")
            ]
        );
    }
}
