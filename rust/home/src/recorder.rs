//! The recorder, as the receiver that runs says it is, and what Home asks of it (radio/radio_rec.h); and the room on the card.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use home_ui::tg;

use crate::notes::{self, field, of_boot};
use crate::scan::{cut, number};

const RECORD: &str = "run/radio/record";
const RECORDING: &str = "run/radio/recording";
/// Why the last recording did not begin, or ended by itself
const WHY: &str = "run/radio/record.why";
/// Such a file is shorter
const FILE: u64 = 199;
const WHY_MOST: usize = 95;
/// HDZero waits for the panel first, Analog for DJI's source
const ANSWER_MS: i64 = 5000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recorder {
    pub root: PathBuf,
    /// Of this start of the goggles
    pub boot: String,
    pub seq: u32,
    /// The receiver says something
    pub known: bool,
    pub on: bool,
    /// And since when, ms
    pub since: i64,
    /// What a press asked for, until it is so
    pub asked: Option<bool>,
    /// No longer than this
    pub until: i64,
    /// Why the last recording did not begin or ended, for who shows it
    pub why: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    None,
    Changed,
    /// What was asked for has not come
    Failed,
}

/// Since when it records; `None`: it does not
fn recording(text: &str, boot: &str, source: &str) -> Option<(bool, i64)> {
    let text = of_boot(text, boot).filter(|t| field(t, "source") == Some(source) && !source.is_empty())?;
    let on = field(text, "on")?.starts_with('1');
    // the last line: a file cut short has none
    let since = number(field(text, "since")?).map_or(0, |(ms, _)| ms);
    Some((on, since))
}

/// The number of the last request in this start of the goggles, also of a Home before this one
fn asked_last(text: &str, boot: &str) -> u32 {
    let seq = of_boot(text, boot).filter(|t| field(t, "source").is_some() && field(t, "on").is_some()).and_then(|t| number(field(t, "seq")?));
    seq.and_then(|(n, _)| u32::try_from(n).ok()).unwrap_or(0)
}

impl Recorder {
    fn load(&self, name: &str) -> String {
        notes::read(&self.root.join(name), FILE).unwrap_or_default()
    }

    /// Told once: then it is no news
    fn look_why(&mut self, source: &str) -> bool {
        let text = self.load(WHY);
        let Some(why) = of_boot(&text, &self.boot).filter(|t| field(t, "source") == Some(source)).and_then(|t| field(t, "why")) else { return false };
        self.why = cut(why, WHY_MOST).into();
        // it stays when the storage cannot be written: then it is told again
        let _ = fs::remove_file(self.root.join(WHY));
        true
    }

    /// Whichever receiver it is
    pub fn somebody_records(&self) -> bool {
        of_boot(&self.load(RECORDING), &self.boot).and_then(|t| field(t, "on")).is_some_and(|on| on.starts_with('1'))
    }

    /// Whether this one records. `None`: its recorder cannot be asked now
    pub fn records(&self, source: &str) -> Option<bool> {
        recording(&self.load(RECORDING), &self.boot, source).map(|(on, _)| on)
    }

    pub fn look(&mut self, source: &str, now: i64) -> News {
        let is = recording(&self.load(RECORDING), &self.boot, source);
        let (known, on, since) = is.map_or((false, false, 0), |(on, since)| (true, on, since));
        let changed = (known, on) != (self.known, self.on) || (on && since != self.since);
        (self.known, self.on, self.since) = (known, on, since);
        let why = self.look_why(source);
        let news = |is: bool| if is { News::Changed } else { News::None };
        let Some(asked) = self.asked else { return news(changed || why) };
        let news = match on == asked {
            false if why => News::Failed,
            true if known => News::Changed,
            _ if now < self.until => return news(changed),
            _ => News::Failed,
        };
        self.asked = None;
        news
    }

