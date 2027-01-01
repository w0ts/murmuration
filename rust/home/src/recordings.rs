//! One of the recordings, and the question before it is deleted. All of them, and playing one, are other pages.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use home_ui::{tg, Key};

use crate::clips::{is_recorded, Clip, Now};
use crate::favourites::Favourites;
use crate::kit::WARN;
use crate::movie::{self, Movie, State};
use crate::naming;
use crate::previews::{self, Small};
use crate::recorded_by::RecordedBy;
use crate::rows::{Page, Row};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    One(usize),
    Sure(usize),
}

/// A normal video is being made of a lossless recording
#[derive(Clone, Copy, Debug)]
pub struct Making<'a> {
    /// The recording's name
    pub of: &'a Path,
    pub percent: i32,
    /// Seconds, when they are known
    pub left: Option<i32>,
    /// The goggles are too hot for it now
    pub waits: bool,
    /// It was told to end
    pub ends: bool,
}

/// What the page shows
#[derive(Clone)]
pub struct Card<'a> {
    pub folder: &'a Path,
    pub clips: &'a [Clip],
    pub total: usize,
    /// One for each clip
    pub movies: &'a [Movie],
    /// Which aircraft or receiver they are of
    pub by: Option<&'a RecordedBy>,
    pub favourites: Option<&'a Favourites>,
    pub making: Option<Making<'a>>,
    /// HDZero makes a normal video of a lossless one, and is not in what is loaded
    pub no_maker: bool,
    /// One for each clip, or none at all
    pub pictures: &'a [Rc<Small>],
    /// Why there are no more of them, when it lasts
    pub waits: Option<&'a str>,
    /// Where they are kept
    pub previews: &'a Path,
    /// Certainly none of all that are on the card has a position next to it (positions.rs)
    pub no_positions: bool,
}

impl Default for Card<'_> {
    fn default() -> Self {
        Self {
            folder: Path::new(""),
            clips: &[],
            total: 0,
            movies: &[],
            by: None,
            favourites: None,
            making: None,
            no_maker: false,
            pictures: &[],
            waits: None,
            previews: Path::new(""),
            no_positions: false,
        }
    }
}

impl<'a> Card<'a> {
    /// "Whoop, Analog"; `None`: nobody knows
    pub fn said(&self, i: usize) -> Option<String> {
        self.by?.said(self.clips.get(i)?, self.movies.get(i)?)
    }

    pub fn is_favourite(&self, i: usize) -> bool {
        self.favourites.zip(self.clips.get(i)).is_some_and(|(f, c)| f.has(c))
    }

    fn making_of(&self, c: &Clip) -> Option<Making<'a>> {
        self.making.filter(|m| m.of == c.name)
    }
}

/// What the user wants
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wish {
    Play(usize),
    Open(usize),
    AskDelete(usize),
    /// A favourite, or not any more
    Favourite(usize),
    Share,
    Leave,
    /// Begin a normal video of it, or end the one that is being made
    Make(usize),
    /// The same without the on-screen data
    MakeBare(usize),
    /// The user said yes. `press` only says so: it is asked for each picture of the page, too (press_word.rs)
    Delete(usize),
}

const PLAY: i32 = 1;
const MAKE: i32 = 2;
pub(crate) const SHARE: i32 = 3;
const DELETE: i32 = 4;
const KEEP: i32 = 5;
const GONE: i32 = 6;
const BARE: i32 = 7;
const FAVOURITE: i32 = 8;

fn row(id: i32, label: &'static str, help: &'static str) -> Row<'static> {
    Row { id, label: Some(label.into()), help: help.into(), ..Row::default() }
}

/// Its length, or that it does not play
fn with_length<'a>(row: Row<'a>, m: &Movie) -> Row<'a> {
    match m.state {
        State::Unknown => row,
        State::Good => Row { value: movie::time(m.ms).into(), ..row },
        State::Recording => row.value(movie::RECORDING),
        _ => Row { value: "Not playable".into(), color: Some(WARN), ..row },
    }
}

pub fn page<'a>(card: &Card<'a>, view: View) -> Page<'a> {
    let there = |i: usize| card.clips.get(i).zip(card.movies.get(i));
    match view {
        View::One(i) => there(i).map_or_else(missing, |(c, m)| one(card, i, c, m)),
        View::Sure(i) => there(i).map_or_else(missing, |(c, _)| sure(card, i, c)),
    }
}

