//! When there may be no picture: a DJI aircraft is connected or was lost, any aircraft is armed, one of our receivers has the
//! radio, or another picture has the screen. The same files as Home's (`mods/home/radio/radio.c`, `mods/home/ui/ground.c`).
//! When nobody knows whether a DJI aircraft is there, the user has to say it, as Home asks before a receiver starts.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use rustix::fs::{flock, FlockOperation};
use tg_receivers::{dji_text, modules::installed, Radio, Receivers};

const HOME: &str = "mods/home";
/// Held by PC Display's program (`mods/pcdisplay/bridge/owner.h`), whoever started it.
const SCREEN: &str = "run/pcdisplay/tinkerglass.lock";
const BOOT: &str = "proc/sys/kernel/random/boot_id";

/// How long the user's word counts when nobody can tell: an aircraft may be switched on meanwhile, and nobody would see it.
const VOUCHED_FOR: Duration = Duration::from_secs(10 * 60);

/// On DJI's own link.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Aircraft {
    None,
    Connected,
    Armed,
    /// Not surely disarmed then. The number of this loss.
    Lost(i64),
    Unknown,
}

/// What only the user can tell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Question {
    /// Is one connected, and in the air?
    Unknown,
    /// Has the one of this loss landed?
    Lost(i64),
}

impl Aircraft {
    fn question(self) -> Option<Question> {
        match self {
            Aircraft::Unknown => Some(Question::Unknown),
            Aircraft::Lost(number) => Some(Question::Lost(number)),
            _ => None,
        }
    }
}

/// What Home's part in DJI's screen says.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Told {
    aircraft: Aircraft,
    /// The program that says it; `None`: there is none that lives.
    source: Option<i64>,
}

/// Why there may be no picture.
enum Reason {
    Known(String),
    Open(Question),
}

/// The user's word: the aircraft is on the ground.
struct Answer {
    question: Question,
    source: Option<i64>,
    /// `None`: as long as the source goes on saying the same. It would tell of a new aircraft.
    until: Option<Instant>,
}

impl Answer {
    fn counts(&self, now: Told) -> bool {
        now.aircraft.question() == Some(self.question)
            && now.source == self.source
            && self.until.is_none_or(|end| Instant::now() < end)
    }
}

pub struct Guard {
    system: PathBuf,
    data: PathBuf,
    /// Ends for good with any other state, any sign of an aircraft, its time, and the plugin.
    answer: Mutex<Option<Answer>>,
}

impl Guard {
    /// `root`: `/` on the goggles.
    pub fn new(root: &Path) -> Self {
        Guard {
            system: root.into(),
            data: root.join("data/tinkerglass"),
            answer: Mutex::default(),
        }
    }

    /// Before the picture comes.
    pub fn may_start(&self) -> Result<(), String> {
        self.may_go_on()?;
        let screen = self.data.join(SCREEN);
        if is_held(&screen) {
            return Err(format!("Screen in use by {}", holder(&screen)));
        }
        Ok(())
    }

    /// Our own picture holds the screen's lock, so that is not looked at.
    pub fn may_go_on(&self) -> Result<(), String> {
        self.look().map_err(|reason| match reason {
            Reason::Known(why) => why,
            Reason::Open(Question::Lost(_)) => "DJI drone lost while armed".into(),
            Reason::Open(Question::Unknown) => "DJI drone status unknown".into(),
        })
    }

    /// The question comes last: only when the user's answer is all that is missing.
    fn look(&self) -> Result<(), Reason> {
        if !is_there(&installed(&self.system, HOME)) {
            let why = "Arm state unknown: Home not running";
            return Err(Reason::Known(why.into()));
        }
        let boot = self.boot();
        let told = self.told(boot.trim());
        if let Some(why) = self.sign(told.aircraft, boot.trim()) {
            self.forget();
            return Err(Reason::Known(why));
        }
        match told.aircraft.question() {
            Some(question) if !self.is_vouched(told) => Err(Reason::Open(question)),
            _ => Ok(()),
        }
    }

