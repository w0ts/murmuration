//! What DJI's part does for our Up panel inside DJI's own user interface: brightness, enhanced display and defog of the goggles
//! (preload/dji_ours.h), and what they are set to. The two talk with a pair of files.
//!
//! A value is what DJI says, never what was asked for. Until it is so the wish is shown as one, and after that time the old value is
//! back with a word about it. DJI keeps what is its own: there is no second copy here. Never more than one wish is on its way: DJI may
//! change one after the other. What is pressed meanwhile waits for its turn.

use std::path::{Path, PathBuf};

use crate::notes::{self, field, of_boot};
use crate::scan::number;

const HAS: &str = "run/radio/dji_has";
const WISH: &str = "run/radio/dji_wish";
const FILE: u64 = 4400;

/// DJI's part takes nothing that is good for longer than 5 s
const GOOD_MS: i64 = 2500;
/// What DJI has not taken by then it has refused
const ANSWER_MS: i64 = 3000;

const NOT_SAVED: &str = "DJI settings not available";
pub const NOT_THERE: &str = "Not available";

pub struct Kind {
    key: &'static str,
    pub label: &'static str,
}

/// In the order of the panels
pub const KINDS: [Kind; 3] =
    [Kind { key: "brightness", label: "Brightness" }, Kind { key: "enhanced", label: "Enhanced display" }, Kind { key: "defog", label: "Defog" }];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// Of KINDS
    pub kind: usize,
    pub names: Vec<String>,
    /// `None`: DJI has a value that is none of them
    pub row: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
struct Asked {
    kind: usize,
    row: usize,
    seq: u32,
    until: i64,
}

#[derive(Clone, Debug, Default)]
pub struct DjiSet {
    root: PathBuf,
    boot: String,
    seq: u32,
    pub choices: Vec<Choice>,
    asked: Option<Asked>,
    /// After that one: which, and its row
    next: Vec<(usize, usize)>,
    /// The last wish that DJI's part has looked at
    seen: Option<i64>,
}

fn int(text: &str, key: &str) -> Option<i64> {
    number(field(text, key)?).filter(|(_, rest)| rest.is_empty()).map(|(n, _)| n)
}

/// `None`: these goggles do not have it, or nobody says it
fn choice(kind: usize, text: &str) -> Option<Choice> {
    let k = &KINDS[kind];
    let row = usize::try_from(int(text, k.key)?).ok()?;
    let names: Vec<String> = match k.key {
        "brightness" => (1..=7).map(|n| n.to_string()).collect(),
        _ => vec!["Off".into(), "On".into()],
    };
    Some(Choice { kind, row: Some(row).filter(|r| *r < names.len()), names })
}

impl DjiSet {
    pub fn new(root: &Path, boot: &str) -> Self {
        // numbers go on, also after another Home
        let last = notes::read(&root.join(WISH), FILE).and_then(|t| int(&t, "seq")).and_then(|n| u32::try_from(n).ok());
        Self { root: root.into(), boot: boot.into(), seq: last.unwrap_or(0), ..Self::default() }
    }

    fn tell(&self, wish: &str, now: i64) -> bool {
        let until = now + GOOD_MS;
        let text = format!("boot={}\nopen={until}\nseq={}\nuntil={until}\n{wish}", self.boot, self.seq);
        notes::store(&self.root.join(WISH), &text).is_ok()
    }

