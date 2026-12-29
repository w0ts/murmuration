//! How often the share looks whether something writes to the card. That goes through the open files of all programs, which costs
//! some percent of the processor each second. With a client it is done at every beat. With none only when the card shows that
//! something was written, and every [`AT_REST`] beats: not every filesystem shows it.

use std::fs::{self, Metadata};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, Instant};

use plugin_airdrop::path::open_folder;
use rustix::fs::fstatvfs;

/// As many beats as the Web page rests (`AT_REST` in plugin-airdrop's serve.rs).
pub const AT_REST: u32 = 10;

/// Folders in the recordings' folder that are looked at. The goggles have a few.
const FOLDERS_MAX: usize = 100;

/// What a recording changes on the card. This costs a few calls to the system.
#[derive(Clone, Debug, PartialEq)]
pub struct Glance {
    card: u64,
    /// When the folder with the recordings and those in it changed: a new file changes the one that it is in.
    changed: Vec<(i64, i64)>,
    /// Free blocks. Some filesystems count them seconds later. `None`: this one does not say.
    free: Option<u64>,
}

impl Glance {
    /// `None`: there is no such folder.
    pub fn at(folder: &Path) -> Option<Self> {
        let open = fs::File::from(open_folder(folder)?);
        let about = open.metadata().ok()?;
        // links are not followed: they lead elsewhere
        let below = fs::read_dir(folder)
            .ok()?
            .flatten()
            .filter_map(|one| one.metadata().ok())
            .filter(Metadata::is_dir)
            .take(FOLDERS_MAX);
        let changed = |about: &Metadata| (about.mtime(), about.mtime_nsec());
        Some(Glance {
            card: about.dev(),
            changed: [changed(&about)]
                .into_iter()
                .chain(below.map(|one| changed(&one)))
                .collect(),
            free: fstatvfs(&open).ok().map(|room| room.f_bfree),
        })
    }
}

/// The last whole look, and the card just before it.
pub struct Looked {
    at: Instant,
    card: Option<Glance>,
}

impl Looked {
    pub fn now(at: Instant, card: Option<Glance>) -> Self {
        Looked { at, card }
    }

    /// Whether this beat needs a whole look. `rests`: no client is there.
    pub fn is_due(&self, now: Instant, beat: Duration, rests: bool, card: Option<&Glance>) -> bool {
        !rests || card != self.card.as_ref() || now.duration_since(self.at) >= beat * AT_REST
    }

    /// When a client comes: at once, unless the last look is younger than a beat.
    pub fn for_a_client(&self, beat: Duration) -> Instant {
        self.at + beat
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    const BEAT: Duration = Duration::from_secs(1);

    fn card(newest: i64, free: u64) -> Option<Glance> {
        Some(Glance {
            card: 1,
            changed: vec![(50, 0), (newest, 0)],
            free: Some(free),
        })
    }

    /// The beats of a minute with a whole look.
    fn looks(rests: bool) -> usize {
        let begun = Instant::now();
        let mut looked = Looked::now(begun, card(100, 5000));
        let mut count = 0;
        for beat in 1..=60 {
            let now = begun + BEAT * beat;
            if looked.is_due(now, BEAT, rests, card(100, 5000).as_ref()) {
                count += 1;
                looked = Looked::now(now, card(100, 5000));
            }
        }
        count
    }

    #[test]
    fn with_nobody_it_looks_ten_times_less_often() {
        assert_eq!((looks(false), looks(true)), (60, 6));
    }

    #[test]
    fn a_change_of_the_card_is_looked_at_on_the_next_beat() {
        let begun = Instant::now();
        let looked = Looked::now(begun, card(100, 5000));
        let due = |card: Option<Glance>| looked.is_due(begun + BEAT, BEAT, true, card.as_ref());
        assert!(!due(card(100, 5000)));
        assert!(due(card(100, 4999)));
        assert!(due(card(101, 5000)));
        assert!(due(None), "the card is gone");
    }

    /// Also when the free room is counted later.
    #[test]
    fn a_new_file_shows_at_once() {
        let card = Folder::new("glance");
        card.write("DCIM/100MEDIA/a.MP4", b"x");
        let changed = || Glance::at(&card.path("DCIM")).unwrap().changed;
        let before = changed();
        assert_eq!(changed(), before);
        // some systems count time in steps of some ms
        std::thread::sleep(Duration::from_millis(50));
        card.write("DCIM/100MEDIA/b.MP4", b"x");
        assert_ne!(changed(), before);
        assert_eq!(Glance::at(&card.path("none")), None);
    }
}
