//! Whether an aircraft may be in the air. Home writes what DJI's link has (`run/radio/dji`, mods/home/preload/dji_say.h);
//! it and the receivers keep a file `flying` while an aircraft is armed. What nobody knows is asked: only the user can tell.

use std::fs;
use std::path::{Path, PathBuf};

use tg_receivers::{dji_text, modules::installed, Radio as Who, Receivers};

const HOME: &str = "mods/home";
const DATA: &str = "data/tinkerglass";
const FLYING: &str = "run/radio/flying";
const BOOT: &str = "proc/sys/kernel/random/boot_id";

/// For a receiver that is not one of Home's own.
const ANOTHER: &str = "Other receiver";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Air {
    /// Surely nothing is armed.
    Clear,
    /// Only the user can tell.
    Ask(Question),
    /// Not now, whatever the user says.
    Armed,
}

/// An answer is good for this question only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Question {
    /// Nobody knows what DJI's link has.
    Unknown,
    /// DJI's link has one. It is not said to be armed, which proves nothing. The number of losses before this connection.
    Connected(i64),
    /// DJI's link lost one that was surely armed. The number of this loss. Home ends it (`DJI_GONE_MS` in dji_say.h).
    Lost(i64),
    /// This receiver runs. It says when an aircraft is armed, but not every aircraft tells.
    Receiver(&'static str),
}

impl Question {
    /// Below 160 bytes: Home's lines are not longer.
    pub fn text(self) -> String {
        match self {
            Question::Unknown => "DJI drone status unknown".into(),
            Question::Connected(_) => "DJI drone connected, may be armed".into(),
            Question::Lost(_) => "DJI drone lost while armed".into(),
            Question::Receiver(name) => format!("{name} is running, drone may be armed"),
        }
    }
}

impl Air {
    /// Whether it may be done after the user answered `answered`.
    pub fn allows(self, answered: Option<Question>) -> bool {
        match self {
            Air::Clear => true,
            Air::Ask(open) => answered == Some(open),
            Air::Armed => false,
        }
    }

    pub fn question(self) -> Option<Question> {
        match self {
            Air::Ask(open) => Some(open),
            _ => None,
        }
    }

    /// `root`: `/` on the goggles.
    pub fn look(root: &Path) -> Air {
        let data = root.join(DATA);
        let boot = fs::read_to_string(root.join(BOOT)).unwrap_or_default();
        let boot = boot.trim();
        let receivers = Receivers::installed(root);
        if receivers.any_armed(&data, boot) {
            return Air::Armed;
        }
        // without Home nobody writes the files above
        if boot.is_empty() || !is_there(&installed(root, HOME)) {
            return Air::Ask(Question::Unknown);
        }
        let dji = dji(root, &data, boot);
        if dji != Air::Clear {
            return dji;
        }
        match receivers.radio(&data, boot) {
            Who::Free => Air::Clear,
            Who::Receiver(one) => {
                let name = one.as_built_in().map_or(ANOTHER, |(name, _)| name);
                Air::Ask(Question::Receiver(name))
            }
            Who::Unclear(_) => Air::Ask(Question::Receiver(ANOTHER)),
        }
    }
}

/// Who has the goggles' radio, for a change of channel.
#[derive(Clone, Debug, PartialEq)]
pub enum Radio {
    /// DJI's link needs it, a receiver has it that is not Home's own, or nobody knows. Why, for the user.
    Dji(String),
    Free,
    Receiver {
        /// Home's name for it.
        id: &'static str,
        /// It says that a DJI aircraft on DJI's own link is armed, or was a moment ago (its file `flying`). Never about the drone whose
        /// picture it shows: that one only ELRS Backpack or a digital link knows.
        dji_armed: bool,
        /// DJI's link lost an armed one before. Whether the user answered that, Home knows.
        lost: bool,
    },
}

