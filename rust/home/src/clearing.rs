//! Home deletes the oldest recordings by itself, when the card is nearly full and the user has switched that on: which one goes
//! next, how it goes, and the page in Settings. When it may is the app's (clearing.rs there). It deletes for good, so: only
//! what the goggles' recorder made, by its name and place, with its sound. Everything else on the card stays, and where
//! something is not known nothing goes.

use std::fs::{self, File, Metadata};
use std::io::{self, ErrorKind};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use home_ui::{tg, Key};

use crate::cable_card;
use crate::clips::{Clip, Now};
use crate::days::{moment, CLOCK_IS_SET};
use crate::favourites::{Favourites, Mark};
use crate::home::{Home, Wish};
use crate::kit::WARN;
use crate::naming::is_ours;
use crate::recorded_by::RecordedBy;
use crate::recordings::beside;
use crate::rows::{Page, Row};

/// Percent of the card that stay free
pub const FREE: f64 = 10.0;
/// Something on the card was written to so shortly ago: it may still be recorded
const STILL_S: i64 = 120;
/// Of two clocks
const AHEAD_S: i64 = 60;

/// Why nothing is deleted, though the card is nearly full
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It is not known which is the oldest
    Dates,
    /// Something is being recorded: later
    Recording,
    /// Favourites, the newest recording and other files
    NothingLeft,
    /// The card is locked, or does not answer
    Card,
    /// A recording went, and there is not more room than before
    NoGain,
    /// The list of favourites cannot be read or written
    List,
}

impl Why {
    fn said(self) -> &'static str {
        match self {
            Why::Dates => "Paused: wrong date or time",
            Why::Recording => "Paused while recording",
            Why::NothingLeft => "No recordings left to delete",
            Why::Card => "SD card locked or not responding",
            Why::NoGain => "Stopped: SD card error",
            Why::List => "Paused: favourites not writable",
        }
    }
}

pub fn is_nearly_full(left: f64, all: f64) -> bool {
    all > 0.0 && left < all * FREE / 100.0
}

/// "100MEDIA/DJI_0001.MOV", as the goggles' recorder names them, or as Home does afterwards (naming.rs). A drone's card has
/// longer names, and a computer may have put anything there
fn is_the_recorders(name: &Path) -> bool {
    let folder = name.parent().and_then(Path::to_str).unwrap_or_default().as_bytes();
    let in_media = folder.len() == 8 && folder[..3].iter().all(u8::is_ascii_digit) && &folder[3..] == b"MEDIA";
    let stem = name.file_stem().and_then(|f| f.to_str()).unwrap_or_default();
    in_media && (is_numbered(stem) || is_ours(stem)) && name.extension().is_some_and(|end| end.eq_ignore_ascii_case("mov"))
}

fn is_numbered(stem: &str) -> bool {
    stem.strip_prefix("DJI_").is_some_and(|n| n.len() == 4 && n.bytes().all(|b| b.is_ascii_digit()))
}

/// It still has the recorder's number
pub fn is_counted(clip: &Clip) -> bool {
    is_the_recorders(&clip.name) && clip.name.file_stem().and_then(|f| f.to_str()).is_some_and(is_numbered)
}

/// Whether `a` is known to have been made before `b`, without a look at their dates
fn is_before(a: &Clip, b: &Clip, by: &RecordedBy) -> bool {
    if is_counted(a) && is_counted(b) {
        return a.name < b.name;
    }
    by.place(a).zip(by.place(b)).is_some_and(|(a, b)| a < b)
}

