//! What a drone's radio wants of Home, as the service ELRS Backpack writes it down (os/plugins/BACKPACK.md): another channel, a
//! recording. And what became of it, for the service's page. No clock, no rules: those are in the app.
//!
//!   run/radio/backpack.channel, backpack.record              the service: boot= pid= seq= ... end=1
//!   run/radio/backpack.arm                                   the service: boot= pid= armed=<1|0|-1> at= end=1
//!   run/radio/backpack.channel.said, backpack.record.said    Home: boot= seq= said=

use std::path::{Path, PathBuf};

use crate::auto_record::{Word, DOUBT_MS, UP_MS};
use crate::channels::Source;
use crate::notes::{field, of_boot, read, store};

const FILE: u64 = 255;
/// The service shows no more
const SAID: usize = 80;
/// "R1", as a radio has it
const NAME: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Channel,
    Record,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Want {
    Channel {
        mhz: i32,
        name: String,
        /// By its name in run/radio/want: the receiver that ran when it was said
        receiver: String,
        ask: bool,
    },
    Record(bool),
}

/// One of the two, and how far it was read
#[derive(Debug)]
pub struct Wishes {
    what: What,
    folder: PathBuf,
    boot: String,
    last: u64,
}

impl Wishes {
    /// What a Home before this one has answered is not done again
    pub fn new(what: What, folder: PathBuf, boot: &str) -> Self {
        let mut it = Self { what, folder, boot: boot.into(), last: 0 };
        it.last = read(&it.file(".said"), FILE).and_then(|t| of_boot(&t, boot)?.split('\n').find_map(|l| l.strip_prefix("seq="))?.parse().ok()).unwrap_or(0);
        it
    }

    fn file(&self, end: &str) -> PathBuf {
        let name = if self.what == What::Channel { "channel" } else { "record" };
        self.folder.join(format!("backpack.{name}{end}"))
    }

    /// Each one once
    pub fn next(&mut self, lives: &dyn Fn(i32) -> bool) -> Option<Want> {
        let text = read(&self.file(""), FILE)?;
        let of = |key| field(of_boot(&text, &self.boot)?, key);
        let seq = of("seq")?.parse().ok().filter(|seq| *seq > self.last)?;
        let is_whole = of("end") == Some("1") && of("pid")?.parse().is_ok_and(|pid: i32| pid > 0 && lives(pid));
        if !is_whole {
            return None;
        }
        let want = match self.what {
            What::Record => Want::Record(of("on")? == "1"),
            What::Channel => Want::Channel {
                mhz: of("mhz")?.parse().ok()?,
                name: of("name")?.chars().filter(char::is_ascii_graphic).take(NAME).collect(),
                receiver: of("receiver")?.into(),
                // whatever is not clearly "at once"
                ask: of("ask") != Some("0"),
            },
        };
        self.last = seq;
        Some(want)
    }

    /// To the last one
    pub fn say(&self, what: &str) -> std::io::Result<()> {
        let said = crate::scan::cut(what, SAID);
        store(&self.file(".said"), &format!("boot={}\nseq={}\nsaid={said}\n", self.boot, self.last))
    }
}

/// The clock of its service is Home's: a word from later is none
const AHEAD_MS: i64 = 1000;

/// Whether the aircraft on the radio is armed, by its flight controller. `None`: the service does not listen for a radio's Backpack.
/// `down`: a "disarmed" of that age is a doubt
pub fn telemetry(folder: &Path, boot: &str, now: i64, lives: &dyn Fn(i32) -> bool, down: i64) -> Option<Word> {
    let text = read(&folder.join("backpack.arm"), FILE)?;
    let of = |key| field(of_boot(&text, boot)?, key);
    if of("end") != Some("1") || !of("pid").and_then(|pid| pid.parse().ok()).is_some_and(|pid: i32| pid > 0 && lives(pid)) {
        return None;
    }
    let at: Option<i64> = of("at").and_then(|at| at.parse().ok()).filter(|at| *at > 0);
    let age = at.map_or(i64::MAX, |at| now.saturating_sub(at));
    Some(match of("armed") {
        _ if age < -AHEAD_MS => Word::Nothing,
        Some("1") if age < UP_MS => Word::Armed,
        Some("0") if age < down => Word::Disarmed,
        Some("0" | "1") if age < DOUBT_MS => Word::Doubt,
        _ => Word::Nothing,
    })
}

