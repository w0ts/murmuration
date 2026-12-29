//! Every key of Home comes through here once.

use home_pages::home::Place;
use home_pages::keyboard::End;
use home_pages::parts::HOME;
use home_pages::repeat::{is_direction, Repeat};
use home_pages::up_down::{self, Where};
use home_pages::{dji_page, first, grid, list, run_page};
use home_ui::Key;

use crate::App;

/// Far less than holding Back takes
const STOP_AGAIN_MS: i64 = 300;

/// Lines of the gallery, or rows of the log, at once
const FASTEST: [u32; 2] = [2, 4];

/// One page, as a held direction sees it
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Here {
    /// The list of sections, whichever it shows
    Rail,
    Page(Place, usize, usize, usize),
}

impl App {
    // ---- a direction that is held ----

    fn here(&self) -> Here {
        if self.rail && self.is_section() {
            return Here::Rail;
        }
        Here::Page(self.place, self.at, self.trail.len(), self.play.clip())
    }

    /// One that led to another page is not held there
    pub(crate) fn key_down(&mut self, pressed: Key) {
        self.here_key();
        let was = self.here();
        self.repeat = Repeat::default();
        self.key_at = self.now;
        if is_direction(pressed) || pressed == Key::Ok {
            self.lets_go[usize::from(pressed == Key::Ok)].pressed(pressed);
        }
        self.key(pressed);
        if was == self.here() && self.lets_go[0].may_be_told() {
            (self.repeat, self.held_on) = (Repeat::begin(pressed, self.now), Some(was));
        }
    }

    pub(crate) fn goes_on(&mut self, key: Key) -> bool {
        if self.search.is_open() {
            return false;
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
            | Place::DjiPair => false,
            _ => {
                let mut nav = self.nav();
                self.with_home(|h| list::goes_on(h, &mut nav, key))
            }
        }
    }

    /// `held`: what is down now, as it is pressed. Every round without a key
    pub(crate) fn key_held(&mut self, held: Option<Key>) {
        self.lets_go.iter_mut().for_each(|l| l.look(held));
        let Some(pressed) = self.repeat.due(held, self.now) else { return };
        // something else has led away from it
        if self.held_on.as_ref() != Some(&self.here()) {
            self.repeat = Repeat::default();
            return;
        }
        let key = self.meant(Where::Menus, pressed);
        let clips = self.place == Place::Clips;
        let long = (clips || (self.place == Place::Logs && !self.rail)) && matches!(key, Key::Up | Key::Down);
        let (was, steps) = (self.here(), self.repeat.steps(self.now, long, FASTEST[usize::from(!clips)]));
        self.play.repeats = self.repeat.n;
        for _ in 0..steps {
            let goes = self.goes_on(key);
            if goes {
                self.key(pressed);
            }
            if !goes || was != self.here() {
                self.repeat = Repeat::default();
                return;
            }
        }
    }

    /// After the setting "Up and Down"
    pub(crate) fn meant(&mut self, place: Where, key: Key) -> Key {
        let Some(own) = self.parts.place(HOME).and_then(|i| self.parts.list.get_mut(i)) else { return key };
        if place == Where::OverPicture {
            own.look_at_settings(); // it may have been changed from a computer since
        }
        up_down::meant(own.field(up_down::KEY).map_or("", |f| &f.value), place, key)
    }

    /// Told to stop, Home does not wait until Back is let go
    fn is_part_of_a_hold(&mut self, pressed: Key) -> bool {
        self.backs.hold.eats(self.now)
            && match pressed {
                Key::Back => true,
                Key::Exit => !self.screen.as_mut().is_some_and(|s| s.is_told_to_end()),
                _ => false,
            }
    }

    pub(crate) fn key(&mut self, pressed: Key) {
        if self.is_part_of_a_hold(pressed) {
            return;
        }
        if pressed == Key::Exit {
            self.pressed = None;
            self.focus.put_back();
        }
        let page = self.place;
        if self.came_too_soon(pressed) {
            return;
        }
        if pressed == Key::Ok && self.is_second_press() {
            return;
        }
        self.tile_let_go(); // another button: that one was let go
        if self.place != page && !matches!(pressed, Key::Back | Key::Exit) {
            return; // nobody has read that page yet, and it may ask something
        }
        let over = self.place == Place::Live && !self.search.is_open();
        let key = self.meant(if over { Where::OverPicture } else { Where::Menus }, pressed);
        self.dirty = true;
        self.backs.opened = None;
        if self.act(|r, s, t, busy| s.key(r, t, busy, key)) == Some(true) {
            return;
        }
        match key {
            Key::Exit => self.back_held(),
            Key::Back if self.place == Place::Home && self.focus.lifted.is_none() && self.receive.receives() => self.go(Place::Live, 0),
            _ => self.page_key(key, pressed),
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
            Place::DjiAsk | Place::VtxAsk => self.page_key(Key::Back, Key::Back),
            _ => self.go(Place::Home, 0),
        }
    }

    fn page_key(&mut self, key: Key, pressed: Key) {
        match self.place {
            Place::Home => self.first_key(key),
            Place::Live if key == Key::Back => self.go(Place::Home, 0),
            Place::Live => self.open_bar(key, pressed),
            Place::Hold if key == Key::Back => self.go(Place::Live, 0),
            Place::Hold => {}
            Place::Starting | Place::Failed | Place::Ground => self.run_key(key),
            Place::Stop => {
                let mut sel = self.sel;
                if let Some(((), wishes)) = self.turn(|r, _, t, _| r.stop_ask_key(t, &mut sel, key)) {
                    self.sel = sel;
                    self.grant_all(wishes);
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
            Place::Dji | Place::DjiPair => {
                self.notice.clear();
                let (pair, mut sel) = (self.place == Place::DjiPair, self.sel.max(0) as usize);
                let wishes = self.with_home(|h| if pair { dji_page::key_pair(&mut sel, key) } else { dji_page::key(h, &mut sel, key) });
                self.sel = sel as i32;
                self.grant_all(wishes);
            }
            Place::Name => self.typing_key(key),
            Place::Bar => self.bar_key(key, pressed),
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
    }

    fn run_key(&mut self, key: Key) {
        let mut sel = self.sel;
        if let Some(((), wishes)) = self.turn(|r, _, t, _| run_page::key(r, t, &mut sel, key)) {
            self.sel = sel;
            self.grant_all(wishes);
        }
    }

    fn list_key(&mut self, key: Key) {
        self.read_ahead();
        self.notice.clear();
        let mut nav = self.nav();
        let wishes = self.with_home(|h| list::key(h, &mut nav, key));
        self.set_nav(&nav);
        self.grant_all(wishes);
    }

    fn typing_key(&mut self, key: Key) {
        let end = self.typing.key(key);
        if end.is_some() {
            self.leave();
        }
        if end == Some(End::Keep) {
            self.keep_typed();
        }
    }
}