    /// A press waits for its answer. Only `look` ends that, and nobody looks once the panel is closed: so no longer than its time
    pub fn waits(&self, now: i64) -> bool {
        self.asked.is_some() && now < self.until
    }

    pub fn ask(&mut self, source: &str, on: bool, now: i64) -> io::Result<()> {
        self.seq = self.seq.max(asked_last(&self.load(RECORD), &self.boot)).wrapping_add(1);
        let text = format!("boot={}\nseq={}\nsource={source}\non={}\n", self.boot, self.seq, i32::from(on));
        notes::store(&self.root.join(RECORD), &text)?;
        self.why.clear();
        (self.asked, self.until) = (Some(on), now + ANSWER_MS);
        Ok(())
    }
}

/// Bytes; `None`: no card. Without one its folder is there all the same, on the goggles' own storage. DCIM, the last part of
/// `folder`, may be missing on a new card
pub fn card_free(folder: &Path) -> Option<i64> {
    let card = folder.parent()?;
    #[cfg(target_os = "android")]
    {
        use std::os::unix::fs::MetadataExt;
        if fs::metadata(card).ok()?.dev() == fs::metadata(card.join("..")).ok()?.dev() {
            return None;
        }
    }
    tg::room(card).map(|r| r.left as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    fn new(name: &str) -> (Folder, Recorder) {
        let d = Folder::new(name);
        fs::create_dir_all(d.path("run/radio")).unwrap();
        let r = Recorder { root: d.path(""), boot: "b1".into(), ..Recorder::default() };
        (d, r)
    }

    #[test]
    fn what_was_asked_for_comes() {
        let (d, mut r) = new("comes");
        assert_eq!((r.look("analog", 0), r.known), (News::None, false));
        d.put(RECORDING, "boot=b1\nsource=analog\non=0\nsince=0\n", 1);
        assert_eq!((r.look("analog", 0), r.known, r.on), (News::Changed, true, false));
        assert_eq!((r.records("analog"), r.records("fpvos")), (Some(false), None));
        d.put(RECORD, "boot=b1\nseq=7\nsource=fpvos\non=1\n", 1);
        r.ask("analog", true, 0).unwrap();
        assert_eq!(notes::read(&d.path(RECORD), 199).unwrap(), "boot=b1\nseq=8\nsource=analog\non=1\n");
        assert_eq!((r.look("analog", 4999), r.asked), (News::None, Some(true)));
        assert_eq!((r.waits(4999), r.waits(5000)), (true, false));
        d.put(RECORDING, "boot=b1\nsource=analog\non=1\nsince=4000\n", 1);
        assert_eq!((r.look("analog", 5001), r.asked, r.on, r.since), (News::Changed, None, true, 4000));
        // another receiver, or another start of the goggles
        assert_eq!((r.look("fpvos", 5001), r.known, r.on), (News::Changed, false, false));
        r.boot = "b2".into();
        assert_eq!((r.look("analog", 5001), r.known), (News::None, false));
    }

    #[test]
    fn it_does_not_come() {
        let (d, mut r) = new("not");
        r.ask("analog", true, 0).unwrap();
        assert_eq!((r.look("analog", 5000), r.asked), (News::Failed, None));
        r.ask("analog", true, 6000).unwrap();
        d.put(WHY, "boot=b1\nsource=analog\nwhy=SD card full\n", 1);
        assert_eq!((r.look("analog", 6001), &*r.why, r.asked), (News::Failed, "SD card full", None));
        assert!(!d.path(WHY).exists());
        // it ended by itself
        d.put(WHY, "boot=b1\nsource=analog\nwhy=x\n", 1);
        assert_eq!((r.look("analog", 6002), &*r.why), (News::Changed, "x"));
    }

    #[test]
    fn nobody_can_be_asked() {
        let mut r = Recorder { root: "/nowhere".into(), ..Recorder::default() };
        assert!(r.ask("analog", true, 0).is_err());
        assert_eq!(r.asked, None);
    }
}
