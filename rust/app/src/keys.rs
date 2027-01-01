//! Every key of Home comes through here once.

use home_pages::home::{Place, Wish};
use home_pages::keyboard::End;
use home_pages::repeat::{is_direction, Repeat};
use home_pages::{dji_page, first, grid, list, run_page};
use home_ui::Key;

use crate::grant::slipped;
use crate::{remote, App};

/// Far less than holding Back takes
const STOP_AGAIN_MS: i64 = 300;

/// The joystick stands still for so long before a press on "Delete" counts: pushed a little askew it says Down and OK in one, or OK
/// while it is still pushed
const STILL_MS: i64 = 400;

/// Lines of the gallery, or rows of the log, at once
const FASTEST: [u32; 2] = [2, 4];

/// When a key was read, and when it was pressed: a round that takes long reads the next one late
#[derive(Clone, Copy, Debug)]
pub(crate) struct Came {
    read: i64,
    pressed: i64,
}

impl Came {
    pub(crate) const NEVER: Self = Self { read: i64::MIN / 2, pressed: i64::MIN / 2 };

    /// By both: the time of the press alone comes from a clock that is set now and then
    fn is_soon_after(self, before: Self) -> bool {
        (self.read - before.read).min(self.pressed - before.pressed) < STILL_MS
    }
}

/// `us`: what the screen says of a button that was just read; 0: nothing
fn pressed_at(us: i64, now: i64) -> i64 {
    if us > 0 {
        now.min(us / 1000)
    } else {
        now
    }
}

/// One page, as a held direction sees it
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Here {
    /// The list of sections, whichever it shows
    Rail,
    /// The panel over it
    Top,
    Page(Place, usize, usize, usize),
}

impl App {
    // ---- a direction that is held ----

    fn here(&self) -> Here {
        if self.top.panel.is_some() {
            return Here::Top;
        }
        if self.rail && self.is_section() {
            return Here::Rail;
        }
        Here::Page(self.place, self.at, self.trail.len(), self.play.clip())
    }

    /// Of the goggles' or the controller's own buttons: it may have waited while a round took long
    pub(crate) fn button_down(&mut self, pressed: Key) {
        let us = self.screen.as_ref().map_or(0, |s| s.pressed_us());
        self.key_down_at(pressed, pressed_at(us, self.now));
    }

    /// Pressed now, as on the web page
    pub(crate) fn key_down(&mut self, pressed: Key) {
        self.key_down_at(pressed, self.now);
    }

    /// `at`: when it was pressed. One that led to another page is not held there
    pub(crate) fn key_down_at(&mut self, pressed: Key, at: i64) {
        self.pressed_at = at;
        self.here_key();
        if pressed != Key::Exit && self.room.takes_button(&self.places.root) {
            self.repeat = Repeat::default();
            return;
        }
        let was = self.here();
        self.repeat = Repeat::default();
        self.key_at = self.now;
        self.all_drones.rounds.pressed();
        let opens = pressed == Key::Up && self.is_new_up() && self.top_would_open();
        if is_direction(pressed) || pressed == Key::Ok {
            self.lets_go[usize::from(pressed == Key::Ok)].pressed(pressed);
        }
        if opens {
            self.came_too_soon(pressed);
            self.backs.opened = None;
            self.grant(Wish::TopPanel);
        } else {
            self.key(pressed);
        }
        if was == self.here() && self.lets_go[0].may_be_told() {
            (self.repeat, self.held_on) = (Repeat::begin(pressed, self.now), Some(was));
        }
    }

    pub(crate) fn goes_on(&mut self, key: Key) -> bool {
        if self.search.is_open() {
            return false;
        }
        if self.top.panel.is_some() {
            return self.lets_go[0].is_told() && self.top_goes_on(key);
        }
        let along = matches!(key, Key::Left | Key::Right);
        // it changes a number, or the place in a recording: not without knowing when it ends
        let changes = self.place == Place::Bar || (along && !matches!(self.place, Place::Home | Place::Channel | Place::Name | Place::Clips | Place::Crop));
        if changes && !self.lets_go[0].is_told() {
            return false;
        }
        match self.place {
            Place::Home => {
                let focus = self.focus;
                self.with_home(|h| first::goes_on(h, focus, key))
            }
            Place::Channel | Place::Name | Place::Crop => true,
            Place::Play => along,
            Place::Bar => self.bar_goes_on(key),
            Place::Clips => self.gallery_goes_on(key),
            Place::Out
            | Place::Starting
            | Place::Live
            | Place::Failed
            | Place::Ground
            | Place::Stop
            | Place::Hold
            | Place::DjiAsk
            | Place::VtxAsk
            | Place::PlayAsk
            | Place::Dji
            | Place::DjiPair
            | Place::Shoot => false,
            _ => {
                let mut nav = self.nav();
                self.with_home(|h| list::goes_on(h, &mut nav, key))
            }
        }
    }

