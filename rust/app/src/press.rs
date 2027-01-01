//! The tile of an aircraft, a receiver or a recording on the first page: let go it opens, held it shows what can be done with it (tile.rs,
//! recordings.rs).
//! It is seen in the first picture after the press that the joystick is down on it; so with all others there, which act at once.
//! Never without a press of now: it is forgotten when Home goes to another page, closes or is told to end, and when nobody has
//! looked for a while.

use home_pages::first::{self, Tile};
use home_pages::fleet::Fleet;
use home_pages::home::Place;
use home_pages::parts::HOME;

use crate::card::HELD_MS;
use crate::{App, On, Pressed};

/// How far a press has come that is held, in thousandths. `told`: letting go of it may be told
pub(crate) fn filled(pressed_at: Option<i64>, now: i64, told: bool) -> i32 {
    let ms = pressed_at.filter(|_| told).map_or(0, |at| now - at);
    if ms < SHOWS_MS {
        0
    } else {
        (ms * 1000 / HELD_MS).min(1000) as i32
    }
}

/// A press that is not meant to be held shows nothing
const SHOWS_MS: i64 = 150;
const OLD_MS: i64 = 1000;

impl App {
    pub(crate) fn tile_in_focus(&mut self) -> Option<Tile> {
        let focus = self.focus;
        self.with_home(|h| first::tile(h, focus))
    }

    /// The switches as they are now: nobody may have been in Settings since Home began
    pub(crate) fn look_at_own_settings(&mut self) {
        if let Some(own) = self.parts.place(HOME).and_then(|i| self.parts.list.get_mut(i)) {
            own.look_at_settings();
        }
    }

    /// Nobody can say any more whether it was let go: that is no letting go, wherever the joystick was down
    pub(crate) fn forget_press(&mut self) {
        (self.pressed, self.recordings.shown.pressed_at) = (None, None);
        if let Some(crop) = &mut self.crop {
            crop.pressed_at = None;
        }
    }

    /// Something happens when it is let go. Nothing else waits for one that has acted already
    pub(crate) fn press_waits(&self) -> bool {
        self.pressed.as_ref().is_some_and(|p| matches!(p.on, On::Tile(_))) || self.recordings.shown.pressed_at.is_some()
    }

    /// The first page is still there: what was pressed has done all that it does
    pub(crate) fn has_acted(&mut self) {
        if self.place == Place::Home && self.screen.is_some() && self.pressed.is_none() && self.focus.lifted.is_none() {
            self.pressed = Some(Pressed { on: On::Done(self.focus), at: self.now, seen: self.now });
        }
    }

    /// What waited to be let go or held, if the joystick is still on it. The picture shows it no longer as pressed
    fn take_pressed(&mut self) -> Option<Tile> {
        let p = self.pressed.take()?;
        self.dirty = true;
        let On::Tile(tile) = p.on else { return None };
        let is_there = self.place == Place::Home && self.now - p.seen <= OLD_MS && self.tile_in_focus().as_ref() == Some(&tile);
        is_there.then_some(tile)
    }

    /// It is let go now
    pub(crate) fn tile_let_go(&mut self) {
        if self.take_pressed().is_none() {
            return;
        }
        self.look_at_own_settings();
        let focus = self.focus;
        let wish = self.with_home(|h| first::open(h, focus));
        self.grant(wish);
    }

    /// Where it is not told that it is let go, a second press in place of a long one
    pub(crate) fn is_second_press(&mut self) -> bool {
        let is = self.pressed.as_ref().is_some_and(|p| matches!(p.on, On::Tile(_)) && self.now - p.at < HELD_MS) && !self.lets_go[1].may_be_told();
        if is {
            self.tile_held();
        }
        is
    }

    fn tile_held(&mut self) {
        let Some(tile) = self.take_pressed() else { return };
        let is_clip = matches!(tile, Tile::Clip(_) | Tile::Clips);
        self.look_at_own_settings();
        let focus = self.focus;
        let wishes = self.with_home(|h| first::held(h, focus));
        // known from now on, and not told any more: what holding does with a drone or a receiver
        if !self.fleet.menu && !is_clip && !wishes.is_empty() {
            self.keep(Fleet { menu: true, ..self.fleet.clone() });
        }
        self.grant_all(wishes);
    }

    pub(crate) fn tile_fills(&self) -> i32 {
        let at = self.pressed.as_ref().filter(|p| matches!(p.on, On::Tile(_))).map(|p| p.at);
        filled(at, self.now, self.lets_go[1].may_be_told())
    }

    /// The joystick is down on what is in focus on the first page, and how far that has come. Not on another one that is there by now
    pub(crate) fn held_on_home(&mut self) -> Option<i32> {
        let on = self.pressed.as_ref()?.on.clone();
        let is_it = match on {
            On::Tile(tile) => self.tile_in_focus() == Some(tile),
            On::Done(focus) => self.focus == focus,
        };
        is_it.then(|| self.tile_fills())
    }

    /// Every round. `held`: the joystick is still pressed. Until something speaks against it, one that is down
    /// for so long is taken for held: at worst its page opens. Goggles that do not tell: it starts, a moment later
    pub(crate) fn pressed_tick(&mut self, held: bool) {
        let Some(p) = &mut self.pressed else { return };
        if self.place != Place::Home || self.search.is_open() || self.now - p.seen > OLD_MS {
            (self.pressed, self.dirty) = (None, true);
            return;
        }
        p.seen = self.now;
        let (at, ok) = (p.at, self.lets_go[1]);
        if (held || !ok.is_told()) && self.now - at < HELD_MS {
            self.dirty |= self.tile_fills() > 0;
            return;
        }
        if held && ok.may_be_told() {
            self.tile_held();
        } else {
            self.tile_let_go();
        }
    }
}
