//! From page to page.

use home_pages::home::{Nav, Place};
use home_pages::player::Is;
use home_pages::scan::cut;
use home_pages::{list, sections, storage};

use crate::{App, Program, Step, NOT_SAVED};

const TRAIL: usize = 8;
const MOST_SAID: usize = 95;
/// More than closing the player waits
const PLAYER_ENDS_MS: u32 = 4000;

impl App {
    /// What comes next may take so long; 0: done
    pub(crate) fn takes(&mut self, ms: u32) {
        if let Some(screen) = &mut self.screen {
            screen.promise(ms as i32);
        }
        self.life.takes(ms);
    }

    pub(crate) fn go(&mut self, place: Place, sel: i32) {
        self.fresh = false;
        if self.web.browser.acts {
            // the player, the tiles and the panel are those of who holds the goggles
            if place == Place::Clips {
                self.web.lists_again = true;
            }
            if place == Place::Home {
                self.trail.clear();
            }
            (self.place, self.sel) = (place, sel);
            return;
        }
        self.close_top();
        // whatever leads away from it
        if place != Place::Play && self.play.player.is != Is::Off {
            self.takes(PLAYER_ENDS_MS);
            self.play.player.close();
            self.takes(0);
        }
        if place != Place::Crop {
            self.crop = None;
        }
        if !matches!(place, Place::Home | Place::Picture | Place::Dji) {
            self.photos.only([].iter());
        }
        if matches!(place, Place::Home | Place::Clips) {
            self.recordings.open = None;
            self.look_at_card();
        }
        self.pressed = None;
        self.focus.put_back();
        // back to the panel of a receiver that has ended
        let gone = place == Place::Bar && !self.receive.receives();
        let (place, sel) = if gone { (Place::Home, 0) } else { (place, sel) };
        if place == Place::Bar {
            self.bar.touch(self.now);
        }
        if place == Place::Home {
            self.trail.clear();
            (self.base, self.root) = (0, None);
        }
        (self.place, self.sel, self.dirty) = (place, sel, true);
    }

    /// A page below this one; leave() comes back to its row. Where its only row has moved up, that page, with the joystick on the row
    pub(crate) fn enter(&mut self, place: Place, at: usize) {
        let ((place, at), row) = self.with_home(|h| list::stands(h, (place, at))).unwrap_or(((place, at), None));
        if self.trail.len() < TRAIL {
            self.trail.push(Step { place: self.place, sel: self.sel, at: self.at });
        }
        (self.at, self.next.readings) = (at, 0);
        if matches!(place, Place::Clip | Place::ClipDelete) {
            self.open_nth(at);
        }
        self.go(place, if place == Place::Background { self.background_row() } else { 0 });
        if let Some(id) = row {
            (self.held, self.rail) = (Some((place, id)), false);
        }
    }

    pub(crate) fn leave(&mut self) {
        let Some(step) = self.trail.pop() else { return self.go(Place::Home, 0) };
        (self.at, self.next.readings) = (step.at, 0);
        let runs = self.is_running();
        match step.place {
            Place::Out if !self.is_busy() => self.quit = true,
            Place::Out => self.go(if runs { Place::Live } else { Place::Home }, 0),
            // it ended meanwhile
            Place::Live if !runs => self.go(Place::Home, 0),
            place => self.go(place, step.sel),
        }
    }

    pub(crate) fn say(&mut self, text: impl AsRef<str>) {
        cut(text.as_ref(), MOST_SAID).clone_into(&mut self.notice);
        self.dirty = true;
    }

    /// It is over. Something else that is said meanwhile stays
    pub(crate) fn unsay(&mut self, text: &str) {
        if self.notice == cut(text, MOST_SAID) {
            self.notice.clear();
            self.dirty = true;
        }
    }

    pub(crate) fn say_when_not_saved(&mut self, saved: bool) {
        if !saved {
            self.say(NOT_SAVED);
        }
    }

    // ---- Settings ----

    pub(crate) fn open_settings(&mut self) {
        self.settings_due = true;
        if self.screen.is_none() {
            self.look_at_settings_due();
        }
        self.on_status.clear();
        self.enter(Place::Status, 0);
        (self.base, self.root, self.rail) = (self.trail.len(), None, true);
        if self.recordings.room.own_full {
            self.say(storage::OWN_HELP);
        }
    }

    /// They may have been changed from a computer since. Status shows none of them, and all of their files take longer to read than a press
    /// may: so that is done when its first picture is there (picture.rs, draw)
    pub(crate) fn look_at_settings_due(&mut self) {
        if std::mem::take(&mut self.settings_due) {
            self.parts.list.iter_mut().for_each(|p| p.look_at_settings());
            self.dirty = true;
        }
    }

    /// And Back goes to this page
    pub(crate) fn settings_from(&mut self, place: Place) {
        self.trail.clear();
        (self.place, self.sel) = (place, 0);
        self.open_settings();
    }

    pub(crate) fn section(&mut self, place: Place, at: usize) {
        // Settings was opened just now, and this page shows them
        self.look_at_settings_due();
        self.on_status.clear();
        self.trail.truncate(self.base);
        (self.at, self.held, self.next.readings) = (at, None, 0);
        self.root = sections::can_be(place).then_some((place, at));
        self.go(place, 0);
    }

    pub(crate) fn is_section(&self) -> bool {
        let (depth, base) = (self.trail.len() as i32, self.base as i32);
        sections::is_one(&Nav { place: self.place, at: self.at, depth, base, root: self.root, ..Nav::default() })
    }

    /// Everything that can be set of it
    pub(crate) fn open_part(&mut self, i: usize) {
        if let Some(p) = self.parts.list.get_mut(i) {
            p.look_at_settings();
            // the Down panel's, for a receiver's page
            self.look_at_picture();
            self.enter(Place::Part, i);
        }
    }

    /// Without the core the old way, where tinkerglass runs it. Whether there is one
    pub(crate) fn open_service(&mut self, id: &str) -> bool {
        if let Some(i) = self.core.now.list.iter().position(|s| s.id == id) {
            self.enter(Place::Service, i);
        } else if let Some(i) = self.parts.place(id) {
            self.open_part(i);
        } else {
            return false;
        }
        true
    }

    /// The part's program gets the screen until it ends
    pub(crate) fn open_program(&mut self, part: usize, entry: usize) {
        if self.parts.list.get(part).is_some_and(|p| entry < p.entries.len()) {
            // it reads its settings now
            self.web_settles();
            self.program = Some(Program { part, entry, until: None, has_it: false });
        }
    }
}
