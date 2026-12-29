//! The goggles' buttons from the web page (home_pages::remote): asked here before each press whether it counts, and brought to the
//! page that is open. The real buttons always come first.

use home_pages::channels::Source;
use home_pages::home::{Place, Typed, Wish};
use home_pages::remote::{self, Point, Said, Step};
use home_pages::spots::SECTIONS;
use home_pages::up_down::Where;
use home_pages::web::{self, May};
use home_ui::Key;

use crate::App;

pub(crate) const NOT_HERE: &str = "On goggles only";
/// While the page is there
const LOOK_MS: i64 = 200;
/// So long after a real button nobody else moves what the wearer is on
const WEARER_MS: i64 = 700;
const OTHER: &str = "another app on screen";
const UNKNOWN: &str = "drone state unknown";

impl App {
    /// Why no press from there counts now
    fn remote_look(&mut self) -> Option<&'static str> {
        let is_ours = self.screen.is_some() || (self.place == Place::Live && self.places.hides && self.program.is_none() && !self.cover.away);
        let why = if is_ours && !self.over_dji.is_open() { self.act(|r, _, t, _| r.why_only_look(t)).unwrap_or(Some(UNKNOWN)) } else { Some(OTHER) };
        self.remote_off = (why, self.now);
        why
    }

    /// What it has begun does not go on
    fn remote_drops(&mut self) {
        if self.remote.acts(self.now) {
            (self.pressed, self.recordings.shown.pressed_at) = (None, None);
            self.dirty = true;
        }
        self.remote.let_go();
    }

    pub(crate) fn web_keys(&mut self, may: May, said: Said) -> String {
        if may == May::Read {
            self.remote_drops();
            return web::show_keys("not now", false);
        }
        let scroll = said.scroll();
        let why = if scroll.is_some() || self.now - self.remote_off.1 >= LOOK_MS { self.remote_look() } else { self.remote_off.0 };
        match (why, scroll) {
            (None, None) => self.remote.hear(said, self.now),
            (None, Some((key, p))) => {
                if self.remote.scrolls(said, self.now) && self.spots.has(p.page) {
                    self.scroll(key, p);
                }
            }
            (Some(_), _) => self.remote_drops(),
        }
        let is_late = said.point.is_some_and(|p| if scroll.is_some() { !self.spots.has(p.page) } else { p.page != self.spots.page() });
        web::show_keys(why.unwrap_or(""), is_late)
    }

    /// A row further, where Up and Down only move along a page. Elsewhere, at its end, and while the wearer presses: nothing
    fn scroll(&mut self, key: Key, p: Point) {
        let is_list = matches!(self.place, Place::Home | Place::Channel | Place::Clips) || Place::list(self.place as i32).is_some();
        let is_held = self.pressed.is_some() || self.recordings.shown.pressed_at.is_some() || self.now - self.real_at < WEARER_MS;
        if !is_list || !remote::fits(self.place, key, false) || self.screen.is_none() || self.search.is_open() || is_held {
            return;
        }
        let (was, fresh) = (self.rail, self.fresh || self.rail);
        if self.is_section() {
            // there another row is another page
            if self.spots.under(p.x, p.y).is_some_and(|s| s.line == SECTIONS) {
                return;
            }
            self.rail = false;
        }
        if !self.goes_on(key) {
            self.rail = was;
            return;
        }
        self.remote.scrolled(self.now);
        self.here_key();
        self.key_at = self.now;
        // the page follows the hand, however the joystick is set
        let pressed = self.meant(Where::Menus, key);
        self.key(pressed);
        // Left still leads to the list of sections
        self.fresh = fresh && self.is_section();
    }

    /// The next press, if it counts
    fn remote_next(&mut self) -> Option<Key> {
        let is_down = self.remote.down().is_some();
        if (self.remote.is_due() || (is_down && self.now - self.remote_off.1 >= LOOK_MS)) && self.remote_look().is_some() {
            self.remote_drops();
            return None;
        }
        let was = self.remote.acts(self.now);
        match self.remote.step(self.now) {
            Step::Nothing => None,
            Step::Lost => {
                if was {
                    (self.pressed, self.recordings.shown.pressed_at) = (None, None);
                    self.dirty = true;
                }
                None
            }
            Step::Press(key) => {
                let secret = self.typing.secret || !matches!(self.typed, Some((Typed::Name | Typed::RadioName | Typed::Part | Typed::Service, _)));
                let fits = remote::fits(self.place, key, self.place == Place::Name && secret) && (!self.search.is_open() || key == Key::Back);
                if !fits {
                    self.say(NOT_HERE);
                    return None;
                }
                if self.remote.point().is_some_and(|p| !self.point_at(p)) {
                    self.remote_drops();
                    return None;
                }
                Some(key)
            }
        }
    }

    /// Home is on the screen. `key`, `held`: of the real buttons
    pub(crate) fn with_remote(&mut self, key: Option<Key>, held: Option<Key>) -> (Option<Key>, Option<Key>) {
        if key.is_some() || held.is_some() {
            // a tile that the page holds must not open by a real button
            self.remote_drops();
            self.remote.yields();
            self.real_at = self.now;
            return (key, held);
        }
        (self.remote_next(), self.remote.down())
    }

    /// Home is hidden behind a picture. Whether Back was pressed; the others wait in `remote_asks`
    pub(crate) fn remote_over_picture(&mut self) -> bool {
        if self.screen.is_some() {
            return false;
        }
        let key = self.remote_next();
        if key == Some(Key::Back) {
            return true;
        }
        self.remote_asks = key.filter(|k| *k != Key::Exit && self.receive.running.source != Source::Dji);
        false
    }

    /// Whether this wish may be granted: always, if it does not come from the page
    pub(crate) fn remote_may(&mut self, wish: &Wish) -> bool {
        if !self.remote.acts(self.now) {
            return true;
        }
        let (place, at) = (self.place, self.at);
        self.with_home(|h| remote::may(h, place, at, wish))
    }
}
