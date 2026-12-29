//! A recording's name: "2026-12-28 20-14 Whoop.MOV", after the user's aircraft, else after receiver and channel: "2026-12-28 20-14
//! Analog R5.MOV". The goggles' recorder counts, DJI_0005.MOV; the name comes when the recording is over and its times are right.
//!
//! Its sound and its subtitles have the same name, and all that Home knows of it goes with it. A power cut in the middle: what is to be
//! done is noted before anything is, the recording itself comes last on the card, and the next Home ends it.

use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use home_ui::tg;

use crate::clips::{Clip, Now};
use crate::days::moment;
use crate::favourites::Favourites;
use crate::notes;
use crate::previews;
use crate::recorded_by::{RecordedBy, Who};
use crate::recordings::sound_of;
use crate::subtitle;

pub const SUBTITLES: &str = "srt";
/// Letters that FAT, exFAT, Windows or macOS refuse, and the one that parts Home's own notes
const REFUSED: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
/// Bytes of an aircraft's name; a name in Home is shorter (fleet.rs)
const CRAFT: usize = 40;
/// Recordings of one minute with one name
const SAME: usize = 99;
/// "2026-12-28 20-14 "
const DATE: &str = "0000-00-00 00-00 ";
const ROOM: u64 = 4096;
/// So long the others wait for a card that was pulled in the middle
const CARD_IS_BACK: Duration = Duration::from_secs(24 * 3600);

/// Nothing at its ends that a system would take away; no letters that one refuses
fn clean(name: &str) -> String {
    let mended: String = name.chars().map(|c| if REFUSED.contains(&c) || c.is_control() { '-' } else { c }).collect();
    let ends = |c: char| c == '.' || c.is_whitespace();
    let end = (0..=CRAFT.min(mended.len())).rev().find(|i| mended.is_char_boundary(*i)).unwrap_or(0);
    mended[..end].trim_matches(ends).into()
}

/// "2026-12-28 20-14 Whoop". `None`: the clock was not set
pub fn stem(began: i64, who: &Who) -> Option<String> {
    let at = moment(began)?;
    let craft = Some(clean(&who.name)).filter(|n| !n.is_empty());
    let name = craft.unwrap_or_else(|| clean(&format!("{} {}", who.receiver(), who.channel)));
    let (day, time) = (at.day, at.time().replace(':', "-"));
    (!name.is_empty()).then(|| format!("{:04}-{:02}-{:02} {time} {name}", day.year, day.month, day.day))
}

/// Whether Home may have given this name: "2026-12-28 20-14 Whoop"
pub fn is_ours(stem: &str) -> bool {
    let bytes = stem.as_bytes();
    let fits = |(a, b): (&u8, u8)| if b == b'0' { a.is_ascii_digit() } else { *a == b };
    bytes.len() > DATE.len() && bytes.iter().zip(DATE.bytes()).all(fits)
}

/// None that anything in the folder has, whatever it is and however it is written: a card does not tell small from large letters
fn free(folder: &Path, stem: &str) -> io::Result<Option<String>> {
    let mut there = Vec::new();
    for entry in fs::read_dir(folder)? {
        there.push(PathBuf::from(entry?.file_name()).file_stem().unwrap_or_default().to_string_lossy().to_lowercase());
    }
    let mut names = (1..=SAME).map(|n| if n == 1 { stem.to_owned() } else { format!("{stem} {n}") });
    Ok(names.find(|name| !there.contains(&name.to_lowercase())))
}

/// What is being done: written before anything is
#[derive(Clone, Debug, PartialEq, Eq)]
struct Job {
    /// Below the card's folder, as in `Clip`
    from: PathBuf,
    to: PathBuf,
    when: i64,
    bytes: i64,
}

impl Job {
    fn text(&self) -> Option<String> {
        let (from, to) = (self.from.to_str()?, self.to.to_str()?);
        Some(format!("from={from}\nto={to}\nwhen={}\nbytes={}\nend=1\n", self.when, self.bytes))
    }

    fn parse(text: &str) -> Option<Self> {
        let field = |key: &str| notes::field(text, key);
        field("end")?;
        // below the card's folder, and nowhere else; an aircraft may be called "A..B"
        let is_below = |p: &PathBuf| p.file_name().is_some() && p.components().all(|c| matches!(c, Component::Normal(_)));
        let path = |key: &str| field(key).map(PathBuf::from).filter(is_below);
        Some(Self { from: path("from")?, to: path("to")?, when: field("when")?.parse().ok()?, bytes: field("bytes")?.parse().ok()? })
    }