/// The one that goes next. `all`: everything on the card, not only what the page lists. `by` knows the order of those with names of
/// Home's. `now`: seconds of the clock
pub fn oldest<'c>(all: &'c [Clip], favourites: &Favourites, by: &RecordedBy, now: i64) -> Result<&'c Clip, Why> {
    if !favourites.is_readable() {
        return Err(Why::List);
    }
    if now < CLOCK_IS_SET || all.iter().any(|c| c.when > now + AHEAD_S) {
        return Err(Why::Dates);
    }
    if all.iter().any(|c| now - c.when < STILL_S) {
        return Err(Why::Recording);
    }
    let age = |c: &&Clip| (c.when, c.name.clone());
    let made: Vec<&Clip> = all.iter().filter(|c| c.parts == 0 && is_the_recorders(&c.name)).collect();
    let newest = made.iter().copied().max_by_key(age);
    let may_go: Vec<&Clip> = made.into_iter().filter(|c| Some(*c) != newest && !favourites.has(c)).collect();
    if may_go.iter().any(|c| c.when < CLOCK_IS_SET) {
        return Err(Why::Dates);
    }
    // one with a name that Home does not know stays: only its date would say that it is old
    let next = may_go.into_iter().filter(|c| is_counted(c) || by.place(c).is_some()).min_by_key(age).ok_or(Why::NothingLeft)?;
    // one that was made earlier has a later date: one of the two dates is wrong
    if all.iter().any(|c| c.when > next.when && is_before(c, next, by)) {
        return Err(Why::Dates);
    }
    Ok(next)
}

fn mark(card: &Path, file: &Path) -> Option<Mark> {
    let about = fs::symlink_metadata(file).ok().filter(Metadata::is_file)?;
    Some(Mark { name: file.strip_prefix(card).ok()?.into(), when: about.mtime(), bytes: about.len() as i64 })
}

/// Notes what goes, before anything does. `clip` as it was looked at: when it is another one by now, nothing goes
pub fn begin(card: &Path, clip: &Clip, favourites: &mut Favourites) -> Result<(), Why> {
    if clip.now(card) != Now::There(clip.clone()) {
        return Err(Why::Card);
    }
    let video = clip.file(card, 1);
    // the video last: what is left when it cannot go on is in the list
    let files = beside(card, clip).into_iter().chain([video]).map(|f| mark(card, &f)).collect::<Option<Vec<_>>>();
    favourites.begin(files.ok_or(Why::Card)?).map_err(|_| Why::List)
}

/// Whether it went. The card was changed, or there is another one of that name: that one stays
fn remove(card: &Path, was: &Mark) -> io::Result<bool> {
    let file = card.join(&was.name);
    match fs::symlink_metadata(&file) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
        Ok(_) if mark(card, &file).as_ref() != Some(was) => Ok(false),
        Ok(_) => fs::remove_file(&file).map(|()| true),
    }
}

/// What was begun goes, also after a power cut in the middle; not when it has become a favourite since. Whether a video went
pub fn finish(card: &Path, favourites: &mut Favourites, now: i64) -> Result<bool, Why> {
    let mut went = false;
    if !favourites.begun().iter().any(|was| favourites.keeps(was)) {
        for was in favourites.begun() {
            went = remove(card, was).map_err(|_| Why::Card)?;
        }
    }
    if let Some(folder) = favourites.begun().last().and_then(|m| m.name.parent()).filter(|_| went) {
        // it went all the same: whether there is more room now has to be asked
        if let Err(e) = File::open(card.join(folder)).and_then(|f| f.sync_all()) {
            tg::log('W', &format!("a power cut now may bring the deleted recording back: {e}"));
        }
    }
    favourites.ended(went.then_some(now)).map_err(|_| Why::List)?;
    Ok(went)
}

// ---- Settings ----

/// What the page shows
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub on: bool,
    pub broken: bool,
    pub favourites: usize,
    pub deleted: u32,
    pub last: i64,
    pub why: Option<Why>,
}

impl Shown {
    pub fn of(f: &Favourites, why: Option<Why>) -> Self {
        let (deleted, last) = f.deleted();
        Self { on: f.clears(), broken: !f.is_readable(), favourites: f.count(), deleted, last, why }
    }
}

const OLDEST: i32 = 1;

