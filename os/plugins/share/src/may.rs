//! Whether a picture may be shown now. Only this program asks here: files, buttons and settings have their own rule
//! (`plugins/airdrop/src/may.rs`), which this one does not touch.

use std::fs;
use std::path::Path;

use tg_air::{Air, Question, Radio};

use crate::bench::{self, Beside, ANOTHER};
use crate::client::NOT_THERE;
use crate::guard::{Guard, Level};
use crate::rules::Picture;

/// Home makes this file, below `/` of the goggles, before it shows a password or the user name (`rust/app/src/secret.rs`), and takes it
/// away when the picture has none any more, also DJI's video of it.
const SECRET: &str = "data/tinkerglass/run/home/secret";
const BOOT: &str = "proc/sys/kernel/random/boot_id";
const ARMED: &str = "Drone armed";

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

    /// `why`: there is none for this reason either.
    pub fn without_view(self, why: Option<&'static str>) -> Now {
        Now {
            view: self.view.or(why),
            ..self
        }
    }

    pub fn why_not(&self, picture: Picture) -> Option<&'static str> {
        match picture {
            Picture::View => self.view,
            Picture::Feed => self.feed,
        }
    }

    /// `loses`: with the receiver that runs, `None` also while nobody knows. Why there is no whole view for its sake, for the user.
    pub fn look(
        root: &Path,
        guard: &mut Guard,
        mut loses: impl FnMut(Option<&'static str>) -> Option<&'static str>,
    ) -> Now {
        let beside = match air(root) {
            Ok(beside) => beside,
            Err(why) => {
                // it goes on counting
                guard.look(false);
                loses(None);
                return Now {
                    view: Some(why),
                    feed: Some(why),
                    ..Now::UNKNOWN
                };
            }
        };
        let level = guard.look(beside.is_some());
        let loses = loses(beside.map(|one| one.id));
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
            view: why(Picture::View).or(loses),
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
    beside(Air::look(root), || Radio::look(root))
}

fn beside(
    air: Air,
    radio: impl FnOnce() -> Radio,
) -> Result<Option<&'static Beside>, &'static str> {
    match air {
        Air::Clear => return Ok(None),
        Air::Ask(Question::Unknown) => return Err(NOT_THERE),
        Air::Ask(Question::Connected(_)) => return Err("DJI drone connected"),
        Air::Ask(Question::Lost(_)) => return Err("DJI drone lost while armed"),
        Air::Ask(Question::Receiver(_)) | Air::Armed => {}
    }
    let is_armed = air == Air::Armed;
    match radio() {
        // it ended between the two looks, and DJI's link has nothing either
        Radio::Free if !is_armed => Ok(None),
        Radio::Receiver { lost: true, .. } => Err("DJI drone lost while armed"),
        // this receiver says it, not another
        Radio::Receiver { id, dji_armed, .. } if dji_armed || !is_armed => {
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
        let now = Now::look(g.root(), &mut guard, |_| None);
        Picture::ALL.map(|p| now.why_not(p))
    }

    #[test]
    fn nothing_with_a_dji_drone() {
        let g = Goggles::new("may");
        assert_eq!(both(&g), [None; 2]);
        for (says, why) in [
            ("linked=1\narmed=0\nlost=0\nlosses=1", "DJI drone connected"),
            ("linked=1\narmed=1\nlost=0\nlosses=1", ARMED),
            (
                "linked=0\narmed=0\nlost=1\naloft=1",
                "DJI drone lost while armed",
            ),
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
        let locked = Some("Locked beside fpvOS");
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
    fn a_receiver_that_ended_between_two_looks_locks_nothing() {
        let runs = Air::Ask(Question::Receiver("fpvOS"));
        assert_eq!(beside(runs, || Radio::Free), Ok(None));
        assert_eq!(beside(Air::Armed, || Radio::Free), Err(ARMED));
        assert_eq!(beside(runs, || Radio::Dji("x".into())), Err(ANOTHER));
    }

    #[test]
    fn what_the_receiver_loses_ends_the_view_alone() {
        let g = Goggles::new("suffers");
        g.receiver("analog", true);
        let mut guard = Guard::new(g.root(), Duration::ZERO);
        let mut now = |pair| {
            g.unlock(pair);
            let now = Now::look(g.root(), &mut guard, |id| id.map(|_| "Paused"));
            Picture::ALL.map(|p| now.why_not(p))
        };
        let locked = Some("Locked beside Analog");
        assert_eq!(now("analog view"), [Some("Paused"), locked]);
        assert_eq!(now("analog feed"), [locked, None]);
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
                Some("Locked beside Analog"),
                Some("Paused: high temperature")
            ]
        );
    }

    /// Its rule is `tg_air`'s alone: a DJI drone that was lost closes only when it was surely armed at that moment
    #[test]
    fn a_drone_lost_on_the_ground_or_not_known_closes_nothing() {
        let g = Goggles::new("may-lost");
        for armed in ["0", "-1"] {
            g.dji(&format!("linked=0\narmed={armed}\nlost=1\naloft=0"));
            assert_eq!(both(&g), [None; 2], "armed={armed}");
            g.dji(&format!("linked=0\narmed={armed}\nlost=1"));
            assert_eq!(both(&g), [None; 2], "armed={armed}, and no more is said");
            g.dji(&format!("linked=0\narmed={armed}\nlost=2\naloft=2"));
            assert!(both(&g).iter().all(Option::is_some), "armed={armed}");
        }
        g.dji("linked=1\narmed=0\nlost=0\nlosses=1");
        assert_eq!(both(&g), [Some("DJI drone connected"); 2]);
    }
}