    fn clip(&self, name: &Path) -> Clip {
        Clip { name: name.into(), when: self.when, bytes: self.bytes, parts: 0 }
    }
}

/// Everything that knows a recording by its name
pub struct Known<'a> {
    pub by: &'a mut RecordedBy,
    pub favourites: &'a mut Favourites,
    pub previews: &'a Path,
}

fn is_there(file: &Path) -> bool {
    fs::symlink_metadata(file).is_ok()
}

fn sync(folder: Option<&Path>) -> io::Result<()> {
    folder.map_or(Ok(()), |f| File::open(f)?.sync_all())
}

/// Whether the card can do that is not known. Without it a power cut may leave the steps in any order: `on_the_card` ends each of them
fn try_sync(folder: Option<&Path>) {
    if let Err(e) = sync(folder) {
        tg::log('W', &format!("a power cut now may leave a recording with two names: {e}"));
    }
}

/// Never over one that is there
fn move_to(from: &Path, to: &Path) -> io::Result<()> {
    if is_there(to) {
        Err(ErrorKind::AlreadyExists.into())
    } else {
        fs::rename(from, to)
    }
}

/// On the card: what lies beside it first, itself last. Whatever is done already is left out
fn on_the_card(card: &Path, job: &Job) -> io::Result<()> {
    let (from, to) = (job.clip(&job.from).file(card, 1), job.clip(&job.to).file(card, 1));
    if is_there(&to) && is_there(&from) {
        // a new one that the recorder called the same, with its own sound
        return Ok(());
    }
    let srt = Some(from.with_extension(SUBTITLES)).filter(|f| is_there(f));
    for beside in sound_of(&from).into_iter().chain(srt) {
        let end = beside.extension().unwrap_or_default().to_owned();
        match move_to(&beside, &to.with_extension(end)) {
            // the card has it twice after a power cut: the others need not wait for that
            Err(e) if e.kind() == ErrorKind::AlreadyExists => tg::log('W', "a recording's sound or subtitles are there with both names"),
            done => done?,
        }
    }
    try_sync(to.parent());
    if is_there(&from) {
        move_to(&from, &to)?;
    }
    try_sync(to.parent());
    Ok(())
}

fn in_the_lists(known: &mut Known, job: &Job) -> io::Result<()> {
    let (was, is) = (job.clip(&job.from), job.clip(&job.to));
    known.favourites.is_named(&was, &job.to).map_err(io::Error::other)?;
    match fs::rename(previews::file(known.previews, &was), previews::file(known.previews, &is)) {
        // there is none, or it is made again
        Err(e) if e.kind() != ErrorKind::NotFound => tg::log('W', &format!("a small picture is lost: {e}")),
        _ => {}
    }
    known.by.is_named(&job.from, job.bytes, &job.to)
}

fn end(note: &Path, card: &Path, known: &mut Known, job: &Job) -> io::Result<()> {
    on_the_card(card, job)?;
    in_the_lists(known, job)?;
    fs::remove_file(note)
}

/// What a power cut has left half done. Whether the way is free: not while its card is somewhere else
pub fn finish(note: &Path, card: &Path, known: &mut Known) -> io::Result<bool> {
    let Some(text) = notes::read(note, ROOM) else { return Ok(true) };
    let Some(job) = Job::parse(&text) else {
        // it was cut short itself, so nothing was done yet
        return fs::remove_file(note).map(|()| true);
    };
    let there = |name: &Path| matches!(job.clip(name).now(card), Now::There(c) if c.bytes == job.bytes);
    match (there(&job.from), there(&job.to)) {
        (false, false) if !is_given_up(note) => return Ok(false),
        (false, false) => tg::log('W', "a recording that was to get a name did not come back: the others go on"),
        // the card has it twice after a power cut, or something else has that name by now: both stay as they are
        (true, _) if is_there(&job.clip(&job.to).file(card, 1)) => {
            tg::log('W', "a recording keeps its name: there is one of the new name");
            known.by.is_named(&job.from, job.bytes, &job.from)?;
        }
        _ => return end(note, card, known, &job).map(|()| true),
    }
    fs::remove_file(note).map(|()| true)
}

/// Its recording was deleted, or the card is not coming back. A note from the future: the clock was wrong, and nobody knows how old it is
fn is_given_up(note: &Path) -> bool {
    let age = fs::metadata(note).and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok());
    age.is_none_or(|age| age >= CARD_IS_BACK)
}

