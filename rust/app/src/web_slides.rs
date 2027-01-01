//! What a browser changes with a slider, or step by step, or with a switch: it counts at once, and what is open on the goggles shows it. It is written when it
//! rests, and all browsers together write no more often than one hand could. Nothing is opened for it.

use std::io;

use home_pages::afresh::File;
use home_pages::fleet::Saved;
use home_pages::look::Look;
use home_pages::{keeper, notes};
use home_ui::tg;

use crate::{App, NOT_SAVED};

/// As often is it drawn, and told to the picture, at most
const DRAW_MS: i64 = 100;
/// So long nobody has moved it
const REST_MS: i64 = 500;
/// Between one that is written and the next: ten a second, whoever moves them
const WRITE_MS: i64 = 100;
/// So long somebody else may be writing Analog's picture values before that is said. It is tried on
const TAKEN_MS: i64 = 3_000;

/// What is written by itself
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kept {
    /// A setting: its part and its key
    Setting(String, String),
    /// Analog's picture
    Tones,
    /// HDZero's
    Look,
    Osd,
    /// The drones, and "Show on Home"
    Fleet,
}

#[derive(Default)]
pub(crate) struct Slides {
    /// What was moved and is not written yet, and when it was moved last
    waits: Vec<(Kept, i64)>,
    written_at: i64,
    drawn_at: i64,
    /// Something was moved since then
    is_due: bool,
    /// Analog's picture has not heard of it
    is_untold: bool,
    /// Since when somebody else has Analog's file, and whether that was said
    taken: Option<(i64, bool)>,
}

impl Slides {
    fn waits_for(&self, what: &Kept) -> bool {
        self.waits.iter().any(|(k, _)| k == what)
    }

    fn drop(&mut self, what: &Kept) {
        self.waits.retain(|(k, _)| k != what);
    }

    /// It has moved again: it is the last one now
    fn moves(&mut self, what: Kept, now: i64) {
        self.drop(&what);
        self.is_untold |= what == Kept::Tones;
        self.is_due = true;
        self.waits.push((what, now));
    }

    /// The next one to be written
    fn rested(&mut self, now: i64) -> Option<Kept> {
        let is_time = now - self.written_at >= WRITE_MS;
        let (what, _) = self.waits.first().filter(|(_, at)| is_time && now - at >= REST_MS)?.clone();
        self.drop(&what);
        self.written_at = now;
        Some(what)
    }
}

impl App {
    /// In every round, and before each request
    pub(crate) fn web_slides_step(&mut self) {
        while let Some((path, why)) = keeper::failed() {
            self.was_not_kept(&path, &why);
        }
        self.draw_slides();
        if self.bar.tones.waits() && !self.web.slides.waits_for(&Kept::Tones) {
            // the bar's
            self.put_off_tones();
        }
        if let Some(what) = self.web.slides.rested(self.now) {
            self.write(&what);
        }
    }

    pub(crate) fn web_moves(&mut self, part: usize, key: &str, value: &str) {
        if let Some(what) = self.held_by_fpvos(part, key) {
            // nothing of ours is written
            if !self.choose_held(what, value) {
                self.say(NOT_SAVED);
            }
            return;
        }
        let Some(p) = self.parts.list.get_mut(part) else { return };
        p.slide(key, value);
        let what = Kept::Setting(p.id.clone(), key.into());
        self.band_pressed(part, key);
        self.web.slides.moves(what, self.now);
        self.draw_slides();
    }

    /// It is as it is to be, and is written: at once for the wearer, whose press is the last word; for a browser when it rests
    pub(crate) fn keeps(&mut self, what: Kept) {
        if self.web.browser.acts {
            self.web.slides.moves(what, self.now);
            self.draw_slides();
        } else {
            self.web.slides.drop(&what);
            self.write(&what);
        }
    }

    /// Whoever changes it: written when it rests
    pub(crate) fn keeps_soon(&mut self, what: Kept) {
        self.web.slides.moves(what, self.now);
        self.draw_slides();
    }

    fn draw_slides(&mut self) {
        let slides = &mut self.web.slides;
        if !slides.is_due || self.now - slides.drawn_at < DRAW_MS {
            return;
        }
        (slides.is_due, slides.drawn_at, self.dirty) = (false, self.now, true);
        if std::mem::take(&mut slides.is_untold) {
            // nobody listens: there is no picture, and the next one reads the file
            let _ = self.bar.tones.tell(&self.places.root);
        }
    }