    /// Of an aircraft, or of a receiver that may have one.
    fn sign(&self, aircraft: Aircraft, boot: &str) -> Option<String> {
        let receivers = Receivers::installed(&self.system);
        let flies = receivers.any_armed(&self.data, boot);
        if flies || aircraft == Aircraft::Armed {
            return Some("Drone armed".into());
        }
        if aircraft == Aircraft::Connected {
            return Some("DJI drone connected".into());
        }
        match receivers.radio(&self.data, boot) {
            Radio::Free => None,
            Radio::Receiver(one) => {
                Some(format!("{} is running. Stop the receiver first", one.name))
            }
            Radio::Unclear(why) => Some(why),
        }
    }

    /// Its root folder.
    pub fn system(&self) -> &Path {
        &self.system
    }

    /// Only the user can tell, and nothing else is in the way.
    pub fn asks(&self) -> Option<Question> {
        match self.look() {
            Err(Reason::Open(question)) => Some(question),
            _ => None,
        }
    }

    /// Only for the question that is open now. `false`: it is another one, or none.
    pub fn vouch(&self, answered: Question) -> bool {
        if self.asks() != Some(answered) {
            return false;
        }
        let now = self.told(self.boot().trim());
        let until = matches!(answered, Question::Unknown).then(|| Instant::now() + VOUCHED_FOR);
        self.keep(Some(Answer {
            question: answered,
            source: now.source,
            until,
        }));
        now.aircraft.question() == Some(answered)
    }

    /// The user has answered, and that would be forgotten with this program.
    pub fn has_answer(&self) -> bool {
        let answer = self.answer.lock().unwrap_or_else(PoisonError::into_inner);
        answer.is_some()
    }

    fn is_vouched(&self, now: Told) -> bool {
        let answer = self.answer.lock().unwrap_or_else(PoisonError::into_inner);
        answer.as_ref().is_some_and(|a| a.counts(now))
    }

    fn keep(&self, answer: Option<Answer>) {
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = answer;
    }

    fn forget(&self) {
        self.keep(None);
    }

    fn boot(&self) -> String {
        fs::read_to_string(self.system.join(BOOT)).unwrap_or_default()
    }

    fn told(&self, boot: &str) -> Told {
        // what DJI's own link has, by Home's part in DJI's screen (`mods/home/preload/dji_say.h`)
        let said = dji_text(&self.data, &self.system.join("proc"));
        let now = self.read(&said, boot);
        if !self.is_vouched(now) {
            self.forget();
        }
        now
    }

    /// A text of another start, or of a program that is gone, says nothing.
    fn read(&self, said: &str, boot: &str) -> Told {
        let field = |key: &str| {
            let mut all = said.lines().filter_map(|l| l.split_once('='));
            all.find(|(k, _)| *k == key).map_or("", |(_, v)| v)
        };
        let number = |key| field(key).parse::<i64>().unwrap_or(-1);
        let pid = number("pid");
        let lives = pid > 0 && self.system.join(format!("proc/{pid}")).exists();
        if boot.is_empty() || field("boot") != boot || !lives {
            return Told {
                aircraft: Aircraft::Unknown,
                source: None,
            };
        }
        let aircraft = match (number("linked"), number("lost")) {
            _ if number("armed") == 1 => Aircraft::Armed,
            (1, _) => Aircraft::Connected,
            // any other loss locks nothing
            (0, 1..) if number("aloft") <= 0 => Aircraft::None,
            (0, lost @ 1..) => Aircraft::Lost(lost),
            (0, 0) => Aircraft::None,
            _ => Aircraft::Unknown,
        };
        Told {
            aircraft,
            source: Some(pid),
        }
    }
}

/// Also when nobody can tell.
fn is_there(path: &Path) -> bool {
    path.try_exists().unwrap_or(true)
}

/// By a program, or in a state that nobody can tell.
fn is_held(lock: &Path) -> bool {
    match File::open(lock) {
        Ok(file) => flock(file, FlockOperation::NonBlockingLockShared).is_err(),
        Err(e) => e.kind() != ErrorKind::NotFound,
    }
}

