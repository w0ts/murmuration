//! Two tiles for DJI: "DJI" with our left panel and our strip over its picture, and "DJI legacy" with nothing of ours. Which one it is
//! is kept here. DJI legacy needs nobody: it is what is there whenever this side says nothing.
//!
//! - Home ended without saying so (it crashed, or was killed), or the choice cannot be written down: DJI legacy, until the tile "DJI"
//!   is pressed
//! - Nobody has pressed the tile "DJI" since power-on (OURS_AT_POWER_ON): an aircraft that links by itself has nothing of ours over it
//! - Home hangs: core.display gives DJI the buttons back by itself (edge.h), and the strip's thread takes the strip away
//! - The switch "Extended DJI mode" is off: DJI legacy
//!
//! For DJI legacy core.display is told again and again that the directions are DJI's, so nothing else has to know of it.

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};
use std::sync::Arc;

use home_pages::dji_page;
use home_pages::notes::{self, field, of_boot};
use home_pages::parts::HOME;
use home_ui::tg;

use crate::App;

/// Home stands still for so long: nothing of it stays over DJI's picture
const HANGS_MS: i64 = 5000;
/// Shorter than DJI's turn (DJIS_TURN_MS)
const AGAIN_MS: i64 = 2000;
const FILE: u64 = 127;
/// Whether our left panel and our strip are there before the tile "DJI" was pressed. Not before they were tried with an aircraft
const OURS_AT_POWER_ON: bool = false;
/// Only one of the two is in the program: the check of a package (tools/onepackage/stays_off.py) reads from it which one was built
const AT_POWER_ON: &str = if OURS_AT_POWER_ON { "ours over DJI's picture from power-on" } else { "nothing over DJI's picture before its tile" };

/// What the strip's thread goes by
#[derive(Debug, Default)]
pub(crate) struct Told {
    ours: AtomicBool,
    at: AtomicI64,
}

impl Told {
    pub(crate) fn is_ours(&self, now: i64) -> bool {
        self.ours.load(Relaxed) && now - self.at.load(Relaxed) < HANGS_MS
    }

    fn tell(&self, ours: bool, now: i64) {
        self.ours.store(ours, Relaxed);
        self.at.store(now, Relaxed);
    }
}

#[derive(Default)]
pub(crate) struct DjisOwn {
    pub(crate) told: Arc<Told>,
    /// The tile "DJI" was the last one of the two
    ours: bool,
    boot: String,
    /// The switch, as it was a moment ago: it may be changed from a computer
    on: bool,
    looked: Option<i64>,
    /// DJI has the directions, as was said last
    gave: Option<bool>,
    next: i64,
}

/// After the Home before this one, in the same power-on. `None`: there was none
fn after(text: &str, boot: &str) -> Option<bool> {
    let text = of_boot(text, boot)?;
    Some(field(text, "ours") == Some("1") && field(text, "ended") == Some("1"))
}

impl App {
    pub(crate) fn djis_own_begin(&mut self) {
        let boot = self.bar.recorder.boot.clone();
        let was = notes::read(&self.places.djis_own(), FILE).unwrap_or_default();
        let ours = !boot.is_empty() && after(&was, &boot).unwrap_or(OURS_AT_POWER_ON);
        tg::log('I', AT_POWER_ON);
        (self.djis_own.boot, self.djis_own.ours) = (boot, ours);
        self.djis_own.ours &= self.note_djis_own(false);
        self.djis_own_step(tg::now());
    }

    /// One of the two tiles, or an aircraft that is DJI's
    pub(crate) fn choose_dji(&mut self, ours: bool) {
        self.djis_own.looked = None;
        if self.djis_own.ours != ours {
            self.djis_own.ours = ours;
            self.djis_own.ours &= self.note_djis_own(false);
        }
        self.djis_own_step(tg::now());
    }

    pub(crate) fn dji_is_ours(&self) -> bool {
        self.djis_own.ours && self.djis_own.on
    }

    /// Every round
    pub(crate) fn djis_own_step(&mut self, now: i64) {
        if self.djis_own.looked.is_none_or(|at| now - at >= AGAIN_MS) {
            // what cannot be read is off
            self.djis_own.on = tg::setting(HOME, dji_page::SWITCH).as_deref() == Some("1");
            self.djis_own.looked = Some(now);
        }
        let ours = self.dji_is_ours();
        self.djis_own.told.tell(ours, now);
        if self.djis_own.gave != Some(!ours) || (!ours && now >= self.djis_own.next) {
            self.give_dji_the_directions(if ours { 0 } else { now + crate::dji_panel::DJIS_TURN_MS });
            (self.djis_own.gave, self.djis_own.next) = (Some(!ours), now + AGAIN_MS);
        }
    }

    pub(crate) fn djis_own_end(&self) {
        self.note_djis_own(true);
    }

    /// Whether it is written: without that the next Home would not know of a crash
    fn note_djis_own(&self, ended: bool) -> bool {
        let d = &self.djis_own;
        let text = format!("boot={}\nours={}\nended={}\n", d.boot, i32::from(d.ours), i32::from(ended));
        let stored = notes::store(&self.places.djis_own(), &text);
        if let Err(why) = &stored {
            tg::log('W', &format!("which of DJI's tiles it was is not kept: {why}. It is DJI legacy"));
        }
        stored.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dji_legacy_unless_it_is_sure() {
        for (text, ours) in [
            ("", None),
            ("boot=a\nours=1\nended=1\n", None),
            ("boot=b\nours=1\nended=1\n", Some(true)),
            ("boot=b\nours=1\nended=0\n", Some(false)),
            ("boot=b\nours=0\nended=1\n", Some(false)),
            ("boot=b\nours=1", Some(false)),
        ] {
            assert_eq!(after(text, "b"), ours, "{text}");
        }
        assert_eq!(after("boot=\nours=1\nended=1\n", ""), None);
    }

    #[test]
    fn home_hangs() {
        let t = Told::default();
        assert!(!t.is_ours(0));
        t.tell(true, 1000);
        assert!(t.is_ours(1000 + HANGS_MS - 1) && !t.is_ours(1000 + HANGS_MS));
        t.tell(false, 7000);
        assert!(!t.is_ours(7000));
    }
}
