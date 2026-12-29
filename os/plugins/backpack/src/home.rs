//! The radio's wishes go to Home: only Home changes a channel or starts a recording. The files are described in
//! `plugins/BACKPACK.md`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::wishes::Wish;

const FOLDER: &str = "data/tinkerglass/run/radio";
/// Home takes a wish within a second or two. A question on screen may take longer; Home says so.
const PATIENCE: Duration = Duration::from_secs(5);

pub struct Home {
    folder: PathBuf,
    boot: String,
    number: u64,
    open: Option<Open>,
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