impl Radio {
    /// `root`: `/` on the goggles.
    pub fn look(root: &Path) -> Radio {
        let data = root.join(DATA);
        let boot = fs::read_to_string(root.join(BOOT)).unwrap_or_default();
        let boot = boot.trim();
        let unknown = boot.is_empty() || !is_there(&installed(root, HOME));
        let dji = if is_there(&data.join(FLYING)) {
            Air::Armed
        } else if unknown {
            Air::Ask(Question::Unknown)
        } else {
            dji(root, &data, boot)
        };
        let who = Receivers::installed(root).radio(&data, boot);
        let lost = matches!(dji, Air::Ask(Question::Lost(_)));
        match dji {
            Air::Armed => return Radio::Dji("DJI drone is armed".into()),
            Air::Ask(open) if !lost || who == Who::Free => return Radio::Dji(open.text()),
            Air::Clear if said(root, &data, "linked") == "1" => {
                return Radio::Dji("DJI drone connected".into())
            }
            Air::Clear | Air::Ask(_) => {}
        }
        let one = match who {
            Who::Free => return Radio::Free,
            Who::Unclear(why) => return Radio::Dji(why),
            Who::Receiver(one) => one,
        };
        match one.as_built_in() {
            Some((_, id)) => Radio::Receiver {
                id,
                dji_armed: Receivers::is_armed(&one, &data),
                lost,
            },
            None => Radio::Dji(format!("{} is running", one.name)),
        }
    }
}

/// What Home wrote about DJI's link. "": nothing, or it is too old to clear anything.
fn said(root: &Path, data: &Path, key: &str) -> String {
    let text = dji_text(data, &root.join("proc"));
    value(&text, key)
}

fn value(text: &str, key: &str) -> String {
    let mut all = text.lines().filter_map(|l| l.split_once('='));
    all.find(|(k, _)| *k == key)
        .map_or(String::new(), |(_, v)| v.into())
}

/// A text of another start, or of a program that is gone, says nothing.
fn dji(root: &Path, data: &Path, boot: &str) -> Air {
    // once: all of it is from the same moment
    let text = dji_text(data, &root.join("proc"));
    let field = |key: &str| value(&text, key);
    let number = |key| field(key).parse::<i64>().unwrap_or(-1);
    let pid = number("pid");
    let program: PathBuf = root.join(format!("proc/{pid}"));
    if field("boot") != boot || pid <= 0 || !program.exists() {
        return Air::Ask(Question::Unknown);
    }
    match (number("linked"), number("armed"), number("lost")) {
        (_, 1, _) => Air::Armed,
        (1, _, _) => match number("losses") {
            losses @ 0.. => Air::Ask(Question::Connected(losses)),
            // a Home that does not say it: an answer could not be told from one about another connection
            _ => Air::Ask(Question::Unknown),
        },
        (0, _, 0) => Air::Clear,
        // any other loss locks nothing
        (0, _, 1..) if number("aloft") <= 0 => Air::Clear,
        (0, _, lost @ 1..) => Air::Ask(Question::Lost(lost)),
        _ => Air::Ask(Question::Unknown),
    }
}