    /// The picture's own numbers may have been changed from a computer since; what is not written yet is newer
    pub(crate) fn look_at_picture(&mut self) {
        if !self.web.slides.waits_for(&Kept::Look) {
            let own = Look::load(&self.places.root);
            (self.bar.own_unread, self.bar.own) = (own.is_none(), own.unwrap_or_default());
        }
        if !self.web.slides.waits_for(&Kept::Tones) {
            self.bar.tones = self.bar.tones.look_again(&self.places.root);
        }
    }

    /// All that was moved is written now
    pub(crate) fn web_rests(&mut self) {
        for (what, _) in std::mem::take(&mut self.web.slides.waits) {
            self.write(&what);
        }
    }

    /// The same, and it is on the storage: another program reads it now, or the power goes. A save that is not done yet still has Analog's
    /// file, and the change after it would have to wait: that one first
    pub(crate) fn web_settles(&mut self) {
        let is_written = keeper::settle();
        self.web_rests();
        if is_written {
            keeper::settle();
        }
    }

    /// Again when it has rested. Whether it is time to say that it is not saved: once
    fn put_off_tones(&mut self) -> bool {
        let (now, slides) = (self.now, &mut self.web.slides);
        slides.drop(&Kept::Tones);
        slides.waits.push((Kept::Tones, now));
        let (since, was_said) = slides.taken.unwrap_or((now, false));
        let is_long = now - since >= TAKEN_MS;
        slides.taken = Some((since, was_said || is_long));
        is_long && !was_said
    }

    /// Home ends, and nothing is drawn any more: a moment for whoever is still writing Analog's file
    pub(crate) fn last_tones(&mut self) {
        for _ in 0..30 {
            if !self.bar.tones.waits() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.write(&Kept::Tones);
        }
        if self.bar.tones.waits() {
            tg::log('W', "Analog's picture values are not saved: somebody else has the file");
        }
    }

    fn write(&mut self, what: &Kept) {
        let done: io::Result<()> = match what {
            Kept::Setting(part, key) => self.parts.list.iter_mut().find(|p| p.id == *part).map_or(Ok(()), |p| p.keep_moved(key)),
            Kept::Tones => self.bar.tones.store(&self.places.root),
            Kept::Look => self.bar.store_own(),
            Kept::Osd => self.osd.store(&self.places.osd()),
            Kept::Fleet => self.fleet.store(&self.places.fleet()).map(|saved| self.fleet_is_saved(saved)),
        };
        if *what == Kept::Tones {
            if !self.bar.tones.waits() {
                self.web.slides.taken = None;
            } else if !self.put_off_tones() {
                return;
            }
        }
        if let Err(why) = done {
            tg::log('E', &format!("cannot save {what:?}: {why}"));
            let said = match what {
                Kept::Setting(..) => NOT_SAVED.into(),
                Kept::Tones => self.why_not_saved(File::Picture, &why),
                Kept::Look => self.why_not_saved(File::Look, &why),
                Kept::Osd => self.why_not_saved(File::Osd, &why),
                Kept::Fleet => self.why_not_saved(File::Drones, &why),
            };
            self.say(said);
        }
    }

    /// The drones' own values may have to wait. That is said once
    fn fleet_is_saved(&mut self, saved: Saved) {
        self.fleet.is_damaged = false;
        let waited = std::mem::replace(&mut self.files.own_waits, saved == Saved::ListOnly);
        if self.files.own_waits && !waited {
            let said = self.why_not_saved(File::Own, &io::ErrorKind::InvalidData.into());
            self.say(said);
        }
        self.tidy_photos();
    }

    /// The photos that no drone has any more go, once the list without them is on the disk
    pub(crate) fn tidy_photos(&mut self) {
        // of a damaged list there is no copy yet
        if self.fleet.is_unread() || self.fleet.is_damaged {
            return;
        }
        let done = notes::copies(&self.places.fleet()).and_then(|copies| self.photos.tidy(&self.fleet, &copies));
        if let Err(why) = done {
            tg::log('W', &format!("an old photo of an aircraft stays: {why}"));
        }
    }
}
