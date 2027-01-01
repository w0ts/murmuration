//! The radio's wishes go to Home: only Home changes a channel or starts a recording. The files are described in
//! `plugins/BACKPACK.md`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::time::{clock_gettime, ClockId};

use crate::facts::Arm;
use crate::wishes::Wish;

const FOLDER: &str = "data/tinkerglass/run/radio";
/// Home takes a wish within a second or two. A question on screen may take longer; Home says so.
const PATIENCE: Duration = Duration::from_secs(5);

const ARM: &str = "backpack.arm";

/// Since the goggles were started: the clock of all files in that folder.
pub fn ms() -> u128 {
    let t = clock_gettime(ClockId::Monotonic);
    let t = Duration::new(t.tv_sec.unsigned_abs(), t.tv_nsec.try_into().unwrap_or(0));
    t.as_millis()
}

pub struct Home {
    folder: PathBuf,
    boot: String,
    number: u64,
    open: Option<Open>,
    /// What stands in `backpack.arm`. `None`: it is not there.
    arm: Option<Option<Arm>>,
}

struct Open {
    what: &'static str,
    number: u64,
    since: Instant,
    /// Home's last word about it.
    said: String,
}

impl Home {
    pub fn new(root: &Path, boot: &str) -> Self {
        // above every number of an earlier run
        let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        Home {
            folder: root.join(FOLDER),
            boot: boot.into(),
            number: clock.map_or(0, |d| d.as_secs()),
            open: None,
            arm: None,
        }
    }

    /// Whether the aircraft is armed, for Auto-record. The file is there as long as the radio is listened for; Home judges how
    /// old the word is.
    pub fn arm(&mut self, word: Option<Arm>) -> std::io::Result<()> {
        if self.arm == Some(word) {
            return Ok(());
        }
        let said = word.map_or(-1, |w| i32::from(w.armed));
        let at = word.map_or(0, |w| ms().saturating_sub(w.at.elapsed().as_millis()));
        let (boot, pid) = (&self.boot, std::process::id());
        let text = format!("boot={boot}\npid={pid}\narmed={said}\nat={at}\nend=1\n");
        let new = self.folder.join("backpack.arm.new");
        fs::write(&new, text)?;
        fs::rename(&new, self.folder.join(ARM))?;
        self.arm = Some(word);
        Ok(())
    }

    pub fn arm_ends(&mut self) -> std::io::Result<()> {
        self.arm = None;
        match fs::remove_file(self.folder.join(ARM)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    pub fn ask(&mut self, wish: &Wish, now: Instant) -> Result<(), String> {
        let (what, lines) = match wish {
            Wish::Channel {
                mhz,
                name,
                receiver,
                ask,
            } => {
                let ask = u8::from(*ask);
                let lines = format!("mhz={mhz}\nname={name}\nreceiver={receiver}\nask={ask}\n");
                ("channel", lines)
            }
            Wish::Record(on) => ("record", format!("on={}\n", u8::from(*on))),
            Wish::Refused(_) => return Ok(()),
        };
        self.number += 1;
        let (number, pid) = (self.number, std::process::id());
        // the last line says that it is whole
        let text = format!(
            "boot={}\npid={pid}\nseq={number}\n{lines}end=1\n",
            self.boot
        );
        let file = self.folder.join(format!("backpack.{what}"));
        let new = self.folder.join(format!("backpack.{what}.new"));
        fs::write(&new, text)
            .and_then(|()| fs::rename(&new, &file))
            .map_err(|e| format!("Not passed on: {e}"))?;
        self.open = Some(Open {
            what,
            number,
            since: now,
            said: String::new(),
        });
        Ok(())
    }

    /// What Home says to the last wish, when that is new.
    pub fn answer(&mut self, now: Instant) -> Option<String> {
        let open = self.open.as_mut()?;
        let file = self.folder.join(format!("backpack.{}.said", open.what));
        let text = fs::read_to_string(file).unwrap_or_default();
        let field = |key: &str| {
            let mut all = text.lines().filter_map(|l| l.split_once('='));
            all.find(|(k, _)| *k == key).map(|(_, v)| v)
        };
        let to_this =
            field("boot") == Some(&self.boot) && field("seq") == Some(&open.number.to_string());
        match field("said").filter(|_| to_this) {
            Some(said) if said != open.said => {
                open.said = said.chars().take(80).collect();
                open.said = open.said.replace(char::is_control, " ");
                Some(open.said.clone())
            }
            Some(_) => None,
            None if now.duration_since(open.since) >= PATIENCE => {
                self.open = None;
                Some("No answer from Home".into())
            }
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn whether_it_is_armed() {
        let root = Folder::new("arm");
        let mut home = Home::new(&root.0, "this-start");
        assert!(home.arm(None).is_err(), "no Home");
        let folder = root.0.join(FOLDER);
        fs::create_dir_all(&folder).unwrap();
        let read = || fs::read_to_string(folder.join(ARM)).unwrap_or_default();
        home.arm(None).unwrap();
        assert!(read().starts_with("boot=this-start\npid="));
        assert!(read().ends_with("\narmed=-1\nat=0\nend=1\n"));
        let mut facts = crate::facts::Facts::default();
        facts.take(&format!("arm 1 1 {}", ms()), Instant::now());
        home.arm(facts.arm).unwrap();
        let text = read();
        let at = text.lines().find_map(|l| l.strip_prefix("at="));
        let at: u128 = at.unwrap().parse().unwrap();
        assert!(text.contains("\narmed=1\n") && ms() - at < 2000, "{text}");
        home.arm_ends().unwrap();
        assert_eq!(read(), "");
        home.arm_ends().unwrap();
        home.arm(facts.arm).unwrap();
        assert!(read().contains("\narmed=1\n"), "switched on again");
    }

    #[test]
    fn a_wish_and_its_answer() {
        let root = Folder::new("home");
        let now = Instant::now();
        let mut home = Home::new(&root.0, "this-start");
        assert!(home.ask(&Wish::Record(true), now).is_err(), "no Home");
        let folder = root.0.join(FOLDER);
        fs::create_dir_all(&folder).unwrap();
        let wish = Wish::Channel {
            mhz: 5658,
            name: "R1".into(),
            receiver: "analog",
            ask: true,
        };
        home.ask(&wish, now).unwrap();
        let text = fs::read_to_string(folder.join("backpack.channel")).unwrap();
        assert!(text.starts_with("boot=this-start\npid="));
        assert!(text.ends_with("\nmhz=5658\nname=R1\nreceiver=analog\nask=1\nend=1\n"));
        let number = home.number;
        let say = |number: u64, said: &str| {
            let text = format!("boot=this-start\nseq={number}\nsaid={said}\n");
            fs::write(folder.join("backpack.channel.said"), text).unwrap();
        };
        say(number - 1, "old");
        assert_eq!(home.answer(now), None);
        say(number, "R1: asked on screen");
        assert_eq!(home.answer(now).as_deref(), Some("R1: asked on screen"));
        assert_eq!(home.answer(now + PATIENCE), None, "it was taken");
        say(number, "R1 is set");
        assert_eq!(home.answer(now + PATIENCE).as_deref(), Some("R1 is set"));
        home.ask(&Wish::Record(true), now).unwrap();
        assert!(home.answer(now + PATIENCE).unwrap().contains("No answer"));
        assert_eq!(home.answer(now + PATIENCE), None);
    }
}
