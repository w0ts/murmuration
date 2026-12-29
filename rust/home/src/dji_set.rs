//! What can be changed from the panels over a DJI aircraft's picture, and what it is set to. DJI's part does it, inside DJI's own user
//! interface; the two talk with files, a pair for each switch of Home's own settings:
//!
//! - `dji_settings`: brightness and defog of the goggles (preload/dji_ours.h)
//! - `dji_camera`: the aircraft's camera (preload/dji_camera.h)
//! - `dji_link`: DJI's radio, only shown (preload/dji_link.h)
//!
//! A value is what DJI says, never what was asked for. Until it is so the wish is shown as one, and after that time the old value is
//! back with a word about it.

use std::path::{Path, PathBuf};

use crate::notes::{self, field, of_boot};
use crate::scan::number;

pub const SWITCHES: [&str; 3] = ["dji_settings", "dji_camera", "dji_link"];
pub const GOGGLES: usize = 0;
pub const CAMERA: usize = 1;
pub const LINK: usize = 2;
const HAS: [&str; 3] = ["run/radio/dji_has", "run/radio/dji_camera", "run/radio/dji_link"];
const WISH: [&str; 3] = ["run/radio/dji_wish", "run/radio/dji_camera_wish", "run/radio/dji_link_wish"];
const FILE: u64 = 4400;

/// DJI's part takes nothing that is good for longer than 5 s
const GOOD_MS: i64 = 2500;
const BEAT_MS: i64 = 1000;
/// Older: DJI's part has stopped
const OLD_MS: i64 = 2500;
/// An aircraft that has not taken a value by then has refused it
const ANSWER_MS: i64 = 3000;

pub const NOT_BUILT: &str = "Not available yet. DJI radio unchanged";
const MANUAL: &str = "Only in manual exposure";
const BY_HAND: &str = "Channel: automatic (DJI)";
/// What DJI's radio or the picture could lose in flight. Until it is proved on the bench that DJI says "disarmed" reliably: as long as one is linked
pub const ON_GROUND: &str = "Locked while the drone is connected";
const NOT_SAVED: &str = "DJI settings not available";

pub struct Kind {
    pub file: usize,
    key: &'static str,
    pub label: &'static str,
    /// Why it can be locked
    lock: &'static str,
}

const fn kind(file: usize, key: &'static str, label: &'static str, lock: &'static str) -> Kind {
    Kind { file, key, label, lock }
}

/// In the order of the panels
pub const KINDS: [Kind; 14] = [
    kind(GOGGLES, "brightness", "Brightness", ""),
    kind(GOGGLES, "defog", "Defog", ""),
    kind(CAMERA, "mode", "Exposure", "Please wait"),
    kind(CAMERA, "ev", "Correction", "Only in automatic exposure"),
    kind(CAMERA, "iso", "ISO", MANUAL),
    kind(CAMERA, "shutter", "Shutter", MANUAL),
    kind(CAMERA, "wb", "White balance", "Please wait"),
    kind(CAMERA, "eis", "Stabilisation", ON_GROUND),
    kind(CAMERA, "sharp", "Sharpness", "Please wait"),
    kind(LINK, "channel", "Channel", BY_HAND),
    kind(LINK, "choice", "Mode", ON_GROUND),
    kind(LINK, "band", "Band", ON_GROUND),
    kind(LINK, "bandwidth", "Bandwidth", ON_GROUND),
    kind(LINK, "race", "Race mode", ON_GROUND),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// Of KINDS
    pub kind: usize,
    pub names: Vec<String>,
    /// `None`: DJI has a value that is none of them
    pub row: Option<usize>,
    pub locked: Option<&'static str>,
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
    /// DJI's step of the transmit power. There is no wish for it
    pub power: Option<i32>,
    asked: Option<Asked>,
    /// What each was when the panel was opened
    first: Vec<(usize, usize)>,
    beat: i64,
}

fn int(text: &str, key: &str) -> Option<i64> {
    number(field(text, key)?).filter(|(_, rest)| rest.is_empty()).map(|(n, _)| n)
}

/// `None`: the aircraft does not have it, or nobody says it
fn choice(kind: usize, text: &str) -> Option<Choice> {
    let k = &KINDS[kind];
    let row = usize::try_from(int(text, k.key).filter(|n| k.file != GOGGLES || *n >= 0)?).ok();
    let names: Vec<String> = match k.key {
        "brightness" => (1..=7).map(|n| n.to_string()).collect(),
        "defog" => vec!["Off".into(), "On".into()],
        _ => field(text, &format!("{}.all", k.key))?.split('|').map(Into::into).collect(),
    };
    let locked = (int(text, &format!("{}.locked", k.key)) == Some(1)).then_some(k.lock);
    Some(Choice { kind, row: row.filter(|r| *r < names.len()), names, locked })
}

