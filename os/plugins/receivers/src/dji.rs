//! What Home says of DJI's link (`run/radio/dji`, mods/home/preload/dji_say.h), and which loss the user has answered for
//! (`run/radio/answered`, mods/home/ui/ground.h). Home counts how long a loss lasts: then it says `lost=0`. No clock here.

use std::fs;
use std::path::Path;

const SAID: &str = "run/radio/dji";
const ANSWERED: &str = "run/radio/answered";

/// As it was said in this start. What is missing or no number is `None`.
#[derive(Clone, Debug, PartialEq)]
pub struct Dji {
    /// The program that said it. When it is gone these are its last words.
    pub pid: Option<u32>,
    /// 1: connected, 0: not, -1: not known.
    pub linked: Option<i64>,
    /// 1: armed. 0: it does not say so, which proves nothing. -1: not known.
    pub armed: Option<i64>,
    /// The number of the loss that is open, 0: none.
    pub lost: Option<i64>,
    /// The user has answered for this very loss.
    pub answered: bool,
}

impl Dji {
    /// To be read anew each time. `home`: tinkerglass' data folder. `boot`: this start's number. `None`: nothing was said in
    /// this start.
    pub fn said(home: &Path, boot: &str) -> Option<Self> {
        let said = of_this_start(&home.join(SAID), boot)?;
        let lost = number(&said, "lost");
        let answer = of_this_start(&home.join(ANSWERED), boot).and_then(|a| number(&a, "lost"));
        Some(Dji {
            pid: field(&said, "pid").and_then(|pid| pid.parse().ok()),
            linked: number(&said, "linked"),
            armed: number(&said, "armed"),
            lost,
            answered: lost.is_some_and(|n| n > 0) && answer == lost,
        })
    }

    /// One was lost, may be flying, and nobody has answered for it.
    pub fn may_be_flying(&self) -> bool {
        self.lost.is_some_and(|n| n > 0) && !self.answered
    }
}

fn of_this_start(file: &Path, boot: &str) -> Option<String> {
    let text = fs::read_to_string(file).ok()?;
    (!boot.is_empty() && field(&text, "boot") == Some(boot)).then_some(text)
}

fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut all = text.lines().filter_map(|line| line.split_once('='));
    all.find(|(k, _)| *k == key).map(|(_, value)| value)
}

fn number(text: &str, key: &str) -> Option<i64> {
    field(text, key)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_good_for_its_own_loss_in_this_start() {
        let home = std::env::temp_dir().join(format!("tg-dji-{}", std::process::id()));
        fs::create_dir_all(home.join("run/radio")).unwrap();
        let open = |lost: &str| {
            let text = format!("boot=abc\npid=5\nlinked=0\narmed=-1\nlost={lost}\nunit=1\n");
            fs::write(home.join(SAID), text).unwrap();
            Dji::said(&home, "abc").unwrap().may_be_flying()
        };
        assert_eq!(Dji::said(&home, "abc"), None, "nobody says anything");
        assert!(open("2"), "no answer");
        for (answer, still_open) in [
            ("boot=abc\nlost=2\n", false),
            ("boot=abc\nlost=1\n", true),
            ("boot=abc\nlost=3\n", true),
            ("boot=old\nlost=2\n", true),
            ("lost=2\n", true),
            ("boot=abc\nlost=\n", true),
            ("boot=abc\nlost=x\n", true),
            ("boot=abc\n", true),
            ("", true),
        ] {
            fs::write(home.join(ANSWERED), answer).unwrap();
            assert_eq!(open("2"), still_open, "{answer:?}");
        }
        fs::write(home.join(ANSWERED), "boot=abc\nlost=0\n").unwrap();
        assert!(!open("0") && !Dji::said(&home, "abc").unwrap().answered);
        assert!(!open("-1") && !open("x"), "no loss that is known");
        assert_eq!(Dji::said(&home, "other"), None);
        assert_eq!(Dji::said(&home, ""), None, "this start is not known");
        fs::remove_dir_all(home).unwrap();
    }
}
