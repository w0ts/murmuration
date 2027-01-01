//! Which recordings have a position, in the subtitles next to them (subtitle.rs, or DJI's own) or in the video: the web page says so where
//! everybody may download them. What counts is what is on the card, not the setting: older ones keep theirs. What nobody has looked at
//! yet, and what is not known, counts as if it had one.
//!
//! DJI writes the position of an aircraft into its videos, in a track of its own or elsewhere, and no look at the head of a file says
//! surely that there is none. So a video has none only when a receiver of ours had the radio, and there is only picture and sound in it.

use std::collections::HashMap;
use std::fs::{self, File, Metadata};
use std::io::{self, BufRead, BufReader, ErrorKind, Read};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use crate::clips::Clip;
use crate::movie::{self, State};
use crate::naming::SUBTITLES;
use crate::recorded_by::Received;
use crate::subtitle::MOST_BYTES;

/// Of one look: a flight may begin meanwhile
const FILES_AT_ONCE: usize = 40;
const BYTES_AT_ONCE: u64 = 2 * 1024 * 1024;
/// A longer line is no subtitle, and is read in pieces
const LINE: u64 = 4096;
/// A position has so many decimals or more, a battery one
const DECIMALS: usize = 4;

/// Subtitles as they were read. A lossless recording gets them later and keeps its name, so they are known by themselves
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mark {
    bytes: u64,
    when: (i64, i64),
}

/// The recording itself, by its head
#[derive(Clone, Copy, Debug)]
enum Inside {
    /// With pictures only
    Pictures,
    /// Picture and sound. When it was made, as `Movie::made`
    Film(u32),
    /// More than that, or it cannot be read
    Other,
}

#[derive(Clone, Copy, Debug)]
struct Seen {
    /// `None`: it has no subtitles
    file: Option<Mark>,
    in_subtitles: bool,
    inside: Inside,
    has_position: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Positions(HashMap<Clip, Seen>);

impl Positions {
    /// Whether it is certain that none of these has one
    pub fn none_in(&self, list: &[Clip]) -> bool {
        list.iter().all(|c| self.0.get(c).is_some_and(|seen| !seen.has_position))
    }

    /// Whether nobody has looked at some of these
    pub fn lacks_some(&self, list: &[Clip]) -> bool {
        list.iter().any(|c| !self.0.contains_key(c))
    }

    /// One without subtitles has got some now: which one is seen by the next look
    pub fn some_come(&mut self) {
        self.0.retain(|_, seen| seen.file.is_some());
    }

    /// The card was somewhere else
    pub fn forget(&mut self) {
        self.0.clear();
    }

