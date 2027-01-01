//! What Home says of DJI's link (`run/radio/dji`, mods/home/preload/dji_say.h), and which loss the user has answered for
//! (`run/radio/answered`, mods/home/ui/ground.h). Home counts how long a loss lasts: then it says `lost=0`.
//!
//! Home says it anew every 2 s, with the time since power-on (`at=`). When it hangs or is gone, an old word may still warn, but
//! not clear: "connected", "armed" and "lost" stay, "nobody is connected" becomes "not known". The same rules in C:
//! forks/tinkerglass/device/sdk/tg_dji.h. [`dji_text`] is how every service reads the file; only the core's
//! guard reads it as it is, because it looks for warnings alone.

use std::fs;
use std::io::ErrorKind;
use std::ops::RangeInclusive;
use std::path::Path;

const SAID: &str = "run/radio/dji";
const ANSWERED: &str = "run/radio/answered";
/// ms, how old a word of this moment may be: a Home that is slow for 5 s is not taken for a dead one. (The clock was read
/// after the file, but it is only good to 10 ms.)
const FRESH: RangeInclusive<i64> = -1000..=10_000;

/// Home's words, to be read anew each time. From an old, cut off or unreadable file only what warns: a line that is missing is
/// "not known". `home`: tinkerglass' data folder. `proc`: `/proc` on the goggles.
pub fn dji_text(home: &Path, proc: &Path) -> String {
    let text = fs::read_to_string(home.join(SAID)).unwrap_or_default();
    weighed(text, since_power_on(proc))
}

/// ms, also those asleep. Setting the goggles' clock does not touch it.
fn since_power_on(proc: &Path) -> Option<i64> {
    let text = fs::read_to_string(proc.join("uptime")).ok()?;
    let (seconds, hundredths) = text.split_whitespace().next()?.split_once('.')?;
    let [seconds, hundredths] = [seconds, hundredths].map(|n| n.parse::<i64>().ok());
    seconds?.checked_mul(1000)?.checked_add(hundredths? * 10)
}

fn weighed(text: String, now: Option<i64>) -> String {
    let at = number(&text, "at").filter(|at| *at > 0 && text.ends_with('\n'));
    let age = now.zip(at).map(|(now, at)| now.saturating_sub(at));
    if age.is_some_and(|age| FRESH.contains(&age)) {
        return text;
    }
    // with their own ends: a first line that is cut off must not look like the whole name of another start
    text.split_inclusive('\n')
        .filter(|line| !clears(line.trim_end()))
        .collect()
}

/// Only a word of this moment may say so.
fn clears(line: &str) -> bool {
    let Some((key, value)) = line.split_once('=') else {
        return false;
    };
    let number = value.parse::<i64>().unwrap_or(-1);
    match key {
        "linked" | "armed" => number != 1,
        "lost" | "aloft" | "owes" => number <= 0,
        "heard" => true,
        _ => false,
    }
}

/// As it was said in this start. What is missing, old or no number is `None`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dji {
    /// The program that said it. When it is gone these are its last words.
    pub pid: Option<u32>,
    /// 1: connected, 0: not, -1: not known.
    pub linked: Option<i64>,
    /// 1: armed. 0: it does not say so, which proves nothing. -1: not known.
    pub armed: Option<i64>,
    /// The number of the loss that is open, 0: none.
    pub lost: Option<i64>,
    /// The same number when its motors were on as the link went, 0: not that anybody knows.
    pub aloft: Option<i64>,
    /// The user has answered for this very loss.
    pub answered: bool,
}

impl Dji {
    /// To be read anew each time. `home`: tinkerglass' data folder. `proc`: `/proc` on the goggles. `boot`: this start's number.
    /// `None`: nothing was said in this start. Said, but cut off, unreadable or too old: it is there, and what cleared is `None`.
    pub fn said(home: &Path, proc: &Path, boot: &str) -> Option<Self> {
        let is_there =
            !matches!(fs::metadata(home.join(SAID)), Err(e) if e.kind() == ErrorKind::NotFound);
        if boot.is_empty() || !is_there {
            return None;
        }
        let said = dji_text(home, proc);
        match said
            .split_once('\n')
            .and_then(|(first, _)| first.strip_prefix("boot="))
        {
            Some(its) if its == boot => {}
            Some(_) => return None,
            None => return Some(Self::default()),
        }
        let lost = number(&said, "lost");
        let answer = of_this_start(&home.join(ANSWERED), boot).and_then(|a| number(&a, "lost"));
        Some(Dji {
            pid: field(&said, "pid").and_then(|pid| pid.parse().ok()),
            linked: number(&said, "linked"),
            armed: number(&said, "armed"),
            lost,
            aloft: number(&said, "aloft"),
            answered: lost.is_some_and(|n| n > 0) && answer == lost,
        })
    }