    /// A number in Settings
    fn is_fine(&mut self) -> bool {
        if !self.is_section() && !matches!(self.place, Place::Part | Place::Group) {
            return false;
        }
        let mut nav = self.nav();
        self.with_home(|h| list::is_fine(h, &mut nav))
    }

    /// `held`: what is down now, as it is pressed. Every round without a key
    pub(crate) fn key_held(&mut self, held: Option<Key>) {
        let was_pushed = self.lets_go[0].is_surely_down();
        self.lets_go.iter_mut().for_each(|l| l.look(held));
        if was_pushed && !self.lets_go[0].is_surely_down() {
            self.pushed_until = self.now;
        }
        let Some(key) = self.repeat.due(held, self.now) else { return };
        if key == Key::Up {
            self.is_new_up();
        }
        // something else has led away from it
        if self.held_on.as_ref() != Some(&self.here()) {
            self.repeat = Repeat::default();
            return;
        }
        let clips = self.place == Place::Clips;
        let long = (clips || (self.place == Place::Logs && !self.rail)) && matches!(key, Key::Up | Key::Down);
        let (was, steps) = (self.here(), self.repeat.steps(self.now, long, FASTEST[usize::from(!clips)]));
        if matches!(key, Key::Left | Key::Right) && self.is_fine() {
            self.repeat.hurry(self.now);
        }
        self.play.repeats = self.repeat.n;
        for _ in 0..steps {
            let goes = self.goes_on(key);
            if goes {
                self.pressed_at = self.now;
                self.key(key);
            }
            if !goes || was != self.here() {
                self.repeat = Repeat::default();
                return;
            }
        }
    }

    /// Told to stop, Home does not wait until Back is let go
    fn is_part_of_a_hold(&mut self, pressed: Key) -> bool {
        if matches!(pressed, Key::Back | Key::Exit) {
            self.hold_tick(); // after a slow round this is the first that is known of it
        }
        self.backs.hold.eats(self.now)
            && match pressed {
                Key::Back => true,
                Key::Exit => !self.screen.as_mut().is_some_and(|s| s.is_told_to_end()),
                _ => false,
            }
    }

    pub(crate) fn key(&mut self, key: Key) {
        if self.is_part_of_a_hold(key) {
            return;
        }
        if key == Key::Exit {
            (self.pressed, self.dirty) = (None, true);
            self.focus.put_back();
        }
        let page = self.place;
        if self.came_too_soon(key) {
            return;
        }
        if key == Key::Ok && self.is_second_press() {
            return;
        }
        self.tile_let_go(); // another button: that one was let go
        if self.place != page && !matches!(key, Key::Back | Key::Exit) {
            return; // nobody has read that page yet, and it may ask something
        }
        self.dirty = true;
        self.backs.opened = None;
        if self.act(|r, s, t, busy| s.key(r, t, busy, key)) == Some(true) {
            return;
        }
        if self.top.panel.is_some() {
            self.top_key(key);
            if key != Key::Exit {
                return;
            }
        }
        match key {
            Key::Exit => self.back_held(),
            Key::Back if self.place == Place::Home && self.focus.lifted.is_none() && self.receive.receives() => self.go(Place::Live, 0),
            _ => self.page_key(key),
        }
    }

    /// Home, and there as Back. Or it is told to stop, or the buttons are gone: that comes again at once
    fn back_held(&mut self) {
        match self.place {
            Place::Home => {
                let told = self.screen.as_mut().is_some_and(|s| s.is_told_to_end());
                if told || self.backs.held_at.is_some_and(|at| self.now - at < STOP_AGAIN_MS) {
                    self.quit = true;
                    return;
                }
                self.backs.held_at = Some(self.now);
                if self.receive.receives() {
                    self.go(Place::Live, 0);
                } else {
                    self.first_key(Key::Back);
                }
            }
            Place::Starting | Place::Ground => self.run_key(Key::Back),
            Place::DjiAsk | Place::VtxAsk => self.page_key(Key::Back),
            _ => self.go(Place::Home, 0),
        }
    }