fn missing<'a>() -> Page<'a> {
    Page::new("Recording", "Not on the SD card")
}

fn one<'a>(card: &Card<'a>, i: usize, c: &Clip, m: &Movie) -> Page<'a> {
    let mut page = Page::new(card.said(i).unwrap_or_else(|| "Recording".into()), format!("{}. {}. {}", c.about(), m.about(), c.title()));
    page.rows.push(with_length(row(PLAY, "Play", "").state(m.why()), m));
    if c.parts == 0 {
        page.rows.push(row(SHARE, "Share in a browser", "Same Wi-Fi. Without lossless recordings"));
    } else if m.state == State::Good && !card.no_maker {
        let making = card.making_of(c);
        page.rows.push(make_row(making));
        if making.is_none() {
            page.rows.push(row(BARE, "Export without OSD", "New file. Original kept"));
        }
    }
    page.rows.push(row(DELETE, "Delete", "Permanent"));
    page.rows.push(if card.is_favourite(i) {
        row(FAVOURITE, "Remove favourite", "Auto-delete allowed again")
    } else {
        row(FAVOURITE, "Favourite", "Never auto-deleted")
    });
    page
}

fn make_row(making: Option<Making>) -> Row<'static> {
    let Some(m) = making else {
        return row(MAKE, "Export as MP4", "Phone and computer playback. Original kept");
    };
    let state = match m.left {
        _ if m.ends => "Cancelling".into(),
        _ if m.waits => "Paused: high temperature".into(),
        None => "Calculating time left".into(),
        Some(..60) => "Less than a minute left".into(),
        Some(s) => format!("About {} min left", (s + 30) / 60).into(),
    };
    Row { state, value: format!("{}%", m.percent).into(), part: Some(m.percent), ..row(MAKE, "Cancel export", "") }
}

fn sure(card: &Card, i: usize, c: &Clip) -> Page<'static> {
    let end = if c.parts > 1 {
        format!("{} files. Cannot be undone.", c.parts)
    } else if c.parts == 0 && sound_of(&c.file(card.folder, 1)).is_some() {
        "Audio file included. Cannot be undone.".into()
    } else {
        "Cannot be undone.".into()
    };
    let mut page = Page::new("Delete this recording?", format!("{}{}. {end}", card.said(i).map_or(String::new(), |who| format!("{who}, ")), c.about()));
    page.rows = vec![row(KEEP, "Cancel", ""), row(GONE, "Delete", "")];
    page
}

/// `id`: of the row in focus
pub fn press(view: View, id: i32, key: Key) -> Option<Wish> {
    match (view, key, id) {
        (View::One(i), Key::Ok, PLAY) => Some(Wish::Play(i)),
        (View::One(i), Key::Ok, MAKE) => Some(Wish::Make(i)),
        (View::One(i), Key::Ok, BARE) => Some(Wish::MakeBare(i)),
        (View::One(_), Key::Ok, SHARE) => Some(Wish::Share),
        (View::One(i), Key::Ok, DELETE) => Some(Wish::AskDelete(i)),
        (View::One(i), Key::Ok, FAVOURITE) => Some(Wish::Favourite(i)),
        (View::Sure(_), Key::Ok, KEEP) => Some(Wish::Leave),
        (View::Sure(i), Key::Ok, GONE) => Some(Wish::Delete(i)),
        _ => None,
    }
}

/// All that lies next to a recording and belongs to it: its sound, its subtitles
pub fn beside(folder: &Path, clip: &Clip) -> Vec<PathBuf> {
    let video = clip.file(folder, 1);
    let srt = video.with_extension(naming::SUBTITLES);
    // what is called like a lossless one is not its sound
    let sound = sound_of(&video).filter(|_| clip.parts == 0);
    sound.into_iter().chain(fs::symlink_metadata(&srt).is_ok_and(|m| m.is_file()).then_some(srt)).collect()
}

/// An analog recording has its sound next to it, with the same name
pub fn sound_of(video: &Path) -> Option<PathBuf> {
    ["WAV", "wav"].iter().map(|end| video.with_extension(end)).find(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_file()))
}