    /// Reads the card: never on the page's thread, and not during a flight. What is too much for one look stays unknown until the next
    pub fn look(&mut self, card: &Path, list: &[Clip], received: &Received) {
        let was = std::mem::take(&mut self.0);
        let (mut files, mut bytes) = (0, 0);
        for clip in list {
            let path = clip.file(card, 1).with_extension(SUBTITLES);
            let about = fs::symlink_metadata(&path);
            let is_there = !about.as_ref().is_err_and(|why| why.kind() == ErrorKind::NotFound);
            if !is_there && fs::symlink_metadata(clip.file(card, 1)).is_err() {
                // the card is somewhere else: that says nothing of the subtitles
                continue;
            }
            let mark = about.ok().filter(Metadata::is_file).map(|m| Mark { bytes: m.len(), when: (m.mtime(), m.mtime_nsec()) });
            let before = was.get(clip);
            let (in_subtitles, inside) = match before.filter(|seen| seen.file == mark) {
                Some(seen) => (seen.in_subtitles, seen.inside),
                None if files >= FILES_AT_ONCE || bytes >= BYTES_AT_ONCE => continue,
                None => {
                    (files, bytes) = (files + 1, bytes + mark.map_or(0, |of| of.bytes));
                    // what is there and no file says nothing of itself
                    let in_subtitles = mark.map_or(is_there, |of| of.bytes > MOST_BYTES || has_position(&path).unwrap_or(true));
                    (in_subtitles, before.map_or_else(|| inside(card, clip), |seen| seen.inside))
                }
            };
            // whose it is may be noted later
            let in_itself = match inside {
                Inside::Pictures => false,
                Inside::Film(made) => !clip.is_beside() && !received.has(clip, made),
                Inside::Other => true,
            };
            self.0.insert(clip.clone(), Seen { file: mark, in_subtitles, inside, has_position: in_subtitles || in_itself });
        }
    }
}

/// Some hundred bytes are read
fn inside(card: &Path, clip: &Clip) -> Inside {
    if clip.parts > 0 {
        return Inside::Pictures;
    }
    let movie = movie::read(&clip.file(card, 1));
    if movie.data || matches!(movie.state, State::Unknown | State::Broken | State::Recording) {
        Inside::Other
    } else {
        Inside::Film(movie.made)
    }
}

/// Reads until the first one
fn has_position(path: &Path) -> io::Result<bool> {
    let (mut file, mut line) = (BufReader::new(File::open(path)?), Vec::new());
    while file.by_ref().take(LINE).read_until(b'\n', &mut line)? > 0 {
        if says_position(&line) {
            return Ok(true);
        }
        line.clear();
    }
    Ok(false)
}

/// "12.500000, 7.250000", or DJI's "[latitude: 12.500000]". One number is enough: the line may be cut short
fn says_position(line: &[u8]) -> bool {
    let is_of_number = |b: &u8| b.is_ascii_digit() || *b == b'.';
    line.split(|b| !is_of_number(b)).filter_map(|word| std::str::from_utf8(word).ok()?.split_once('.')).any(|(whole, decimals)| {
        let is_number = !whole.is_empty() && decimals.bytes().all(|b| b.is_ascii_digit());
        // without a fix DJI writes zeros
        is_number && decimals.len() >= DECIMALS && [whole, decimals].concat().bytes().any(|b| b != b'0')
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clips;
    use crate::movie::tests::film;
    use crate::recorded_by::{RecordedBy, Who};
    use crate::testing::Folder;

    const PLACED: &str = "1\n00:00:00,000 --> 00:00:01,000\n20:14:05  HDZero R1  15.8 V  12.500000, -7.250000\n\n";
    const BARE: &str = "1\n00:00:00,000 --> 00:00:01,000\n20:14:05  HDZero R1  15.8 V\n\n";

    fn list(root: &Folder) -> Vec<Clip> {
        clips::load(&root.path("DCIM")).list
    }

    fn ours() -> Vec<u8> {
        film(b"avc1", 1920, 1080, b"soun")
    }

    fn who(engine: &str) -> Who {
        Who { engine: engine.into(), ..Who::default() }
    }

    /// Notes that all of these were made with `engine`
    fn made_with(engine: &str, root: &Folder, list: &[Clip]) -> RecordedBy {
        let mut by = RecordedBy::load(root.path("by"));
        list.iter().for_each(|c| by.is_made_of(who(engine), c, &c.movie(&root.path("DCIM"))).unwrap());
        by
    }

    /// Of a new look at the whole card
    fn none(p: &mut Positions, root: &Folder) -> bool {
        let list = list(root);
        p.look(&root.path("DCIM"), &list, &made_with("analog", root, &list).received());
        assert!(!p.lacks_some(&list));
        p.none_in(&list)
    }

    #[test]
    fn an_old_one_counts_until_it_is_deleted() {
        let (root, mut p) = (Folder::new("positions-old"), Positions::default());
        root.put("DCIM/100MEDIA/A.MOV", ours(), 1000);
        root.put("DCIM/100MEDIA/B.MOV", ours(), 2000);
        root.put("DCIM/100MEDIA/B.srt", BARE, 2000);
        assert!(!p.none_in(&list(&root)), "nobody has looked");
        assert!(none(&mut p, &root));
        root.put("DCIM/100MEDIA/C.MOV", ours(), 3000);
        root.put("DCIM/100MEDIA/C.srt", PLACED, 3000);
        assert!(!p.none_in(&list(&root)) && p.lacks_some(&list(&root)), "a new one");
        assert!(!none(&mut p, &root));
        fs::remove_file(root.path("DCIM/100MEDIA/C.MOV")).unwrap();
        assert!(p.none_in(&list(&root)), "its subtitles alone are not on the web page");
        assert!(none(&mut p, &root) && Positions::default().none_in(&[]));
    }

    #[test]
    fn a_lossless_one_gets_them_later() {
        let (root, mut p) = (Folder::new("positions-later"), Positions::default());
        root.put("DCIM/A.MOV", ours(), 1000);
        root.put("DCIM/B.MOV", ours(), 1000);
        root.put("DCIM/B.srt", BARE, 1000);
        assert!(none(&mut p, &root));
        p.some_come();
        assert!(!p.none_in(&list(&root)), "it is not known which one");
        root.put("DCIM/A.srt", PLACED, 5000);
        assert!(!none(&mut p, &root));
        // as long as before, but another time
        root.put("DCIM/A.srt", PLACED.replace("12.500000, -7.250000", "                    "), 6000);
        assert!(none(&mut p, &root));
    }

    #[test]
    fn a_later_look_sees_them_without_a_word() {
        let (root, mut p) = (Folder::new("positions-seen"), Positions::default());
        root.put("DCIM/A.MOV", ours(), 1000);
        assert!(none(&mut p, &root));
        root.put("DCIM/A.srt", PLACED, 5000);
        assert!(!none(&mut p, &root));
    }

    #[test]
    fn empty_or_broken_ones() {
        let is = |text: &[u8]| {
            let (root, mut p) = (Folder::new("positions-broken"), Positions::default());
            root.put("DCIM/A.MOV", ours(), 1000);
            root.put("DCIM/A.srt", text, 1000);
            !none(&mut p, &root)
        };
        assert!(!is(b"") && !is(b"\xff\xfe\0..\n.\n1.2.34567\n") && !is(BARE.as_bytes()));
        assert!(is(b"\xff\xfe 12.500000, 7.2"), "cut short");
        assert!(is(&[&[b'x'; 10_000][..], b"\n", PLACED.as_bytes()].concat()));
        let djis = |n: &str| format!("SrtCnt : 1\n[iso : 100] [fnum: 2.8] [latitude: {n}] [longitude: {n}] [rel_alt: 1.300]\n");
        assert!(is(djis("12.500000").as_bytes()) && !is(djis("0.000000").as_bytes()));
    }

    #[test]
    fn what_cannot_be_read_counts() {
        let (root, mut p) = (Folder::new("positions-long"), Positions::default());
        root.put("DCIM/A.MOV", ours(), 1000);
        root.put("DCIM/A.srt", "", 1000);
        File::options().write(true).open(root.path("DCIM/A.srt")).unwrap().set_len(MOST_BYTES + 1).unwrap();
        assert!(!none(&mut p, &root), "longer than any of Home");
        fs::remove_file(root.path("DCIM/A.srt")).unwrap();
        fs::create_dir(root.path("DCIM/A.srt")).unwrap();
        assert!(!none(&mut p, &root));
    }

    #[test]
    fn a_video_of_djis_counts() {
        let (root, mut p) = (Folder::new("positions-djis"), Positions::default());
        root.put("DCIM/100MEDIA/DJI_0001.MOV", ours(), 1000);
        let list = list(&root);
        let mut none = |by: &RecordedBy| {
            p.look(&root.path("DCIM"), &list, &by.received());
            assert!(!p.lacks_some(&list));
            p.none_in(&list)
        };
        assert!(!none(&RecordedBy::default()), "nobody knows whose it is");
        assert!(!none(&made_with("none", &root, &list)), "DJI's own link");
        let mut by = made_with("fpvos", &root, &list);
        assert!(none(&by), "noted a moment later");
        by.is_made_of(who("none"), &list[0], &list[0].movie(&root.path("DCIM"))).unwrap();
        assert!(!none(&by), "the last note counts");
    }

    #[test]
    fn only_picture_and_sound_are_known() {
        let is = |name: &str, bytes: &[u8]| {
            let (root, mut p) = (Folder::new("positions-inside"), Positions::default());
            fs::create_dir_all(root.path("DCIM")).unwrap();
            root.put(name, bytes, 1000);
            !none(&mut p, &root)
        };
        let of = |other: &[u8; 4]| film(b"avc1", 1920, 1080, other);
        assert!(!is("DCIM/A.MOV", &of(b"soun")) && is("DCIM/A.MOV", &of(b"meta")) && is("DCIM/A.MP4", &of(b"text")));
        assert!(is("DCIM/A.MOV", b"x"), "it cannot be read");
        assert!(!is("DCIM/A.mov", &of(b"soun")) && is("DCIM/A.mov", &of(b"meta")));
    }

    #[test]
    fn a_card_that_is_away_says_nothing() {
        let (root, mut p) = (Folder::new("positions-away"), Positions::default());
        root.put("DCIM/A.MOV", ours(), 1000);
        root.put("DCIM/A.srt", PLACED, 1000);
        let list = list(&root);
        p.look(&root.path("AWAY"), &list, &Received::default());
        assert!(p.lacks_some(&list) && !p.none_in(&list));
    }

    #[test]
    fn many_take_more_than_one_look() {
        let (root, mut p) = (Folder::new("positions-many"), Positions::default());
        for i in 0..=FILES_AT_ONCE {
            root.put(&format!("DCIM/{i}.MOV"), ours(), 1000);
            root.put(&format!("DCIM/{i}.srt"), BARE, 1000);
        }
        let list = list(&root);
        p.look(&root.path("DCIM"), &list, &Received::default());
        assert!(p.lacks_some(&list) && !p.none_in(&list));
        assert!(none(&mut p, &root));
    }
}