/// Also when nobody can tell.
fn is_there(path: &Path) -> bool {
    path.try_exists().unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DJI: &str = "run/radio/dji";

    struct Goggles(PathBuf);

    impl Goggles {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("tg-air-{name}-{}", std::process::id()));
            let it = Goggles(root);
            it.put(BOOT, "this-start\n");
            it.put("proc/5/stat", "");
            it.put("proc/uptime", "100.00 1.00\n");
            it.put(&format!("vendor/tinkerglass/current/{HOME}/mod.json"), "");
            it.dji("linked=0\narmed=0\nlost=0");
            it
        }
        fn put(&self, name: &str, text: &str) -> PathBuf {
            let file = self.0.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, text).unwrap();
            file
        }
        fn data(&self, name: &str, text: &str) -> PathBuf {
            self.put(&format!("{DATA}/{name}"), text)
        }
        fn dji(&self, rest: &str) {
            self.data(DJI, &format!("boot=this-start\npid=5\n{rest}\nat=100000\n"));
        }
        fn air(&self) -> Air {
            Air::look(&self.0)
        }
    }

    impl Drop for Goggles {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Home hangs, and its process is still there.
    #[test]
    fn an_old_word_clears_nothing_and_still_warns() {
        let g = Goggles::new("old");
        let unknown = Air::Ask(Question::Unknown);
        for (uptime, air) in [
            ("107.30 1.0\n", Air::Clear),
            ("110.01 1.0\n", unknown),
            ("90.00 1.0\n", unknown),
        ] {
            g.put("proc/uptime", uptime);
            assert_eq!(g.air(), air, "{uptime}");
            assert_eq!(Radio::look(&g.0) == Radio::Free, air == Air::Clear);
        }
        g.dji("linked=0\narmed=1\nlost=0");
        assert_eq!(g.air(), Air::Armed);
        g.dji("linked=1\narmed=0\nlost=0\nlosses=2");
        assert_eq!(g.air(), Air::Ask(Question::Connected(2)));
    }

    #[test]
    fn what_djis_link_says() {
        let g = Goggles::new("dji");
        let unknown = Air::Ask(Question::Unknown);
        let linked = Air::Ask(Question::Connected(4));
        for (rest, air) in [
            ("linked=0\narmed=0\nlost=0", Air::Clear),
            ("linked=0\narmed=-1\nlost=0", Air::Clear),
            ("linked=1\narmed=0\nlost=0\nlosses=4", linked),
            ("linked=1\narmed=0\nlost=0", unknown),
            ("linked=1\narmed=0\nlost=0\nlosses=x", unknown),
            ("linked=1\narmed=0\nlost=0\nlosses=-5", unknown),
            ("linked=1\narmed=1\nlost=0", Air::Armed),
            ("linked=0\narmed=1\nlost=2", Air::Armed),
            ("linked=1\narmed=-1\nlost=0\nlosses=4", linked),
            ("linked=0\narmed=-1\nlost=2\naloft=2", Air::Ask(Question::Lost(2))),
            ("linked=0\narmed=0\nlost=2\naloft=2", Air::Ask(Question::Lost(2))),
            // nobody knows of its motors
            ("linked=0\narmed=-1\nlost=1\naloft=0\nlosses=1\nunit=0\nowes=1\ntype=126\naircraft=Mini 4 Pro", Air::Clear),
            ("linked=0\narmed=-1\nlost=2", Air::Clear),
            ("linked=-1\narmed=-1\nlost=2\naloft=0", unknown),
            ("linked=-1\narmed=-1\nlost=0", unknown),
            ("linked=0", unknown),
            ("", unknown),
        ] {
            g.dji(rest);
            assert_eq!(g.air(), air, "{rest}");
        }
        for old in [
            "boot=before\npid=5\nlinked=0\narmed=0\nlost=0\nat=100000\n",
            "boot=this-start\npid=6\nlinked=0\narmed=0\nlost=0\nat=100000\n",
        ] {
            g.data(DJI, old);
            assert_eq!(g.air(), unknown, "{old}");
        }
    }

    #[test]
    fn without_home_nobody_knows() {
        let g = Goggles::new("home");
        fs::remove_dir_all(installed(&g.0, HOME)).unwrap();
        assert_eq!(g.air(), Air::Ask(Question::Unknown));
        // as a module, and then as one that was left out
        g.data("modules/home/v1-ab/list", "");
        g.data("run/modules", "module home v1-ab runs\n");
        assert_eq!(g.air(), Air::Clear);
        g.data("run/modules", "module home v1-ab damaged: x\n");
        assert_eq!(g.air(), Air::Ask(Question::Unknown));
    }

    #[test]
    fn every_receiver_counts() {
        let g = Goggles::new("receivers");
        for one in tg_receivers::Receiver::built_in() {
            let (name, id) = one.as_built_in().unwrap();
            let folder = one.folder;
            let radio = g.data(&format!("{folder}/radio"), "this-start\n");
            assert_eq!(g.air(), Air::Ask(Question::Receiver(name)));
            let is = |dji_armed| Radio::Receiver {
                id,
                dji_armed,
                lost: false,
            };
            assert_eq!(Radio::look(&g.0), is(false));
            fs::write(&radio, "an-earlier-start\n").unwrap();
            assert_eq!(g.air(), Air::Clear);
            let flying = g.data(&format!("{folder}/flying"), "");
            assert_eq!(g.air(), Air::Armed, "{name}");
            fs::write(&radio, "this-start\n").unwrap();
            assert_eq!(Radio::look(&g.0), is(true));
            fs::remove_file(&radio).unwrap();
            fs::remove_file(flying).unwrap();
        }
        g.data(FLYING, "");
        assert_eq!(g.air(), Air::Armed);
    }

    #[test]
    fn a_receiver_that_is_not_homes_own_counts_too() {
        let g = Goggles::new("fifth");
        g.data("run/fifth/radio", "this-start\n");
        assert_eq!(g.air(), Air::Ask(Question::Receiver(ANOTHER)));
        assert!(matches!(Radio::look(&g.0), Radio::Dji(w) if w.contains("fifth")));
        g.data("run/fifth/flying", "");
        assert_eq!(g.air(), Air::Armed);
    }

    #[test]
    fn djis_link_comes_before_every_receiver() {
        let g = Goggles::new("radio");
        assert_eq!(Radio::look(&g.0), Radio::Free);
        g.data("data/analog/radio", "this-start\n");
        for (rest, why) in [
            ("linked=1\narmed=0\nlost=0", "status unknown"),
            ("linked=1\narmed=0\nlost=0\nlosses=2", "drone connected"),
            ("linked=1\narmed=-1\nlost=0\nlosses=2", "drone connected"),
            ("linked=-1\narmed=-1\nlost=0", "status unknown"),
            ("linked=1\narmed=0\nlost=1\nlosses=1", "drone connected"),
            ("linked=0\narmed=1\nlost=1", "is armed"),
            ("linked=1\narmed=1\nlost=0", "is armed"),
        ] {
            g.dji(rest);
            let radio = Radio::look(&g.0);
            assert!(
                matches!(&radio, Radio::Dji(w) if w.contains(why)),
                "{radio:?}"
            );
        }
        g.dji("linked=0\narmed=0\nlost=0");
        g.data(FLYING, "");
        assert!(matches!(Radio::look(&g.0), Radio::Dji(_)));
    }

    #[test]
    fn a_loss_before_a_receiver_ran_is_told_and_does_not_refuse() {
        let g = Goggles::new("lost");
        g.dji("linked=0\narmed=-1\nlost=3\naloft=3");
        let refused = Radio::look(&g.0);
        assert!(matches!(refused, Radio::Dji(w) if w.contains("lost while armed")));
        g.data("data/analog/radio", "this-start\n");
        let analog = Radio::Receiver {
            id: "analog",
            dji_armed: false,
            lost: true,
        };
        assert_eq!(Radio::look(&g.0), analog);
        assert_eq!(g.air(), Air::Ask(Question::Lost(3)), "for the driver");
    }

    #[test]
    fn an_answer_is_good_for_one_connection() {
        let g = Goggles::new("connection");
        let on = "linked=1\narmed=0\nlost=0\nlosses=2";
        g.dji(on);
        let yes = g.air().question();
        assert!(yes.is_some() && g.air().allows(yes));
        g.dji(&format!("{on}\nid=a1b2"));
        assert!(g.air().allows(yes), "DJI has its number only now");
        g.dji("linked=1\narmed=1\nlost=0\nlosses=2");
        assert!(!g.air().allows(yes), "armed");
        g.dji("linked=0\narmed=-1\nlost=3\naloft=3\nlosses=3");
        assert!(!g.air().allows(yes), "lost");
        let next = "linked=1\narmed=0\nlost=0\nlosses=3";
        g.dji(next);
        assert!(!g.air().allows(yes), "the next one, without a number");
        g.dji(&format!("{next}\nid=a1b2"));
        assert!(!g.air().allows(yes), "the same one, off and on again");
    }

    #[test]
    fn a_lost_one_is_clear_when_home_says_that_it_is_gone() {
        let g = Goggles::new("gone");
        g.dji("linked=0\narmed=-1\nlost=3\naloft=3\nlosses=3\nunit=1\nowes=0");
        assert_eq!(g.air(), Air::Ask(Question::Lost(3)));
        g.dji("linked=0\narmed=0\nlost=0\nlosses=3\nunit=1\nowes=0");
        assert_eq!((g.air(), Radio::look(&g.0)), (Air::Clear, Radio::Free));
    }

    #[test]
    fn an_answer_is_good_for_its_own_question() {
        let (first, second) = (Question::Lost(1), Question::Lost(2));
        assert!(Air::Ask(first).allows(Some(first)));
        assert!(!Air::Ask(second).allows(Some(first)));
        assert!(!Air::Ask(first).allows(None));
        assert!(!Air::Armed.allows(Some(first)));
        assert!(Air::Clear.allows(None));
    }
}