pub const MISSING: &str = "Not on the SD card";

/// What deleting needs to know
pub struct Of<'a> {
    pub folder: &'a Path,
    pub previews: &'a Path,
    /// The recording that a normal video is being made of
    pub making: Option<&'a Path>,
}

/// The recording that was asked about; `None`: it is not in the list any more. What to say, and whether its pages are left: it is gone.
/// It takes the favourites to change them: no page has them so, and none can delete while it is drawn
pub fn delete(of: &Of, clip: Option<&Clip>, favourites: &mut Favourites) -> (String, bool) {
    delete_by(of, clip, favourites, |file| fs::remove_file(file))
}

fn delete_by(of: &Of, clip: Option<&Clip>, favourites: &mut Favourites, remove: impl Fn(&Path) -> io::Result<()>) -> (String, bool) {
    let Some(clip) = clip else { return (MISSING.into(), true) };
    let is_whole = match remove_files(of, clip, remove) {
        Ok(is_whole) => is_whole,
        Err(why) => return (why.into(), why == MISSING),
    };
    if let Err(why) = favourites.forget(clip) {
        tg::log('W', &format!("the mark of a deleted favourite stays: {why}"));
    }
    if is_whole {
        tg::log('I', "a recording is deleted: confirmed on its page");
        ("Recording deleted".into(), true)
    } else {
        tg::log('W', "a recording is deleted: confirmed on its page. Its audio or subtitle file stays");
        ("Video deleted. Audio or subtitle file remains".into(), true)
    }
}