    fn page_key(&mut self, key: Key) {
        match self.place {
            Place::Home => self.first_key(key),
            Place::Live if key == Key::Back => self.go(Place::Home, 0),
            Place::Live => self.open_bar(key),
            Place::Hold if key == Key::Back => self.go(Place::Live, 0),
            Place::Hold => {}
            Place::Starting | Place::Failed | Place::Ground => self.run_key(key),
            Place::Stop => {
                let mut sel = self.sel;
                self.receive.stop_asked_at = self.now;
                if key == Key::Ok {
                    // whoever opened the question: it is the right of who says Yes
                    self.receive.page_asks = self.is_of_the_known();
                }
                if let Some((then, wishes)) = self.turn(|r, _, t, _| r.stop_ask_key(t, &mut sel, key)) {
                    self.sel = sel;
                    self.grant_all(wishes);
                    if let Some(then) = then {
                        self.start_chosen(then);
                    }
                }
            }
            Place::VtxAsk => self.vtx_ask_key(key),
            Place::DjiAsk => {
                let mut sel = self.sel;
                if let Some(((), wishes)) = self.turn(|r, _, t, _| r.dji_ask_key(t, &mut sel, key)) {
                    self.sel = sel;
                    self.grant_all(wishes);
                }
            }
            Place::Play => {
                self.play.repeats = self.repeat.n;
                let wishes = self.playing(false, |play, a| play.key(a, key));
                self.grant_all(wishes);
            }
            Place::PlayAsk => {
                let mut sel = self.sel;
                let wishes = self.playing(true, |play, a| play.key_ask(a, &mut sel, key));
                self.sel = sel;
                self.grant_all(wishes);
            }
            Place::Channel => {
                let mut at = usize::try_from(self.sel).ok();
                let wishes = self.with_home(|h| grid::key(h, &mut at, key));
                self.sel = at.map_or(-1, |i| i as i32);
                self.grant_all(wishes);
            }
            Place::Clips => self.gallery_key(key),
            Place::Crop => self.crop_key(key),
            Place::Shoot => self.shoot_key(key),
            Place::Dji | Place::DjiPair => {
                self.notice.clear();
                let (pair, mut sel) = (self.place == Place::DjiPair, self.sel.max(0) as usize);
                let wishes = self.with_home(|h| if pair { dji_page::key_pair(&mut sel, key) } else { dji_page::key(h, &mut sel, key) });
                self.sel = sel as i32;
                self.grant_all(wishes);
            }
            Place::Name => self.typing_key(key),
            Place::Bar => self.bar_key(key),
            _ => self.list_key(key),
        }
    }

    fn first_key(&mut self, key: Key) {
        if key == Key::Back && self.focus.lifted.is_none() && self.flight_back() {
            return;
        }
        self.notice.clear();
        let mut focus = self.focus;
        let wish = self.with_home(|h| first::key(h, &mut focus, key));
        self.focus = focus;
        self.grant_all(wish.into_iter().collect());
        if key == Key::Ok {
            self.has_acted();
        }
    }

    fn run_key(&mut self, key: Key) {
        let mut sel = self.sel;
        if let Some(((), wishes)) = self.turn(|r, _, t, _| run_page::key(r, t, &mut sel, key)) {
            self.sel = sel;
            self.grant_all(wishes);
        }
    }

    /// Pushed to a side, or so until a moment ago
    fn is_pushed(&self) -> bool {
        self.lets_go[0].is_surely_down() || self.pressed_at.min(self.now) - self.pushed_until < STILL_MS
    }

    fn list_key(&mut self, key: Key) {
        self.read_ahead();
        self.notice.clear();
        let mut nav = self.nav();
        let wishes = self.with_home(|h| list::key(h, &mut nav, key));
        self.set_nav(&nav);
        let came = Came { read: self.now, pressed: self.pressed_at };
        let before = std::mem::replace(&mut self.listed, came);
        match wishes.iter().find_map(slipped) {
            Some(why) if came.is_soon_after(before) || self.is_pushed() => self.say(why),
            _ => self.grant_all(wishes),
        }
    }

    fn typing_key(&mut self, key: Key) {
        let is_closed = self.typed.as_ref().is_some_and(|(typed, _)| self.is_for_login(*typed));
        if is_closed && key != Key::Back {
            self.typing.why = remote::LOGIN;
            return;
        }
        let end = self.typing.key(key);
        if end == Some(End::Keep) && !is_closed && self.remote_asks_again_typed() {
            self.typing.why = remote::AGAIN;
            return;
        }
        if end.is_some() {
            self.leave();
        }
        if end == Some(End::Keep) && !is_closed {
            self.keep_typed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn when_a_key_was_pressed() {
        assert_eq!(pressed_at(0, 7000), 7000, "nothing is known");
        assert_eq!(pressed_at(7_100_000, 7900), 7100, "read late");
        assert_eq!(pressed_at(7_100_000, 8000), 7100, "two buttons in one moment: the second one is not a later one");
        assert_eq!(pressed_at(9_000_000, 8500), 8500, "never later than read");
    }
}
