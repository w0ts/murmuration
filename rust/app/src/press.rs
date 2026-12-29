//! The tile of an aircraft or a receiver on the first page: let go it opens, held it shows what can be done with it (tile.rs).
//! Never without a press of now: it is forgotten when Home goes to another page, closes or is told to end, and when nobody has
//! looked for a while.

use home_pages::first::{self, Tile};
use home_pages::fleet::Fleet;
use home_pages::home::Place;
use home_pages::parts::HOME;

use crate::card::HELD_MS;
use crate::App;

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
    fn look_at_own_settings(&mut self) {
        if let Some(own) = self.parts.place(HOME).and_then(|i| self.parts.list.get_mut(i)) {
            own.look_at_settings();
        }
    }

    /// It is let go now
    pub(crate) fn tile_let_go(&mut self) {
        let Some(p) = self.pressed.take() else { return };
        if self.place != Place::Home || self.now - p.seen > OLD_MS || self.tile_in_focus() != Some(p.tile) {
            return;
        }
        self.look_at_own_settings();
        let focus = self.focus;
        let wish = self.with_home(|h| first::open(h, focus));
        self.grant(wish);
    }

    /// Where it is not told that it is let go, a second press in place of a long one
    pub(crate) fn is_second_press(&mut self) -> bool {
        let is = self.pressed.as_ref().is_some_and(|p| self.now - p.at < HELD_MS) && !self.lets_go[1].may_be_told();
        if is {
            self.tile_held();
        }
        is
    }

    fn tile_held(&mut self) {
        let Some(p) = self.pressed.take() else { return };
        if self.tile_in_focus() != Some(p.tile) {
            return;
        }
        self.look_at_own_settings();
        let focus = self.focus;
        let wish = self.with_home(|h| first::held(h, focus));
        if !self.fleet.menu && wish.is_some() {
            self.keep(Fleet { menu: true, ..self.fleet.clone() });
        }
        self.grant_all(wish.into_iter().collect());
    }

    pub(crate) fn tile_fills(&self) -> i32 {
        filled(self.pressed.as_ref().map(|p| p.at), self.now, self.lets_go[1].may_be_told())
    }

    /// Every round. `held`: the joystick is still pressed. Until something speaks against it, one that is down
    /// for so long is taken for held: at worst its page opens. Goggles that do not tell: it starts, a moment later
    pub(crate) fn pressed_tick(&mut self, held: bool) {
        let Some(p) = &mut self.pressed else { return };
        if self.place != Place::Home || self.search.is_open() || self.now - p.seen > OLD_MS {
            self.pressed = None;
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
