//! The web page's buttons in DJI's own menus, after the tile "DJI legacy": each is a short tap of the goggles' own button
//! (home_ui::pad), so DJI's program and core.display do with it what they do with that one.
//!
//! - only for who has logged in or is on the cable, whatever flies, and only while DJI's screen is in front. That is looked at again
//!   before each tap (remote_look)
//! - never held down: a direction that the page holds is tapped again and again, for a few seconds at most, and ends with the page's
//!   last word. So nothing stays down, whatever ends
//! - Back does what it does there: in a menu DJI's program takes it, else core.display calls Home. It is tapped when it is let go;
//!   held, or when it cannot be tapped, Home comes without it
//! - the wearer comes first. The goggles' buttons are read for that only for a few seconds after one of the page's

use std::io;

use home_pages::channels::Source;
use home_pages::home::Place;
use home_pages::lease;
use home_pages::remote::Said;
use home_pages::repeat::is_direction;
use home_ui::contract::{FILE_POPUP_LOCK, PATH_RUN};
use home_ui::pad::{self, Helper, Taps, Watch};
use home_ui::{tg, Key};

use crate::remote::{LOGIN, OTHER, WEARER_MS};
use crate::{App, Places};

/// A direction that is held comes again after this, and then in these steps: a tap, and a pause as with `tg dev key`
const FIRST_MS: i64 = 500;
const NEXT_MS: i64 = 300;
/// Then it has to be pressed anew
const MOST_MS: i64 = 3000;

/// So long after the page's last button the goggles' own are read
const AWAKE_MS: i64 = 5000;

const NOT_LEGACY: &str = "DJI legacy only";
const NO_MOUSE: &str = "Buttons only";
const WEARER: &str = "Goggles in use";
const NOT_PRESSED: &str = "Not pressed";
const NO_BUTTONS: &str = "Button input unavailable";

/// A direction that the page holds
#[derive(Clone, Copy, Debug)]
struct Held {
    key: Key,
    next: i64,
    until: i64,
}

pub(crate) struct DjisKeys {
    pub(crate) taps: Box<dyn Taps>,
    pub(crate) watch: Watch,
    /// On its way
    last: Option<Key>,
    /// Back is down there, and neither let go nor held long enough
    back: bool,
    held: Option<Held>,
    awake_until: i64,
    /// What went wrong, until the page was told
    trouble: Option<&'static str>,
}

impl DjisKeys {
    pub(crate) fn new(places: &Places) -> Self {
        let taps = Box::new(Helper::of_home(&places.root.join("run/home/tap")));
        Self { taps, watch: Watch::default(), last: None, back: false, held: None, awake_until: 0, trouble: None }
    }

    /// Home is on the screen
    pub(crate) fn rest(&mut self) {
        self.taps.rest();
        (self.last, self.back, self.held, self.awake_until) = (None, false, None, 0);
    }

    fn fails(&mut self, why: &io::Error) {
        tg::log('W', &format!("button of the web page: {why}"));
        self.trouble = Some(NO_BUTTONS);
    }
}

impl App {
    /// Home is hidden behind DJI's own screen, with our panels or without
    fn is_behind_dji(&self) -> bool {
        self.screen.is_none() && self.place == Place::Live && self.places.hides && self.receive.running.source == Source::Dji
    }

    /// Nothing lies over it, and no other program has the buttons
    fn is_dji_in_front(&self) -> bool {
        let is_covered = self.program.is_some() || self.cover.away || self.over_dji.is_open() || self.is_busy();
        self.is_behind_dji() && !is_covered && !lease::is_held() && !tg::is_held(&format!("{PATH_RUN}/{FILE_POPUP_LOCK}"))
    }