    /// One was surely armed when it was lost, and nobody has answered for it. Any other loss locks nothing.
    pub fn may_be_flying(&self) -> bool {
        let is = |n: Option<i64>| n.is_some_and(|n| n > 0);
        is(self.lost) && is(self.aloft) && !self.answered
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

    const FREE: &str =
        "boot=abc\npid=5\nlinked=0\narmed=0\nlost=0\nlosses=2\nowes=0\nheard=1\nat=100000\n";

    fn at(text: &str, now: i64) -> String {
        weighed(text.into(), Some(now))
    }

    #[test]
    fn a_word_is_good_for_ten_seconds() {
        for now in [99_990, 100_000, 102_300, 107_300, 110_000] {
            assert_eq!(at(FREE, now), FREE, "Home lives, or was slow for 5 s");
        }
        // it hangs, was killed, or the time is from nowhere
        let old = "boot=abc\npid=5\nlosses=2\nat=100000\n";
        for now in [110_001, 3_600_000, 98_999, 0, i64::MAX, i64::MIN] {
            assert_eq!(at(FREE, now), old, "{now}");
        }
        assert_eq!(weighed(FREE.into(), None), old, "no clock");
        for bad in ["at=0", "at=-5", "at=", "at=x", "at=100000 ", "ta=100000"] {
            let text = FREE.replace("at=100000", bad);
            assert!(!at(&text, 100_000).contains("linked"), "{bad}");
        }
        // the next Home speaks: it does not know yet, and then it does
        let again = "boot=abc\npid=9\nlinked=-1\narmed=-1\nlost=0\nat=120000\n";
        assert_eq!(at(again, 120_100), again);
    }

    #[test]
    fn an_old_word_still_warns() {
        let text = "boot=abc\npid=5\nlinked=1\narmed=1\nlost=3\nlosses=3\nowes=3\nat=100000\n";
        assert_eq!(at(text, 500_000), text);
        let text = "linked=01\narmed=-1\nlost=x\nowes=-1\n";
        assert_eq!(at(text, 500_000), "linked=01\n");
    }

    #[test]
    fn a_file_that_is_cut_off_clears_nothing() {
        for cut in 0..FREE.len() {
            let left = at(&FREE[..cut], 100_000);
            for clears in ["linked=0", "armed=0", "lost=0", "heard=1", "owes=0"] {
                assert!(!left.lines().any(|line| line == clears), "{cut}: {left}");
            }
        }
    }

    /// Setting it does not touch this one: it is what the kernel counts since power-on.
    #[test]
    fn the_clock_is_the_kernels() {
        let proc = std::env::temp_dir().join(format!("tg-uptime-{}", std::process::id()));
        fs::create_dir_all(&proc).unwrap();
        assert_eq!(since_power_on(&proc), None);
        for (text, ms) in [
            ("7.31 20.02\n", Some(7310)),
            ("100.05 1.0\n", Some(100_050)),
            ("7\n", None),
            ("", None),
            ("x.y 1\n", None),
        ] {
            fs::write(proc.join("uptime"), text).unwrap();
            assert_eq!(since_power_on(&proc), ms, "{text}");
        }
        fs::remove_dir_all(proc).unwrap();
    }

    /// `None` would be "nobody has said anything", which allows 5 GHz a minute after power-on.
    #[test]
    fn what_cannot_be_read_was_said_all_the_same() {
        let home = std::env::temp_dir().join(format!("tg-unread-{}", std::process::id()));
        fs::create_dir_all(home.join("run/radio")).unwrap();
        for text in [
            &b""[..],
            b"boo",
            b"boot=ab",
            b"boot=abc",
            b"\xff\xfe\n",
            b"pid=5\nlinked=0\n",
        ] {
            fs::write(home.join(SAID), text).unwrap();
            assert_eq!(
                Dji::said(&home, &home, "abc"),
                Some(Dji::default()),
                "{text:?}"
            );
        }
        fs::write(home.join(SAID), "boot=ab\npid=5\nlinked=0\n").unwrap();
        assert_eq!(Dji::said(&home, &home, "abc"), None, "another start");
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn an_answer_is_good_for_its_own_loss_in_this_start() {
        let home = std::env::temp_dir().join(format!("tg-dji-{}", std::process::id()));
        fs::create_dir_all(home.join("run/radio")).unwrap();
        fs::write(home.join("uptime"), "100.00 1.00\n").unwrap();
        let said = |boot| Dji::said(&home, &home, boot);
        let open = |lost: &str| {
            let text =
                format!("boot=abc\npid=5\nlinked=0\narmed=-1\nlost={lost}\naloft={lost}\nunit=1\nat=100000\n");
            fs::write(home.join(SAID), text).unwrap();
            said("abc").unwrap().may_be_flying()
        };
        assert_eq!(said("abc"), None, "nobody says anything");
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
        assert!(!open("0") && !said("abc").unwrap().answered);
        assert!(!open("-1") && !open("x"), "no loss that is known");
        assert_eq!(said("other"), None);
        assert_eq!(said(""), None, "this start is not known");
        fs::remove_dir_all(home).unwrap();
    }
}