pub fn page<'a>(h: &Home) -> Page<'a> {
    let s = &h.clearing;
    let mut page = Page::new("Recordings", "Favourites are never auto-deleted.");
    let on = Row::new(OLDEST, "Auto-delete oldest").value(if s.on { "On" } else { "Off" });
    let on = match s.why.filter(|why| s.on || *why == Why::NoGain) {
        _ if s.broken => on.state("Favourites unreadable. Press: reset. Auto-delete can then remove old favourites").value("Stopped").color(WARN),
        Some(why) => on.state(why.said()).color(WARN),
        None => on.help("Permanent deletion below 10% free space"),
    };
    let last = moment(s.last).map_or(String::new(), |m| format!("Last: {} {}", m.day.short(), m.time()));
    page.rows = cable_card::rows(&h.cable_card);
    page.rows.extend([
        on,
        Row::new(2, "Auto-deleted").state(last).value(if s.deleted == 0 { "None".into() } else { s.deleted.to_string() }),
        Row::new(3, "Favourites").help("Add, remove: hold joystick on recording").value(if s.broken { "Unknown".into() } else { s.favourites.to_string() }),
    ]);
    page
}

/// The oldest go only after a press: Left and Right, on the way along the page, do not switch that on
pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    match (id, key) {
        (OLDEST, Key::Ok) => vec![Wish::Clear(!h.clearing.on)],
        (OLDEST, _) => vec![],
        _ => cable_card::press(&h.cable_card, id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clips;
    use crate::movie::{Movie, State};
    use crate::recorded_by::Who;
    use crate::testing::Folder;

    const NOW: i64 = 1_782_000_000;

    fn clip(name: &str, ago: i64) -> Clip {
        Clip { name: name.into(), when: NOW - ago, bytes: 9, parts: 0 }
    }

    fn none(root: &Folder) -> Favourites {
        Favourites::load(root.path("favourites"))
    }

    fn nobody() -> RecordedBy {
        RecordedBy::default()
    }

    /// Home has renamed `was` to `clip`
    fn known(root: &Folder, all: &[(&str, &Clip)]) -> RecordedBy {
        let line = |(was, c): &(&str, &Clip)| format!("named=100MEDIA/{was}.MOV|{}|7|{}|analog|R5|\n", c.name.display(), c.bytes);
        fs::write(root.path("by"), all.iter().map(line).collect::<String>()).unwrap();
        RecordedBy::load(root.path("by"))
    }

    #[test]
    fn only_the_recorders_own() {
        for good in ["100MEDIA/DJI_0001.MOV", "101MEDIA/DJI_9999.mov", "100MEDIA/2026-12-28 20-14 Whoop 2.MOV"] {
            assert!(is_the_recorders(Path::new(good)), "{good}");
        }
        let others = ["DJI_0001.MOV", "100MEDIA/DJI_0001.JPG", "100MEDIA/DJI_0001.MP4", "100MEDIA/DJI_20261230120000_0001_D.MOV", "holiday/DJI_0001.MOV"];
        for other in others.into_iter().chain([
            "100MEDIA/holiday.MOV",
            "holiday/2026-12-28 20-14 Whoop.MOV",
            "100MEDIA/2026-12-28 Whoop.MOV",
            "OpenOFDM/OFDM_0001.cells",
            "100MEDIA/DJI_00é.MOV",
        ]) {
            assert!(!is_the_recorders(Path::new(other)), "{other}");
        }
    }

    #[test]
    fn which_one() {
        let root = Folder::new("oldest");
        let f = none(&root);
        let all =
            [clip("100MEDIA/DJI_0003.MOV", 1000), clip("100MEDIA/DJI_0002.MOV", 2000), clip("100MEDIA/DJI_0001.MOV", 3000), clip("100MEDIA/old.MOV", 9000)];
        assert_eq!(oldest(&all, &f, &nobody(), NOW), Ok(&all[2]));
        assert_eq!(oldest(&all[..1], &f, &nobody(), NOW), Err(Why::NothingLeft)); // the newest stays
        assert_eq!(oldest(&all[3..], &f, &nobody(), NOW), Err(Why::NothingLeft));
        assert_eq!(oldest(&[], &f, &nobody(), NOW), Err(Why::NothingLeft));
        let with = |c: Clip| all.iter().cloned().chain([c]).collect::<Vec<_>>();
        assert_eq!(oldest(&with(clip("100MEDIA/DJI_0009.MOV", 30)), &f, &nobody(), NOW), Err(Why::Recording));
        assert_eq!(oldest(&with(clip("100MEDIA/DJI_0009.MOV", -9000)), &f, &nobody(), NOW), Err(Why::Dates));
        assert_eq!(oldest(&with(clip("100MEDIA/DJI_0009.MOV", NOW - 5)), &f, &nobody(), NOW), Err(Why::Dates));
        assert_eq!(oldest(&all, &f, &nobody(), 5000), Err(Why::Dates));
        // made while the clock was a year behind
        assert_eq!(oldest(&with(clip("100MEDIA/DJI_0004.MOV", 31_000_000)), &f, &nobody(), NOW), Err(Why::Dates));
        fs::write(root.path("favourites"), "x").unwrap();
        assert_eq!(oldest(&all, &none(&root), &nobody(), NOW), Err(Why::List));
    }

    /// Two recordings and a photo, the older one with its sound, and a favourite that is older still
    fn card(root: &Folder) -> (std::path::PathBuf, Favourites) {
        for (name, ago) in [("DJI_0001.MOV", 9000), ("DJI_0002.MOV", 8000), ("DJI_0002.WAV", 8000), ("DJI_0002.JPG", 8000), ("DJI_0003.MOV", 7000)] {
            root.put(&format!("DCIM/100MEDIA/{name}"), name, NOW - ago);
        }
        let (card, mut f) = (root.path("DCIM"), none(root));
        f.turn(&card, &clips::load(&card).list[2], NOW).unwrap();
        (card, f)
    }

    fn left(card: &Path) -> Vec<String> {
        let mut all: Vec<_> = fs::read_dir(card.join("100MEDIA")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }

    /// A recording with the name that Home gave it is still the oldest, and goes with all that is beside it
    #[test]
    fn one_with_a_name_goes_too() {
        let root = Folder::new("clearing-named");
        for (name, ago) in
            [("2026-06-20 09-00 Whoop.MOV", 9000), ("2026-06-20 09-00 Whoop.WAV", 9000), ("2026-06-20 09-00 Whoop.srt", 9000), ("DJI_0002.MOV", 8000)]
        {
            root.put(&format!("DCIM/100MEDIA/{name}"), "x", NOW - ago);
        }
        let card = root.path("DCIM");
        let mut favourites = none(&root);
        let all = clips::all(&card);
        assert_eq!(oldest(&all, &favourites, &nobody(), NOW), Err(Why::NothingLeft), "Home does not know it");
        let named = all.iter().find(|c| c.title().ends_with("Whoop")).unwrap();
        let next = oldest(&all, &favourites, &known(&root, &[("DJI_0001", named)]), NOW).unwrap();
        assert_eq!(next.title(), "2026-06-20 09-00 Whoop");
        begin(&card, next, &mut favourites).unwrap();
        finish(&card, &mut favourites, NOW).unwrap();
        assert_eq!(fs::read_dir(card.join("100MEDIA")).unwrap().count(), 1);
    }

    /// The clock was a year behind for the last one: it has the oldest date, and is new
    #[test]
    fn a_name_does_not_hide_a_wrong_date() {
        let root = Folder::new("clearing-dates");
        let f = none(&root);
        let named =
            |at: usize, ago: i64| clip(["100MEDIA/2026-06-20 09-00 A.MOV", "100MEDIA/2026-06-20 10-00 A.MOV", "100MEDIA/2025-06-20 11-00 A.MOV"][at], ago);
        let all = [named(0, 3000), named(1, 2000), named(2, 31_000_000)];
        let by = known(&root, &[("DJI_0001", &all[0]), ("DJI_0002", &all[1]), ("DJI_0003", &all[2])]);
        assert_eq!(oldest(&all, &f, &by, NOW), Err(Why::Dates));
        assert_eq!(oldest(&all[..2], &f, &by, NOW), Ok(&all[0]));
        // the others still have the recorder's names, or it has
        let mixed = [clip("100MEDIA/DJI_0001.MOV", 3000), clip("100MEDIA/DJI_0002.MOV", 2000), named(2, 31_000_000)];
        let noted = known(&root, &[("DJI_0001", &mixed[0]), ("DJI_0002", &mixed[1]), ("DJI_0003", &mixed[2])]);
        assert_eq!(oldest(&mixed, &f, &noted, NOW), Err(Why::Dates));
        let mixed = [named(0, 3000), named(1, 2000), clip("100MEDIA/DJI_0003.MOV", 31_000_000)];
        let noted = known(&root, &[("DJI_0001", &mixed[0]), ("DJI_0002", &mixed[1]), ("DJI_0003", &mixed[2])]);
        assert_eq!(oldest(&mixed, &f, &noted, NOW), Err(Why::Dates));
        // Home does not know it: it stays, and the next one goes
        let by = known(&root, &[("DJI_0001", &all[0]), ("DJI_0002", &all[1])]);
        assert_eq!(oldest(&all, &f, &by, NOW), Ok(&all[0]));
    }

    /// Nobody can tell whose the last one is, for its date does not fit; the others have names. It is not the oldest
    #[test]
    fn one_that_nobody_knows_with_a_wrong_date() {
        let root = Folder::new("clearing-nobody");
        let f = none(&root);
        let old = clip("100MEDIA/DJI_0001.MOV", 3000);
        let mut by = RecordedBy::load(root.path("by"));
        by.all_there(std::slice::from_ref(&old)).unwrap();
        let all = [clip("100MEDIA/2026-06-20 09-00 A.MOV", 2000), clip("100MEDIA/2026-06-20 10-00 A.MOV", 1000), clip("100MEDIA/DJI_0002.MOV", 31_000_000)];
        let line = |c: &Clip| format!("named=100MEDIA/DJI_0002.MOV|{}|7|{}|analog|R5|\n", c.name.display(), c.bytes);
        let text = fs::read_to_string(root.path("by")).unwrap() + &line(&all[0]) + &line(&all[1]);
        fs::write(root.path("by"), text).unwrap();
        let mut by = RecordedBy::load(root.path("by"));
        by.all_there(&all).unwrap();
        assert_eq!(oldest(&all, &f, &by, NOW), Err(Why::Dates));
        // the user's older one goes first, as ever
        let with = [&all[..2], &[old]].concat();
        assert_eq!(oldest(&with, &f, &by, NOW), Ok(&with[2]));
    }

    /// The page has only the newest 200 and is looked at first: the older ones still come before them, also before one with a name
    #[test]
    fn more_than_the_page_has() {
        let root = Folder::new("clearing-many");
        let f = none(&root);
        for has_run in [false, true] {
            let _ = fs::remove_file(root.path("by"));
            let mut by = RecordedBy::load(root.path("by"));
            if has_run {
                by.all_there(&[clip("100MEDIA/DJI_0900.MOV", 9000)]).unwrap(); // another card
            }
            let mut all: Vec<Clip> = (1..=250).rev().map(|n| clip(&format!("100MEDIA/DJI_{n:04}.MOV"), 100_000 - i64::from(n) * 100)).collect();
            by.begins(Who { engine: "analog".into(), channel: "R5".into(), name: "A".into() }, &[], NOW - 98_000).unwrap();
            by.goes_on(NOW - 1000);
            by.nobody(NOW - 900).unwrap();
            by.collect(&all[..200], |_| Movie { state: State::Good, made: 7, ms: 1000, ..Movie::default() }).unwrap();
            assert!(by.place(&all[0]).is_some() && by.place(&all[249]).is_none());
            by.all_there(&all).unwrap();
            assert_eq!(oldest(&all, &f, &by, NOW), Ok(&all[249]));
            // the newest gets its name, and the oldest ones are still before it
            let name = Path::new("100MEDIA/2026-06-20 09-00 A.MOV");
            by.is_made_of(Who { engine: "analog".into(), ..Who::default() }, &Clip { name: name.into(), ..all[0].clone() }, &Movie::default()).unwrap();
            all[0].name = name.into();
            assert_eq!(oldest(&all, &f, &by, NOW), Ok(&all[249]));
            assert!(all[1..].iter().all(|c| by.place(c) < by.place(&all[0])));
        }
    }

    /// A Home before this one has given a name already, and knows nothing of the older ones
    #[test]
    fn older_ones_that_were_never_noted() {
        let root = Folder::new("clearing-older");
        let f = none(&root);
        let all = [clip("100MEDIA/2026-06-20 09-00 A.MOV", 1000), clip("100MEDIA/DJI_0002.MOV", 8000), clip("100MEDIA/DJI_0001.MOV", 9000)];
        let mut by = known(&root, &[("DJI_0003", &all[0])]);
        by.all_there(&all).unwrap();
        assert_eq!(oldest(&all, &f, &by, NOW), Ok(&all[2]));
        // from now on it does know: a new one with an old date is not the oldest
        let with = [&all[..], &[clip("100MEDIA/DJI_0003.MOV", 31_000_000)]].concat();
        by.all_there(&with).unwrap();
        assert_eq!(oldest(&with, &f, &by, NOW), Err(Why::Dates));
    }

    /// When all have names, the recorder begins with DJI_0001 again: nothing is wrong with that
    #[test]
    fn the_numbers_begin_again() {
        let root = Folder::new("clearing-again");
        let f = none(&root);
        let of = |name: &str, ago: i64| clip(&format!("100MEDIA/{name}.MOV"), ago);
        let all = [of("2026-06-20 09-00 A", 4000), of("2026-06-20 10-00 A", 3000), of("2026-06-20 11-00 A", 2000), of("DJI_0001", 1000)];
        let by = known(&root, &[("DJI_0001", &all[0]), ("DJI_0002", &all[1]), ("DJI_0001", &all[2])]);
        assert_eq!(oldest(&all, &f, &by, NOW), Ok(&all[0]));
        assert_eq!(oldest(&all[1..], &f, &by, NOW), Ok(&all[1]));
        assert_eq!(oldest(&all[2..], &f, &by, NOW), Ok(&all[2]));
    }

    #[test]
    fn it_goes_with_its_sound() {
        let root = Folder::new("clears");
        let (card, mut f) = card(&root);
        begin(&card, oldest(&clips::all(&card), &f, &nobody(), NOW).unwrap(), &mut f).unwrap();
        // the power goes after the first file
        fs::remove_file(card.join("100MEDIA/DJI_0002.WAV")).unwrap();
        let mut f = none(&root);
        assert_eq!(f.begun().len(), 2);
        assert_eq!(finish(&card, &mut f, NOW), Ok(true));
        assert_eq!(left(&card), ["DJI_0001.MOV", "DJI_0002.JPG", "DJI_0003.MOV"]);
        assert_eq!((f.begun().len(), f.deleted(), f.count()), (0, (1, NOW), 1));
        assert_eq!(oldest(&clips::all(&card), &f, &nobody(), NOW), Err(Why::NothingLeft));
    }

    #[test]
    fn what_was_begun_can_still_be_kept() {
        let root = Folder::new("begun");
        let (card, mut f) = card(&root);
        let goes = clips::all(&card)[1].clone();
        begin(&card, &goes, &mut f).unwrap();
        f.turn(&card, &goes, NOW).unwrap();
        assert_eq!((finish(&card, &mut f, NOW), left(&card).len(), f.deleted().0), (Ok(false), 5, 0));
        f.turn(&card, &goes, NOW).unwrap();
        begin(&card, &goes, &mut f).unwrap();
        f.set_clears(false).unwrap();
        assert!(f.begun().is_empty());
    }

    #[test]
    fn another_card_is_left_alone() {
        let root = Folder::new("other-card");
        let (card, mut f) = card(&root);
        let goes = clips::all(&card)[1].clone();
        begin(&card, &goes, &mut f).unwrap();
        for name in ["DJI_0002.MOV", "DJI_0002.WAV"] {
            root.put(&format!("DCIM/100MEDIA/{name}"), "another", NOW - 8000);
        }
        assert_eq!(finish(&card, &mut f, NOW), Ok(false));
        assert_eq!((left(&card).len(), f.begun().len()), (5, 0));
        assert_eq!(begin(&card, &goes, &mut f), Err(Why::Card));
    }

    #[test]
    fn how_full() {
        assert!(is_nearly_full(9.9, 100.0) && !is_nearly_full(10.0, 100.0) && !is_nearly_full(0.0, 0.0));
    }
}