impl DjiSet {
    pub fn new(root: &Path, boot: &str) -> Self {
        // numbers go on, also after another Home
        let last = |name| notes::read(&root.join(name), FILE).and_then(|t| int(&t, "seq")).and_then(|n| u32::try_from(n).ok());
        let seq = WISH.iter().filter_map(last).max().unwrap_or(0);
        Self { root: root.into(), boot: boot.into(), seq, ..Self::default() }
    }

    fn tell(&self, file: usize, wish: &str, now: i64) -> bool {
        let until = now + GOOD_MS;
        let text = format!("boot={}\nopen={until}\nseq={}\nuntil={until}\n{wish}", self.boot, self.seq);
        notes::store(&self.root.join(WISH[file]), &text).is_ok()
    }

    /// `files`: those of the panel that is open and switched on. What there is to say
    pub fn look(&mut self, files: &[usize], now: i64) -> Option<&'static str> {
        if self.asked.is_none() && now >= self.beat {
            self.beat = now + BEAT_MS;
            for file in files.iter().filter(|f| **f != GOGGLES) {
                self.tell(*file, "", now);
            }
        }
        self.power = None;
        let mut tried = None;
        let mut all = Vec::new();
        for file in files {
            let text = notes::read(&self.root.join(HAS[*file]), FILE).unwrap_or_default();
            let Some(text) = of_boot(&text, &self.boot) else { continue };
            if *file != GOGGLES && !int(text, "at").is_some_and(|at| (0..OLD_MS).contains(&(now - at))) {
                continue;
            }
            all.extend((0..KINDS.len()).filter(|i| KINDS[*i].file == *file).filter_map(|i| choice(i, text)));
            if *file == LINK {
                self.power = int(text, "power").and_then(|n| i32::try_from(n).ok());
                tried = int(text, "tried");
            }
        }
        self.choices = all;
        for c in &self.choices {
            if let Some(row) = c.row.filter(|_| !self.first.iter().any(|f| f.0 == c.kind)) {
                self.first.push((c.kind, row));
            }
        }
        self.answer(tried, now)
    }

    fn answer(&mut self, tried: Option<i64>, now: i64) -> Option<&'static str> {
        let asked = self.asked?;
        let is = self.find(asked.kind).and_then(|c| c.row) == Some(asked.row);
        let empty = KINDS[asked.kind].file == LINK && tried == Some(asked.seq.into());
        if !is && !empty && now < asked.until {
            return None;
        }
        self.asked = None;
        match KINDS[asked.kind].file {
            _ if is => None,
            _ if empty => Some(NOT_BUILT),
            GOGGLES => Some("Rejected by goggles"),
            _ => Some("Rejected by drone"),
        }
    }

    pub fn of(&self, file: usize) -> impl Iterator<Item = &Choice> {
        self.choices.iter().filter(move |c| KINDS[c.kind].file == file)
    }

    #[cfg(test)]
    pub fn is_waiting(&self) -> bool {
        self.asked.is_some()
    }

    pub fn find(&self, kind: usize) -> Option<&Choice> {
        self.choices.iter().find(|c| c.kind == kind)
    }

    /// What its tile says, and whether that is only a wish yet
    pub fn shown(&self, c: &Choice) -> (String, bool) {
        let asked = self.asked.filter(|a| a.kind == c.kind);
        let row = asked.map(|a| a.row).or(c.row);
        (row.and_then(|r| c.names.get(r)).map_or("Unknown".into(), Clone::clone), asked.is_some())
    }

    /// Percent of its line, for those that are an amount
    pub fn part(&self, c: &Choice) -> Option<i32> {
        let row = self.asked.filter(|a| a.kind == c.kind).map(|a| a.row).or(c.row)?;
        (c.names.len() > 3).then(|| (row * 100 / (c.names.len() - 1)) as i32)
    }

    /// The one it had when the panel was opened, if that is another one now
    pub fn before(&self, c: &Choice) -> Option<usize> {
        let first = self.first.iter().find(|f| f.0 == c.kind)?.1;
        (Some(first) != c.row && first < c.names.len()).then_some(first)
    }

    pub fn ask(&mut self, kind: usize, row: usize, now: i64) -> Result<(), &'static str> {
        let Some(c) = self.find(kind) else { return Ok(()) };
        if let Some(why) = c.locked {
            return Err(why);
        }
        self.seq = self.seq.wrapping_add(1).max(1);
        self.asked = Some(Asked { kind, row, seq: self.seq, until: now + ANSWER_MS });
        if self.tell(KINDS[kind].file, &format!("{}={row}\n", KINDS[kind].key), now) {
            return Ok(());
        }
        self.asked = None;
        Err(NOT_SAVED)
    }

    /// The next one up or down, to its ends; two go around
    pub fn step(&mut self, kind: usize, up: bool, now: i64) -> Result<(), &'static str> {
        let Some(c) = self.find(kind) else { return Ok(()) };
        if let Some(why) = c.locked {
            return Err(why);
        }
        let last = c.names.len() - 1;
        let next = match self.asked.filter(|a| a.kind == kind).map(|a| a.row).or(c.row) {
            Some(row) if last == 1 => 1 - row,
            Some(row) if up => (row + 1).min(last),
            Some(row) => row.saturating_sub(1),
            None => 0,
        };
        if Some(next) == c.row && self.asked.is_none() {
            return Ok(()); // its end
        }
        self.ask(kind, next, now)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::testing::Folder;

    pub const CAM: &str = "boot=b\nseq=1\nmode=1\nmode.all=Auto|Pro\nev=1\nev.all=-0.3|0|+0.3\nev.locked=1\niso=2\niso.all=100|200|400|800\nat=1000\n";

    fn set(d: &Folder) -> DjiSet {
        std::fs::create_dir_all(d.path("run/radio")).unwrap();
        DjiSet::new(&d.path(""), "b")
    }

    fn at(key: &str) -> usize {
        KINDS.iter().position(|k| k.key == key).unwrap()
    }

    #[test]
    fn a_value_is_what_dji_says() {
        let d = Folder::new("dji-set");
        d.put("run/radio/dji_camera_wish", "seq=41\n", 1);
        let mut s = set(&d);
        d.put(HAS[CAMERA], CAM, 1);
        assert_eq!(s.look(&[CAMERA], 1000), None);
        assert_eq!(s.of(CAMERA).map(|c| (KINDS[c.kind].key, c.row)).collect::<Vec<_>>(), [("mode", Some(1)), ("ev", Some(1)), ("iso", Some(2))]);
        assert_eq!(s.step(at("ev"), true, 1000), Err("Only in automatic exposure"));
        assert_eq!(s.step(at("iso"), true, 1000), Ok(()));
        let wish = notes::read(&d.path(WISH[CAMERA]), FILE).unwrap();
        assert_eq!(wish, "boot=b\nopen=3500\nseq=42\nuntil=3500\niso=3\n");
        assert_eq!(s.shown(s.find(at("iso")).unwrap()), ("800".into(), true));
        // the aircraft takes it
        d.put(HAS[CAMERA], CAM.replace("iso=2", "iso=3").replace("at=1000", "at=1500"), 1);
        assert_eq!((s.look(&[CAMERA], 1500), s.asked.is_none()), (None, true));
        assert_eq!((s.shown(s.find(at("iso")).unwrap()), s.before(s.find(at("iso")).unwrap())), (("800".into(), false), Some(2)));
        // and does not take this one
        assert_eq!(s.step(at("iso"), false, 1500), Ok(()));
        d.put(HAS[CAMERA], CAM.replace("iso=2", "iso=3").replace("at=1000", "at=4500"), 1);
        assert_eq!(s.look(&[CAMERA], 4499), None);
        assert_eq!(s.look(&[CAMERA], 4500), Some("Rejected by drone"));
        assert_eq!(s.shown(s.find(at("iso")).unwrap()), ("800".into(), false));
        // DJI's part stands still
        assert_eq!((s.look(&[CAMERA], 4500 + OLD_MS), s.choices.len()), (None, 0));
    }

    #[test]
    fn only_what_is_open_and_of_this_start() {
        let d = Folder::new("dji-set-goggles");
        let mut s = set(&d);
        d.put(HAS[GOGGLES], "boot=a\nseq=0\nbrightness=3\ndefog=0\n", 1);
        s.look(&[GOGGLES], 1000);
        assert_eq!((s.choices.len(), d.path(WISH[CAMERA]).exists()), (0, false));
        d.put(HAS[GOGGLES], "boot=b\nseq=0\nbrightness=3\ndefog=-1\n", 1);
        s.look(&[GOGGLES], 1000);
        assert_eq!(s.choices.iter().map(|c| s.shown(c).0).collect::<Vec<_>>(), ["4"]);
    }

    #[test]
    fn djis_radio_is_not_changed() {
        let d = Folder::new("dji-set-link");
        let mut s = set(&d);
        let text = "boot=b\nseq=0\ntried=0\nband=0\nband.all=Both|2.4 GHz|5.8 GHz\npower=3\nat=1000\n";
        d.put(HAS[LINK], text, 1);
        s.look(&[LINK], 1000);
        assert_eq!((s.power, s.ask(at("band"), 2, 1000)), (Some(3), Ok(())));
        d.put(HAS[LINK], text.replace("tried=0", "tried=1"), 1);
        assert_eq!((s.look(&[LINK], 1200), s.shown(&s.choices[0]).0), (Some(NOT_BUILT), "Both".into()));
    }
}