    /// Why this button does nothing there, for the page. Back always does something
    fn djis_refusal(&self, said: &Said) -> Option<&'static str> {
        let key = said.held?;
        if key == Key::Back || !self.is_behind_dji() {
            return None;
        }
        if self.dji_is_ours() {
            return Some(NOT_LEGACY);
        }
        if !self.is_dji_in_front() {
            return Some(OTHER);
        }
        if !said.known {
            return Some(LOGIN);
        }
        // where the mouse is means nothing to DJI's menu, and OK would press something else
        if said.point.is_some() {
            return Some(NO_MOUSE);
        }
        self.is_the_wearers(said).then_some(WEARER)
    }

    /// The page has spoken. Why one of its buttons did nothing, or the one before. For another page: it is told so already
    pub(crate) fn djis_keys_heard(&mut self, all: &[Said]) -> Option<&'static str> {
        if self.remote.asks_known() && !self.dji_is_ours() && self.is_dji_in_front() {
            if let Err(why) = self.djis_keys.taps.ready() {
                self.djis_keys.fails(&why);
            }
            self.djis_keys.watch.open(self.now);
            if all.iter().any(|said| said.held.is_some()) {
                self.djis_keys.awake_until = self.now + AWAKE_MS;
                self.djis_watch();
            }
        }
        let why = all.iter().find_map(|said| self.djis_refusal(said));
        if why.is_some() {
            self.remote_drops();
        }
        why.or_else(|| self.djis_keys.trouble.take())
    }

    /// What the wearer did a while ago does not count
    fn djis_watch(&mut self) {
        let Some(at) = self.djis_keys.watch.look(self.now) else { return };
        let before = self.real_at;
        if self.now - at < WEARER_MS {
            self.remote_drops();
            self.wearer_presses();
        }
        self.real_at = at.max(before);
    }

    /// Whether the goggles' buttons are read now. Another program in front ends it
    fn is_djis_awake(&mut self) -> bool {
        if self.now >= self.djis_keys.awake_until {
            return false;
        }
        let why = self.remote_looked(self.remote.asks_known());
        if why.is_some() {
            self.djis_keys.awake_until = 0;
            self.remote_drops();
        }
        why.is_none()
    }

    /// Every round while Home is hidden behind DJI's screen. `None`: it is not; else whether Home comes now
    pub(crate) fn djis_keys_step(&mut self) -> Option<bool> {
        if !self.is_behind_dji() || self.dji_is_ours() {
            return None;
        }
        let now = self.now;
        if self.is_djis_awake() {
            self.djis_watch();
        }
        if let Some(said) = self.djis_keys.taps.heard() {
            let last = self.djis_keys.last.take();
            match said {
                pad::Said::Done => {}
                pad::Said::Not => {
                    self.djis_keys.watch.forget();
                    self.djis_keys.trouble = Some(NOT_PRESSED);
                }
                pad::Said::Failed => {
                    self.djis_keys.watch.forget();
                    self.djis_keys.held = None;
                    self.djis_keys.fails(&io::ErrorKind::BrokenPipe.into());
                    if last == Some(Key::Back) {
                        return Some(true);
                    }
                }
            }
        }
        // the next one waits in `remote` meanwhile
        if self.djis_keys.taps.is_busy() {
            return Some(false);
        }
        match self.remote_next() {
            Some(Key::Exit) => {
                self.djis_keys.back = false;
                return Some(true);
            }
            Some(Key::Back) => (self.djis_keys.back, self.djis_keys.held) = (true, None),
            Some(key) => {
                let goes_on = is_direction(key).then_some(Held { key, next: now + FIRST_MS, until: now + MOST_MS });
                (self.djis_keys.back, self.djis_keys.held) = (false, goes_on);
                return Some(self.djis_tap(key));
            }
            None => {}
        }
        let down = self.remote.down();
        if self.djis_keys.back && down != Some(Key::Back) {
            self.djis_keys.back = false;
            // not when the page has gone, or the wearer has pressed meanwhile
            return Some(self.remote.was_let_go() && self.djis_tap(Key::Back));
        }
        if let Some(held) = self.djis_keys.held {
            let is_over = down != Some(held.key) || now >= held.until;
            let is_due = !is_over && now >= held.next;
            self.djis_keys.held = (!is_over).then_some(Held { next: if is_due { now + NEXT_MS } else { held.next }, ..held });
            if is_due {
                return Some(self.djis_tap(held.key));
            }
        }
        Some(false)
    }

    /// Whether Home comes instead: Back leads there also without the button
    fn djis_tap(&mut self, key: Key) -> bool {
        // another program may have come since the page pressed
        if self.remote_look().is_some() {
            self.remote_drops();
            return false;
        }
        let is_back = key == Key::Back;
        let is_known = self.remote.acts_known();
        if !is_known || !self.is_dji_in_front() || !self.djis_keys.watch.sees() {
            if !is_back && is_known {
                self.djis_keys.trouble = Some(NO_BUTTONS);
            }
            return is_back;
        }
        if self.now - self.real_at < WEARER_MS {
            return false;
        }
        self.djis_keys.watch.expect(key, self.now);
        if let Err(why) = self.djis_keys.taps.tap(key) {
            self.djis_keys.fails(&why);
            return is_back;
        }
        self.djis_keys.last = Some(key);
        false
    }
}