/// The channel of this receiver with that frequency. Two may have it: the one with the radio's name for it first
pub fn channel_at(source: Source, mhz: i32, name: &str) -> Option<&'static str> {
    let all = || source.about().channels.iter().copied().flatten().filter(|c| c.mhz == mhz);
    all().find(|c| c.label == name).or_else(|| all().next()).map(|c| c.label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auto_record::{DOWN_MS, SURE_MS};
    use crate::testing::Folder;

    #[test]
    fn each_once_and_whole() {
        let d = Folder::new("radio-wish");
        let new = || Wishes::new(What::Channel, d.path(""), "b1");
        let mut w = new();
        let put = |seq: u32, end: &str| {
            let text = format!("boot=b1\npid=7\nseq={seq}\nmhz=5658\nname=R1\nreceiver=analog\nask=0\n{end}");
            std::fs::write(d.path("backpack.channel"), text).unwrap();
        };
        let r1 = Some(Want::Channel { mhz: 5658, name: "R1".into(), receiver: "analog".into(), ask: false });
        assert_eq!(w.next(&|_| true), None);
        put(5, "");
        assert_eq!(w.next(&|_| true), None, "cut short");
        put(5, "end=1\n");
        assert_eq!(w.next(&|_| false), None, "its service is gone");
        assert_eq!((w.next(&|pid| pid == 7), w.next(&|_| true)), (r1.clone(), None));
        w.say("R1 set").unwrap();
        assert_eq!(std::fs::read_to_string(d.path("backpack.channel.said")).unwrap(), "boot=b1\nseq=5\nsaid=R1 set\n");
        assert_eq!(new().next(&|_| true), None, "not by the next Home either");
        put(6, "end=1\n");
        assert_eq!(new().next(&|_| true), r1);
        assert_eq!(Wishes::new(What::Channel, d.path(""), "b2").next(&|_| true), None, "of another start");
    }

    #[test]
    fn a_recording() {
        let d = Folder::new("radio-record");
        let mut w = Wishes::new(What::Record, d.path(""), "b1");
        for (seq, on) in [(1, true), (2, false)] {
            std::fs::write(d.path("backpack.record"), format!("boot=b1\npid=7\nseq={seq}\non={}\nend=1\n", i32::from(on))).unwrap();
            assert_eq!(w.next(&|_| true), Some(Want::Record(on)));
        }
    }

    #[test]
    fn whether_it_is_armed() {
        let d = Folder::new("radio-arm");
        let put = |armed: &str, at: i64, end: &str| std::fs::write(d.path("backpack.arm"), format!("boot=b1\npid=7\narmed={armed}\nat={at}\n{end}")).unwrap();
        let at = |now| telemetry(&d.path(""), "b1", now, &|pid| pid == 7, DOWN_MS);
        let sure = |now| telemetry(&d.path(""), "b1", now, &|pid| pid == 7, SURE_MS);
        let is = |word| Some(word);
        assert_eq!(at(50_000), None, "no service");
        put("-1", 0, "end=1\n");
        assert_eq!(at(50_000), is(Word::Nothing), "nothing said yet");
        put("0", 50_000, "end=1\n");
        assert_eq!(
            [at(50_000), at(53_999), at(54_000)],
            [is(Word::Disarmed), is(Word::Disarmed), is(Word::Doubt)],
            "the telemetry may have ended with the arming"
        );
        assert_eq!([sure(50_999), sure(51_000)], [is(Word::Disarmed), is(Word::Doubt)]);
        assert_eq!([at(50_000 + DOUBT_MS), at(48_000)], [is(Word::Nothing); 2], "of a radio that is off, and from later");
        put("1", 50_000, "end=1\n");
        assert_eq!([at(50_000), at(59_999), at(60_000)], [is(Word::Armed), is(Word::Armed), is(Word::Doubt)]);
        assert_eq!(telemetry(&d.path(""), "b1", 50_000, &|_| false, DOWN_MS), None, "its service is gone");
        assert_eq!(telemetry(&d.path(""), "b2", 50_000, &|_| true, DOWN_MS), None, "of another start");
        put("0", 50_000, "");
        assert_eq!(at(50_000), None, "cut short");
    }

    #[test]
    fn the_receivers_name_for_a_frequency() {
        assert_eq!(channel_at(Source::Analog, 5880, "R7"), Some("R7"));
        assert_eq!(channel_at(Source::Analog, 5880, ""), Some("F8"));
        assert_eq!((channel_at(Source::Hdzero, 5880, "F8"), channel_at(Source::Hdzero, 5865, "A1")), (Some("R7"), None));
        assert_eq!(channel_at(Source::Dji, 5800, ""), None);
    }
}