/// Gives `clip` its name; `srt`: its subtitles. The new name, or none: then it keeps the one it has
pub fn give(note: &Path, card: &Path, known: &mut Known, clip: &Clip, stem: &str, srt: Option<&str>) -> io::Result<Option<PathBuf>> {
    let file = clip.file(card, 1);
    let folder = file.parent().ok_or(ErrorKind::NotFound)?;
    if clip.now(card) != Now::There(clip.clone()) {
        return Err(io::Error::other("recording has changed"));
    }
    let Some(stem) = free(folder, stem)? else {
        known.by.is_named(&clip.name, clip.bytes, &clip.name)?;
        return Ok(None);
    };
    let end_of = clip.name.extension().unwrap_or_default().to_string_lossy();
    let job = Job { from: clip.name.clone(), to: clip.name.with_file_name(format!("{stem}.{end_of}")), when: clip.when, bytes: clip.bytes };
    if let Some(text) = srt.filter(|_| !is_there(&file.with_extension(SUBTITLES))) {
        // the recording matters more
        if let Err(e) = subtitle::store(&file.with_extension(SUBTITLES), text) {
            tg::log('W', &format!("a recording gets no subtitles: {e}"));
        }
    }
    store(note, &job.text().ok_or(ErrorKind::InvalidData)?)?;
    end(note, card, known, &job)?;
    Ok(Some(job.to))
}