    /// `answers`: whether DJI's part does. What there is to say
    pub fn look(&mut self, answers: bool, now: i64) -> Option<&'static str> {
        let text = if answers { notes::read(&self.root.join(HAS), FILE).unwrap_or_default() } else { String::new() };
        let text = of_boot(&text, &self.boot);
        self.choices = text.map(|t| (0..KINDS.len()).filter_map(|i| choice(i, t)).collect()).unwrap_or_default();
        if let Some(text) = text {
            self.seen = int(text, "seq");
        }
        self.answer(now)
    }

    fn answer(&mut self, now: i64) -> Option<&'static str> {
        let asked = self.asked?;
        let there = self.find(asked.kind);
        // so already, before DJI's part has seen the wish: the next one would take its place
        let is = there.is_some_and(|c| c.row == Some(asked.row)) && self.seen == Some(asked.seq.into());
        if !is && now < asked.until {
            return None;
        }
        let is_there = there.is_some();
        self.asked = None;
        let next = std::mem::take(&mut self.next);
        if !is {
            return Some(if is_there { "Rejected by goggles" } else { NOT_THERE });
        }
        let is_so = |(kind, row): &(usize, usize)| self.find(*kind).is_some_and(|c| c.row == Some(*row));
        let i = next.iter().position(|n| !is_so(n))?;
        self.next = next[i + 1..].to_vec();
        self.send(next[i].0, next[i].1, now).err()
    }

    /// Something is on its way
    pub fn is_waiting(&self) -> bool {
        self.asked.is_some()
    }

    pub fn find(&self, kind: usize) -> Option<&Choice> {
        self.choices.iter().find(|c| c.kind == kind)
    }

    /// The newest wish for it that is not true yet
    fn wanted(&self, kind: usize) -> Option<usize> {
        let next = self.next.iter().find(|n| n.0 == kind).map(|n| n.1);
        next.or_else(|| self.asked.filter(|a| a.kind == kind).map(|a| a.row))
    }

    /// What its tile says, and whether that is only a wish yet
    pub fn shown(&self, c: &Choice) -> (String, bool) {
        let wanted = self.wanted(c.kind);
        let row = wanted.or(c.row);
        (row.and_then(|r| c.names.get(r)).map_or("Unknown".into(), Clone::clone), wanted.is_some())
    }

    /// Percent of its line, for those that are an amount
    pub fn part(&self, c: &Choice) -> Option<i32> {
        let row = self.wanted(c.kind).or(c.row)?;
        (c.names.len() > 3).then(|| (row * 100 / (c.names.len() - 1)) as i32)
    }

    pub fn ask(&mut self, kind: usize, row: usize, now: i64) -> Result<(), &'static str> {
        let Some(asked) = self.asked else { return self.send(kind, row, now) };
        let others = self.next.iter().copied().filter(|n| n.0 != kind);
        let own = ((asked.kind, asked.row) != (kind, row)).then_some((kind, row));
        self.next = others.chain(own).collect();
        Ok(())
    }

    fn send(&mut self, kind: usize, row: usize, now: i64) -> Result<(), &'static str> {
        self.seq = self.seq.wrapping_add(1).max(1);
        self.asked = Some(Asked { kind, row, seq: self.seq, until: now + ANSWER_MS });
        if self.tell(&format!("{}={row}\n", KINDS[kind].key), now) {
            return Ok(());
        }
        self.asked = None;
        self.next.clear();
        Err(NOT_SAVED)
    }

    /// The next one up or down, to its ends; two go around
    pub fn step(&mut self, kind: usize, up: bool, now: i64) -> Result<(), &'static str> {
        let Some(c) = self.find(kind) else { return Ok(()) };
        let last = c.names.len() - 1;
        let from = self.wanted(kind).or(c.row);
        let next = match from {
            Some(row) if last == 1 => 1 - row,
            Some(row) if up => (row + 1).min(last),
            Some(row) => row.saturating_sub(1),
            None => 0,
        };
        if Some(next) == from {
            return Ok(()); // its end
        }
        self.ask(kind, next, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    fn set(d: &Folder) -> DjiSet {
        std::fs::create_dir_all(d.path("run/radio")).unwrap();
        DjiSet::new(&d.path(""), "b")
    }

    fn at(key: &str) -> usize {
        KINDS.iter().position(|k| k.key == key).unwrap()
    }

    #[test]
    fn numbers_go_on() {
        let d = Folder::new("dji-set");
        d.put(WISH, "seq=41\n", 1);
        let mut s = set(&d);
        d.put(HAS, "boot=b\nseq=0\nbrightness=4\n", 1);
        assert_eq!((s.look(true, 1000), s.step(0, true, 1000)), (None, Ok(())));
        assert_eq!(notes::read(&d.path(WISH), FILE).unwrap(), "boot=b\nopen=3500\nseq=42\nuntil=3500\nbrightness=5\n");
    }

    #[test]
    fn only_of_this_start() {
        let d = Folder::new("dji-set-goggles");
        let mut s = set(&d);
        d.put(HAS, "boot=a\nseq=0\nbrightness=3\ndefog=0\n", 1);
        s.look(true, 1000);
        assert_eq!((s.choices.len(), d.path(WISH).exists()), (0, false));
        d.put(HAS, "boot=b\nseq=0\nbrightness=3\ndefog=-1\n", 1);
        s.look(true, 1000);
        assert_eq!(s.choices.iter().map(|c| s.shown(c).0).collect::<Vec<_>>(), ["4"]);
    }

    /// Never more than one is on its way, and none is lost: what is pressed meanwhile comes after it, each once
    #[test]
    fn one_wish_after_the_other() {
        let d = Folder::new("dji-set-turns");
        let mut s = set(&d);
        let has = |seq: u32, values: &str| d.put(HAS, &format!("boot=b\nseq={seq}\n{values}"), 1);
        let wish = || {
            let text = notes::read(&d.path(WISH), FILE).unwrap();
            text.split_once("until=").unwrap().1.split_once('\n').unwrap().1.trim().to_owned()
        };
        let [brightness, enhanced, defog] = ["brightness", "enhanced", "defog"].map(at);
        has(0, "brightness=4\nenhanced=0\ndefog=0\n");
        assert_eq!((s.look(true, 0), s.choices.len()), (None, 3));
        assert_eq!((s.step(brightness, true, 0), wish()), (Ok(()), "brightness=5".into()));
        [(brightness, true), (enhanced, true), (defog, true), (defog, true), (brightness, true)]
            .into_iter()
            .for_each(|(kind, up)| s.step(kind, up, 100).unwrap());
        assert_eq!(wish(), "brightness=5");
        let shown = |s: &DjiSet| s.choices.iter().map(|c| s.shown(c)).map(|(is, waits)| format!("{is}{}", if waits { "?" } else { "" })).collect::<Vec<_>>();
        assert_eq!(shown(&s), ["7?", "On?", "Off?"]);
        // it is so by chance, and DJI's part has not looked yet
        has(0, "brightness=5\nenhanced=0\ndefog=0\n");
        assert_eq!((s.look(true, 200), wish()), (None, "brightness=5".into()));
        has(1, "brightness=5\nenhanced=0\ndefog=0\n");
        assert_eq!((s.look(true, 300), wish()), (None, "brightness=6".into()));
        has(2, "brightness=6\nenhanced=0\ndefog=0\n");
        assert_eq!((s.look(true, 400), wish()), (None, "enhanced=1".into()));
        // DJI has set the brightness after it: that is read. Defog is as it was wanted at last
        has(3, "brightness=2\nenhanced=1\ndefog=0\n");
        assert_eq!((s.look(true, 500), s.is_waiting(), shown(&s)), (None, false, ["3", "On", "Off"].map(String::from).to_vec()));
        assert_eq!((s.step(brightness, true, 600), wish()), (Ok(()), "brightness=3".into()));
        has(4, "brightness=6\nenhanced=1\ndefog=0\n");
        assert_eq!((s.look(true, 600), s.look(true, 600 + ANSWER_MS)), (None, Some("Rejected by goggles")));
        assert_eq!((s.step(brightness, true, 5000), s.is_waiting()), (Ok(()), false), "its end");
    }

    #[test]
    fn nobody_answers() {
        let d = Folder::new("dji-set-silent");
        let mut s = set(&d);
        d.put(HAS, "boot=b\nseq=0\nbrightness=4\nenhanced=-1\ndefog=0\n", 1);
        s.look(true, 0);
        let [brightness, enhanced, defog] = ["brightness", "enhanced", "defog"].map(at);
        assert!(s.find(enhanced).is_none(), "not in this version of DJI's part");
        s.step(brightness, true, 0).unwrap();
        s.step(defog, true, 0).unwrap();
        assert_eq!((s.look(true, ANSWER_MS - 1), s.is_waiting()), (None, true));
        assert_eq!((s.look(true, ANSWER_MS), s.is_waiting()), (Some("Rejected by goggles"), false), "and nothing else is sent after it");
        assert_eq!(s.choices.iter().map(|c| s.shown(c)).collect::<Vec<_>>(), [("5".into(), false), ("Off".into(), false)]);
        // it has stopped
        s.step(brightness, true, 5000).unwrap();
        assert_eq!((s.look(false, 5000 + ANSWER_MS), s.choices.len(), s.is_waiting()), (Some(NOT_THERE), 0, false));
    }
}