/// The second line of the lock: the service that started the program. Without one, a PC or a hand did.
fn holder(lock: &Path) -> String {
    let said = fs::read_to_string(lock).unwrap_or_default();
    let name = said.lines().nth(1).map(str::trim).filter(|n| !n.is_empty());
    name.unwrap_or("PC display").into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{dji, no_aircraft, Folder, MOD};

    #[test]
    fn each_reason_is_told() {
        let folder = Folder::new("guard");
        let guard = Guard::new(&folder.0);
        assert!(guard
            .may_start()
            .unwrap_err()
            .starts_with("Arm state unknown"));
        no_aircraft(&folder);
        assert_eq!(guard.may_start(), Ok(()));

        let mark = folder.put("data/tinkerglass/run/fpvos/radio", "an-earlier-start\n");
        assert_eq!(guard.may_start(), Ok(()));
        fs::write(mark, "this-start\n").unwrap();
        assert_eq!(
            guard.may_go_on(),
            Err("fpvOS is running. Stop the receiver first".into())
        );

        for name in ["run/radio/flying", "data/analog/flying"] {
            let file = folder.put(&format!("data/tinkerglass/{name}"), "1");
            assert_eq!(guard.may_go_on(), Err("Drone armed".into()));
            fs::remove_file(file).unwrap();
        }
    }

    #[test]
    fn every_receiver_ends_it() {
        let folder = Folder::new("guard-every");
        no_aircraft(&folder);
        let guard = Guard::new(&folder.0);
        let mut all = tg_receivers::Receiver::built_in();
        // it said nothing of itself
        all.push(tg_receivers::Receiver {
            name: "Unknown receiver running: fifth".into(),
            folder: "run/fifth".into(),
            ..all[0].clone()
        });
        for one in all {
            let put = |file: &str, text: &str| {
                folder.put(&format!("data/tinkerglass/{}/{file}", one.folder), text)
            };
            let radio = put("radio", "this-start\n");
            for why in [guard.may_start(), guard.may_go_on()] {
                assert!(why.unwrap_err().starts_with(&one.name));
            }
            let flying = put("flying", "");
            assert_eq!(guard.may_go_on(), Err("Drone armed".into()));
            fs::remove_file(flying).unwrap();
            fs::remove_file(radio).unwrap();
            assert_eq!(guard.may_start(), Ok(()));
        }
    }

    #[test]
    fn a_dji_aircraft_is_never_covered() {
        let folder = Folder::new("guard-dji");
        folder.put(MOD, "");
        folder.put(BOOT, "this-start\n");
        folder.put("proc/5/stat", "");
        folder.put("proc/uptime", "100.00 1.00\n");
        let guard = Guard::new(&folder.0);
        let why = |boot: &str, pid: u32, rest: &str| {
            let text = format!("boot={boot}\npid={pid}\n{rest}\ntype=152\nat=100000\n");
            folder.put("data/tinkerglass/run/radio/dji", &text);
            assert_eq!(guard.may_start(), guard.may_go_on());
            guard.may_go_on().err().unwrap_or_default()
        };
        assert!(guard
            .may_start()
            .unwrap_err()
            .starts_with("DJI drone status unknown"));
        let free = "linked=0\narmed=0\nlost=0";
        assert_eq!(why("this-start", 5, free), "");
        assert_eq!(guard.asks(), None);
        for (rest, start) in [
            ("linked=1\narmed=0\nlost=0", "DJI drone connected"),
            ("linked=1\narmed=-1\nlost=0", "DJI drone connected"),
            (
                "linked=0\narmed=-1\nlost=2\naloft=2",
                "DJI drone lost while armed",
            ),
            ("linked=1\narmed=1\nlost=0", "Drone armed"),
            ("linked=0\narmed=1\nlost=2", "Drone armed"),
            ("linked=-1\narmed=1\nlost=0", "Drone armed"),
            // as Home: another one may be connected by now
            ("linked=-1\narmed=-1\nlost=1", "DJI drone status unknown"),
            ("linked=-1\narmed=-1\nlost=0", "DJI drone status unknown"),
            ("linked=0\narmed=0", "DJI drone status unknown"),
            ("", "DJI drone status unknown"),
        ] {
            let why = why("this-start", 5, rest);
            assert!(why.starts_with(start), "{rest}: {why}");
            let question = match start {
                "DJI drone status unknown" => Some(Question::Unknown),
                "DJI drone lost while armed" => Some(Question::Lost(2)),
                _ => None,
            };
            assert_eq!(guard.asks(), question);
        }
        assert!(why("an-earlier-start", 5, free).starts_with("DJI drone status unknown"));
        assert!(why("this-start", 6, free).starts_with("DJI drone status unknown"));

        // the user knows it, until somebody else does
        assert!(!guard.vouch(Question::Lost(1)), "another question");
        assert!(guard.vouch(Question::Unknown));
        assert_eq!(guard.may_start(), Ok(()));
        assert_eq!(guard.asks(), None);
        assert!(why("this-start", 5, "linked=1\nlost=0").contains("connected"));
        assert!(!guard.vouch(Question::Unknown), "nobody asked");
        assert!(why("this-start", 5, "linked=-1\nlost=0").starts_with("DJI drone status unknown"));
    }

    /// Home hangs, and its last word was "nobody is connected".
    #[test]
    fn an_old_word_clears_nothing() {
        let folder = Folder::new("guard-old");
        no_aircraft(&folder);
        let guard = Guard::new(&folder.0);
        let after = |uptime: &str| {
            folder.put("proc/uptime", uptime);
            guard.may_go_on()
        };
        assert_eq!(after("107.30 1.00\n"), Ok(()), "it was slow for 5 s");
        assert_eq!(
            after("110.01 1.00\n"),
            Err("DJI drone status unknown".into())
        );
        assert_eq!(guard.asks(), Some(Question::Unknown), "the user can tell");
        assert!(guard.vouch(Question::Unknown));
        assert_eq!(after("111.00 1.00\n"), Ok(()));
        dji(&folder, "linked=1\narmed=0\nlost=0");
        assert_eq!(after("111.00 1.00\n"), Err("DJI drone connected".into()));
    }

    #[test]
    fn an_answer_is_good_for_one_loss() {
        let folder = Folder::new("guard-lost");
        no_aircraft(&folder);
        let guard = Guard::new(&folder.0);
        let state = |link: &str| {
            dji(&folder, link);
            guard.may_go_on().is_ok()
        };
        let not_known = "linked=0\narmed=-1\nlost=1\naloft=0\nlosses=1\nowes=1";
        assert!(
            state(not_known),
            "not known to be armed: that locks nothing"
        );
        let lost = "linked=0\narmed=-1\nlost=1\naloft=1";
        assert!(!state(lost));
        assert!(!guard.vouch(Question::Lost(2)), "another loss");
        assert!(guard.vouch(Question::Lost(1)));
        assert!(state(lost));
        assert!(!state("linked=0\narmed=1\nlost=1"), "armed all the same");
        assert!(!guard.vouch(Question::Lost(1)));
        assert!(!state(lost), "the answer ended with that");
        assert!(guard.vouch(Question::Lost(1)));
        assert!(
            !state("linked=0\narmed=-1\nlost=2\naloft=2"),
            "a later loss"
        );
    }

    /// Home's part is dead: nobody would tell of an aircraft that is switched on now.
    fn nobody_tells(name: &str) -> (Folder, Guard) {
        let folder = Folder::new(name);
        no_aircraft(&folder);
        fs::remove_dir_all(folder.0.join("proc/5")).unwrap();
        let guard = Guard::new(&folder.0);
        assert!(guard.vouch(Question::Unknown));
        assert_eq!(guard.may_go_on(), Ok(()));
        (folder, guard)
    }

    #[test]
    fn an_answer_has_its_time_when_nobody_can_tell() {
        let (_folder, guard) = nobody_tells("guard-time");
        let mut answer = guard.answer.lock().unwrap();
        let until = answer.as_mut().unwrap().until.as_mut().unwrap();
        assert!(*until <= Instant::now() + VOUCHED_FOR);
        *until = Instant::now();
        drop(answer);
        assert!(guard
            .may_go_on()
            .unwrap_err()
            .starts_with("DJI drone status unknown"));
        assert_eq!(guard.asks(), Some(Question::Unknown));
        assert!(guard.vouch(Question::Unknown), "asked once more");
        assert_eq!(guard.may_go_on(), Ok(()));
    }

    #[test]
    fn a_sign_of_an_aircraft_ends_an_answer() {
        let (folder, guard) = nobody_tells("guard-sign");
        for name in [
            "run/radio/flying",
            "run/open_ofdm/flying",
            "run/fpvos/radio",
        ] {
            let sign = folder.put(&format!("data/tinkerglass/{name}"), "this-start\n");
            let why = guard.may_go_on().unwrap_err();
            assert!(
                !why.starts_with("DJI drone status unknown"),
                "{name}: {why}"
            );
            assert_eq!(guard.asks(), None, "{name}: an answer would not help");
            assert!(!guard.vouch(Question::Unknown), "{name}");
            fs::remove_file(sign).unwrap();
            let why = guard.may_go_on().unwrap_err();
            assert!(why.starts_with("DJI drone status unknown"), "{name}: {why}");
            assert!(guard.vouch(Question::Unknown), "{name}");
        }
    }

    #[test]
    fn an_answer_ends_with_its_source() {
        let folder = Folder::new("guard-source");
        no_aircraft(&folder);
        let guard = Guard::new(&folder.0);
        for (link, question) in [
            ("linked=0\narmed=-1\nlost=1\naloft=1", Question::Lost(1)),
            ("linked=-1\narmed=-1\nlost=0", Question::Unknown),
        ] {
            dji(&folder, link);
            assert!(guard.vouch(question));
            assert_eq!(guard.may_go_on(), Ok(()));
            fs::remove_dir_all(folder.0.join("proc/5")).unwrap();
            assert!(guard
                .may_go_on()
                .unwrap_err()
                .starts_with("DJI drone status unknown"));
            folder.put("proc/5/stat", "");
            assert!(guard.may_go_on().is_err(), "it does not come back");
        }
    }

    /// A receiver that came later than this one.
    #[test]
    fn a_fifth_receiver_is_never_covered() {
        let folder = Folder::new("guard-fifth");
        no_aircraft(&folder);
        let guard = Guard::new(&folder.0);
        assert_eq!(guard.may_start(), Ok(()));
        let file = "vendor/tinkerglass/current/mods/fifth/assets/receiver.txt";
        let said = "receiver=1\nsource=fifth\nname=Fifth\ndir=run/fifth\nlock=view.lock\n";
        let file = folder.put(file, said);
        assert_eq!(guard.may_start(), Ok(()));
        let mark = folder.put("data/tinkerglass/run/fifth/radio", "this-start\n");
        assert!(guard
            .may_go_on()
            .unwrap_err()
            .starts_with("Fifth is running"));
        let flying = folder.put("data/tinkerglass/run/fifth/flying", "");
        assert_eq!(guard.may_go_on(), Err("Drone armed".into()));
        fs::remove_file(flying).unwrap();
        fs::remove_file(&file).unwrap();
        assert!(guard
            .may_go_on()
            .unwrap_err()
            .starts_with("Unknown receiver"));
        fs::remove_file(mark).unwrap();
        fs::write(file, "").unwrap();
        assert!(guard
            .may_start()
            .unwrap_err()
            .starts_with("Receiver status unknown"));
        assert_eq!(guard.asks(), None, "no answer of the user makes it known");
    }

    #[test]
    fn who_has_the_screen_is_told() {
        let folder = Folder::new("guard-who");
        no_aircraft(&folder);
        let guard = Guard::new(&folder.0);
        for (text, name) in [
            ("7\n", "PC display"),
            ("", "PC display"),
            ("7\nAirPlay\n", "AirPlay"),
        ] {
            let file = folder.put(&format!("data/tinkerglass/{SCREEN}"), text);
            let lock = File::open(file).unwrap();
            flock(&lock, FlockOperation::LockExclusive).unwrap();
            let expected = format!("Screen in use by {name}");
            assert_eq!(guard.may_start(), Err(expected));
        }
    }

    #[test]
    fn a_lock_counts_while_it_is_held() {
        let folder = Folder::new("guard-lock");
        no_aircraft(&folder);
        let guard = Guard::new(&folder.0);
        for (name, goes_on) in [("data/analog/service.lock", false), (SCREEN, true)] {
            let lock = File::open(folder.put(&format!("data/tinkerglass/{name}"), "")).unwrap();
            assert_eq!(guard.may_start(), Ok(()));
            flock(&lock, FlockOperation::LockExclusive).unwrap();
            assert!(guard.may_start().is_err(), "{name}");
            assert_eq!(guard.may_go_on().is_ok(), goes_on, "{name}");
        }
    }
}