/// The file that was shown, and no other: the card may have been changed meanwhile. Whether all that belongs to it went, too; or why the
/// recording is still there
fn remove_files(card: &Of, clip: &Clip, remove: impl Fn(&Path) -> io::Result<()>) -> Result<bool, &'static str> {
    let on = match clip.now(card.folder) {
        Now::There(on) => on,
        Now::Gone => return Err(MISSING),
        Now::NoFile => return Err("Not deleted: not a recording"),
    };
    if card.making == Some(&*clip.name) {
        return Err("Not deleted: export running");
    }
    if is_recorded(on.when) {
        return Err("Not deleted: recording in progress");
    }
    if on != *clip {
        return Err(MISSING); // another one has its name
    }
    let others = beside(card.folder, clip);
    // one that stays behind shows nothing, and goes with the oldest
    let _ = previews::forget(card.previews, clip);
    // the first file last, so that what is left stays in the list
    for part in (1..=clip.parts.max(1)).rev() {
        remove(&clip.file(card.folder, part)).map_err(|e| match e.kind() {
            ErrorKind::ReadOnlyFilesystem | ErrorKind::PermissionDenied => "Not deleted: SD card locked",
            _ => "Not deleted: SD card error",
        })?;
    }
    let left = others.iter().filter(|f| remove(f).is_err()).count();
    Ok(left == 0)
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::clips;
    use crate::testing::Folder;

    fn on_card(folder: &Path, making: Option<Making>, then: impl FnOnce(&Card)) {
        let all = clips::load(folder);
        let good = Movie { state: State::Good, ms: 61_000, ..Movie::default() };
        then(&Card { folder, clips: &all.list, total: all.total, movies: &vec![good; all.list.len()], making, ..Card::default() });
    }

    fn deleted(card: &Card, i: usize) -> (String, bool) {
        assert_eq!(press(View::Sure(i), GONE, Key::Ok), Some(Wish::Delete(i)));
        let of = Of { folder: card.folder, previews: card.previews, making: card.making.map(|m| m.of) };
        delete(&of, card.clips.get(i), &mut Favourites::default())
    }

    #[test]
    fn a_video_and_its_sound_go() {
        let root = Folder::new("delete");
        root.put("A.MOV", "x", 1000);
        root.put("A.wav", "x", 1000);
        root.put("A.srt", "x", 1000);
        root.put("B.wav", "x", 1000);
        on_card(root.as_ref(), None, |card| {
            let own = root.path("own");
            let picture = previews::file(&own, &card.clips[0]);
            fs::create_dir(&own).and_then(|()| fs::write(&picture, "x")).unwrap();
            let card = &Card { previews: &own, ..card.clone() };
            assert!(page(card, View::Sure(0)).note.contains("Audio file included"));
            assert_eq!(deleted(card, 0), ("Recording deleted".into(), true));
            assert!(!picture.exists());
            assert_eq!(deleted(card, 0), (MISSING.into(), true));
        });
        assert!(!root.path("A.wav").exists() && !root.path("A.srt").exists() && root.path("B.wav").exists());
    }

    /// The foot of the page says what a press would do, and it is asked for each picture
    #[test]
    fn a_look_at_the_question_deletes_nothing() {
        let root = Folder::new("look");
        root.put("A.MOV", "x", 1000);
        on_card(root.as_ref(), None, |card| {
            let h = crate::home::Home { card: card.clone(), ..Default::default() };
            let nav = crate::home::Nav { place: crate::home::Place::ClipDelete, sel: 1, ..Default::default() };
            assert_eq!(crate::list::tells(&h, &nav).1, "Delete");
        });
        assert!(root.path("A.MOV").exists());
    }

    #[test]
    fn what_changed_stays() {
        let root = Folder::new("changed");
        root.put("A.MOV", "x", 1000);
        on_card(root.as_ref(), None, |card| {
            root.put("A.MOV", "xy", 1000);
            assert_eq!(deleted(card, 0), (MISSING.into(), true));
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
            root.put("A.MOV", "xyz", now);
            assert_eq!(deleted(card, 0), ("Not deleted: recording in progress".into(), false));
        });
        assert!(root.path("A.MOV").exists());
    }

    /// The video is gone: its page is left and its mark goes, as when nothing remains
    #[test]
    fn a_file_beside_it_that_stays() {
        let root = Folder::new("beside");
        root.put("DCIM/A.MOV", "x", 1000);
        root.put("DCIM/A.srt", "x", 1000);
        on_card(&root.path("DCIM"), None, |card| {
            let mut favourites = Favourites::load(root.path("favourites"));
            favourites.turn(card.folder, &card.clips[0], 9000).unwrap();
            let refuses = |file: &Path| if file.ends_with("A.srt") { Err(ErrorKind::PermissionDenied.into()) } else { fs::remove_file(file) };
            let of = Of { folder: card.folder, previews: card.previews, making: None };
            let said = delete_by(&of, card.clips.first(), &mut favourites, refuses);
            assert_eq!((said, favourites.count()), (("Video deleted. Audio or subtitle file remains".into(), true), 0));
        });
        assert!(!root.path("DCIM/A.MOV").exists() && root.path("DCIM/A.srt").exists());
    }

    #[test]
    fn a_lossless_one() {
        let root = Folder::new("lossless");
        root.put("OpenOFDM/OFDM_1.cells", "x", 1000);
        root.put("OpenOFDM/OFDM_1_2.cells", "x", 1000);
        root.put("OpenOFDM/OFDM_1.wav", "x", 1000);
        let making = Making { of: Path::new("OpenOFDM/OFDM_1.cells"), percent: 40, left: Some(100), waits: false, ends: false };
        on_card(&root.path("DCIM"), Some(making), |card| {
            let one = page(card, View::One(0));
            let labels: Vec<_> = one.rows.iter().filter_map(|r| r.label.as_deref()).collect();
            assert_eq!(labels, ["Play", "Cancel export", "Delete", "Favourite"]);
            assert_eq!((&*one.rows[1].state, one.rows[1].part), ("About 2 min left", Some(40)));
            assert_eq!(deleted(card, 0), ("Not deleted: export running".into(), false));
        });
        on_card(&root.path("DCIM"), None, |card| {
            let one = page(card, View::One(0));
            let labels: Vec<_> = one.rows.iter().filter_map(|r| r.label.as_deref()).collect();
            assert_eq!(labels, ["Play", "Export as MP4", "Export without OSD", "Delete", "Favourite"]);
            assert_eq!(press(View::One(0), one.rows[2].id, Key::Ok), Some(Wish::MakeBare(0)));
            assert!(page(card, View::Sure(0)).note.contains("2 files"));
            assert!(deleted(card, 0).1);
        });
        assert!(!root.path("OpenOFDM/OFDM_1_2.cells").exists() && root.path("OpenOFDM/OFDM_1.wav").exists());
    }
}