/// On the storage before anything is done on the card
fn store(note: &Path, text: &str) -> io::Result<()> {
    notes::store(note, text)?;
    File::open(note)?.sync_all()?;
    sync(note.parent())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movie::{Movie, State};
    use crate::testing::Folder;

    const NOW: i64 = 1_800_000_000;
    const OLD: &str = "100MEDIA/DJI_0005.MOV";
    const NEW: &str = "100MEDIA/2026-12-28 20-14 Whoop.MOV";
    const NAMED: [&str; 3] = ["2026-12-28 20-14 Whoop.MOV", "2026-12-28 20-14 Whoop.WAV", "2026-12-28 20-14 Whoop.srt"];

    fn who(name: &str) -> Who {
        Who { engine: "analog".into(), channel: "R5".into(), name: name.into() }
    }

    fn whole(_: usize) -> Movie {
        Movie { state: State::Good, made: 7, ms: 20_000, ..Movie::default() }
    }

    struct World {
        root: Folder,
        by: RecordedBy,
        favourites: Favourites,
        clip: Clip,
    }

    /// One recording with its sound and its small picture, a favourite, that waits for its name
    fn world(name: &str) -> World {
        let root = Folder::new(name);
        root.put("DCIM/100MEDIA/DJI_0005.MOV", "video", NOW + 60);
        root.put("DCIM/100MEDIA/DJI_0005.WAV", "sound", NOW + 60);
        let clip = Clip { name: OLD.into(), when: NOW + 60, bytes: 5, parts: 0 };
        root.put("previews/x", "", 1);
        fs::write(previews::file(&root.path("previews"), &clip), "small").unwrap();
        let mut by = RecordedBy::load(root.path("by"));
        by.gives_names(NOW).unwrap();
        by.begins(who("Whoop"), &[], NOW).unwrap();
        by.collect(std::slice::from_ref(&clip), whole).unwrap();
        let mut favourites = Favourites::load(root.path("favourites"));
        favourites.turn(&root.path("DCIM"), &clip, NOW + 600).unwrap();
        World { root, by, favourites, clip }
    }

    impl World {
        /// Home was started again
        fn again(&mut self) -> io::Result<bool> {
            self.by = RecordedBy::load(self.root.path("by"));
            self.favourites = Favourites::load(self.root.path("favourites"));
            let (card, note, previews) = (self.root.path("DCIM"), self.root.path("naming"), self.root.path("previews"));
            finish(&note, &card, &mut Known { by: &mut self.by, favourites: &mut self.favourites, previews: &previews })
        }

        fn give(&mut self, stem: &str, srt: Option<&str>) -> io::Result<Option<PathBuf>> {
            let (card, note, previews) = (self.root.path("DCIM"), self.root.path("naming"), self.root.path("previews"));
            give(&note, &card, &mut Known { by: &mut self.by, favourites: &mut self.favourites, previews: &previews }, &self.clip, stem, srt)
        }

        fn files(&self) -> Vec<String> {
            let all = fs::read_dir(self.root.path("DCIM/100MEDIA")).unwrap();
            let mut all: Vec<_> = all.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            all.sort();
            all
        }

        fn all_follow(&self) {
            let c = Clip { name: NEW.into(), ..self.clip.clone() };
            assert_eq!(self.by.said(&c, &whole(0)).as_deref(), Some("Whoop, Analog"));
            assert!(self.favourites.has(&c) && self.favourites.count() == 1);
            assert_eq!(fs::read_to_string(previews::file(&self.root.path("previews"), &c)).unwrap(), "small");
            assert!(!self.root.path("naming").exists() && !self.by.waits());
        }
    }

    #[test]
    fn names() {
        let at = moment(NOW).unwrap();
        let date = format!("{:04}-{:02}-{:02} {} ", at.day.year, at.day.month, at.day.day, at.time().replace(':', "-"));
        let after = |name: &str| stem(NOW, &who(name)).unwrap().strip_prefix(&date).unwrap().to_owned();
        assert_eq!(["Whoop", "", "A/B: \"5\"|", " .x. ", "..", "Käfer 2"].map(after), ["Whoop", "Analog R5", "A-B- -5--", "x", "Analog R5", "Käfer 2"]);
        assert_eq!(after(&"ä".repeat(30)), "ä".repeat(20));
        assert_eq!(stem(5, &who("Whoop")), None);
        assert!(is_ours(&stem(NOW, &who("x")).unwrap()));
        for no in ["DJI_0001", "2026-12-28 20-14 ", "2026-12-28 20:14 x", "holiday 2026-12-28 20-14 x", ""] {
            assert!(!is_ours(no), "{no}");
        }
    }

    #[test]
    fn all_that_belongs_to_it() {
        let mut w = world("naming");
        assert_eq!(w.give("2026-12-28 20-14 Whoop", Some("text")).unwrap(), Some(NEW.into()));
        assert_eq!(w.files(), NAMED);
        w.all_follow();
        assert!(w.again().unwrap());
        w.all_follow();
    }

    #[test]
    fn the_same_minute_twice() {
        let mut w = world("naming-same");
        w.root.put("DCIM/100MEDIA/2026-12-28 20-14 whoop.mp4", "x", 1);
        w.root.put("DCIM/100MEDIA/2026-12-28 20-14 Whoop 2.srt", "x", 1);
        assert_eq!(w.give("2026-12-28 20-14 Whoop", None).unwrap(), Some("100MEDIA/2026-12-28 20-14 Whoop 3.MOV".into()));
    }

    /// The power goes after each step that is written; then Home starts again
    #[test]
    fn a_power_cut_in_the_middle() {
        for steps in 0..=5 {
            let mut w = world(&format!("naming-cut-{steps}"));
            let job = Job { from: OLD.into(), to: NEW.into(), when: NOW + 60, bytes: 5 };
            subtitle::store(&w.root.path("DCIM/100MEDIA/DJI_0005.srt"), "text").unwrap();
            let folder = w.root.path("DCIM/100MEDIA");
            store(&w.root.path("naming"), &job.text().unwrap()).unwrap();
            for (_, end) in (0..steps).zip(["WAV", "srt", "MOV"]) {
                fs::rename(folder.join(format!("DJI_0005.{end}")), folder.join(format!("2026-12-28 20-14 Whoop.{end}"))).unwrap();
            }
            if steps > 3 {
                w.favourites.is_named(&w.clip, Path::new(NEW)).unwrap();
            }
            if steps > 4 {
                w.by.is_named(Path::new(OLD), 5, Path::new(NEW)).unwrap();
            }
            assert!(w.again().unwrap(), "{steps}");
            assert_eq!(w.files(), NAMED, "{steps}");
            w.all_follow();
        }
    }

    #[test]
    fn a_note_that_was_cut_short() {
        let mut w = world("naming-note");
        fs::write(w.root.path("naming"), "from=100MEDIA/DJI_0005.MOV\nto=100MED").unwrap();
        assert!(w.again().unwrap() && !w.root.path("naming").exists());
        assert_eq!(w.files(), ["DJI_0005.MOV", "DJI_0005.WAV"]);
        assert!(w.by.waits());
    }

    /// The card is pulled in the middle, and another one is there: nothing is done on that one, also not with one of the same name
    #[test]
    fn another_card() {
        let mut w = world("naming-card");
        let job = Job { from: OLD.into(), to: NEW.into(), when: NOW + 60, bytes: 77 };
        store(&w.root.path("naming"), &job.text().unwrap()).unwrap();
        assert!(!w.again().unwrap() && w.root.path("naming").exists());
        assert_eq!(w.files(), ["DJI_0005.MOV", "DJI_0005.WAV"]);
    }

    /// The card came back without what was asked for: the video has its name, the sound and the subtitles do not
    #[test]
    fn a_power_cut_in_the_wrong_order() {
        let mut w = world("naming-order");
        let folder = w.root.path("DCIM/100MEDIA");
        subtitle::store(&folder.join("DJI_0005.srt"), "text").unwrap();
        let job = Job { from: OLD.into(), to: NEW.into(), when: NOW + 60, bytes: 5 };
        store(&w.root.path("naming"), &job.text().unwrap()).unwrap();
        fs::rename(folder.join("DJI_0005.MOV"), folder.join("2026-12-28 20-14 Whoop.MOV")).unwrap();
        assert!(w.again().unwrap());
        assert_eq!(w.files(), NAMED);
        w.all_follow();
    }

    /// The recorder has made another one of the first name since: that one and its sound stay
    #[test]
    fn a_new_one_of_the_first_name() {
        let mut w = world("naming-new");
        let folder = w.root.path("DCIM/100MEDIA");
        let job = Job { from: OLD.into(), to: NEW.into(), when: NOW + 60, bytes: 5 };
        store(&w.root.path("naming"), &job.text().unwrap()).unwrap();
        fs::rename(folder.join("DJI_0005.MOV"), folder.join("2026-12-28 20-14 Whoop.MOV")).unwrap();
        w.root.put("DCIM/100MEDIA/DJI_0005.MOV", "another", NOW + 900);
        assert!(w.again().unwrap());
        assert_eq!(w.files(), ["2026-12-28 20-14 Whoop.MOV", "DJI_0005.MOV", "DJI_0005.WAV"]);
        w.all_follow();
    }

    #[test]
    fn the_card_has_it_twice() {
        let mut w = world("naming-twice");
        let job = Job { from: OLD.into(), to: NEW.into(), when: NOW + 60, bytes: 5 };
        store(&w.root.path("naming"), &job.text().unwrap()).unwrap();
        w.root.put("DCIM/100MEDIA/2026-12-28 20-14 Whoop.MOV", "video", NOW + 60);
        assert!(w.again().unwrap());
        assert!(!w.root.path("naming").exists() && !w.by.waits(), "the others get theirs");
        assert_eq!(w.files().len(), 3);
    }

    #[test]
    fn the_card_has_its_sound_twice() {
        let mut w = world("naming-sound-twice");
        let job = Job { from: OLD.into(), to: NEW.into(), when: NOW + 60, bytes: 5 };
        store(&w.root.path("naming"), &job.text().unwrap()).unwrap();
        w.root.put("DCIM/100MEDIA/2026-12-28 20-14 Whoop.WAV", "sound", NOW + 60);
        assert!(w.again().unwrap());
        assert_eq!(w.files(), ["2026-12-28 20-14 Whoop.MOV", "2026-12-28 20-14 Whoop.WAV", "DJI_0005.WAV"]);
        w.all_follow();
    }

    #[test]
    fn a_card_that_does_not_come_back() {
        let mut w = world("naming-gone");
        let job = Job { from: "100MEDIA/DJI_0077.MOV".into(), to: NEW.into(), when: NOW, bytes: 77 };
        let note = w.root.path("naming");
        store(&note, &job.text().unwrap()).unwrap();
        assert!(!w.again().unwrap() && note.exists());
        let long_ago = std::time::SystemTime::now() - CARD_IS_BACK;
        File::options().write(true).open(&note).unwrap().set_modified(long_ago).unwrap();
        assert!(w.again().unwrap() && !note.exists());
        assert_eq!(w.files(), ["DJI_0005.MOV", "DJI_0005.WAV"]);
    }

    #[test]
    fn where_a_note_may_lead() {
        let job = |to: &str| Job { from: OLD.into(), to: to.into(), when: 1, bytes: 2 };
        let good = job("100MEDIA/2026-12-28 20-14 A..B.MOV");
        assert_eq!(Job::parse(&good.text().unwrap()), Some(good));
        for no in ["../x.MOV", "100MEDIA/../../x.MOV", "/data/x.MOV", ""] {
            assert_eq!(Job::parse(&job(no).text().unwrap()), None, "{no}");
        }
    }

    #[test]
    fn it_is_another_one_by_now() {
        let mut w = world("naming-other");
        w.root.put("DCIM/100MEDIA/DJI_0005.MOV", "longer", NOW + 70);
        assert!(w.give("2026-12-28 20-14 Whoop", None).is_err());
        assert_eq!(w.files(), ["DJI_0005.MOV", "DJI_0005.WAV"]);
    }
}
