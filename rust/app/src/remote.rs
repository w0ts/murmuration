//! The goggles' buttons from the web page (home_pages::remote): asked here before each press whether it counts, and brought to the
//! page that is open. The real buttons always come first.

use home_pages::channels::Source;
use home_pages::home::{Place, Typed, Wish};
use home_pages::list;
use home_pages::remote::{self, Point, Said, Step};
use home_pages::spots::SECTIONS;
use home_pages::web::{self, May};
use home_ui::Key;

use crate::App;

/// While the page is there
pub(crate) const LOOK_MS: i64 = 200;
/// So long after a real button nobody else moves what the wearer is on
pub(crate) const WEARER_MS: i64 = 700;
/// So long the same press is the answer
const AGAIN_MS: i64 = 5000;
pub(crate) const OTHER: &str = "another app on screen";
const UNKNOWN: &str = "drone state unknown";
pub(crate) const AGAIN: &str = "Connection may close. Press again";
/// To a guest of a trusted network
pub(crate) const LOGIN: &str = "Log in to change";

/// What was asked about: "Connection may close. Press again"
#[derive(Debug)]
pub(crate) struct Cut {
    what: String,
    since: i64,
    /// The press that began it. Held, it is no answer to itself
    press: u64,
    /// It was answered: a number is changed step by step
    goes: bool,
}

/// Why no press from there counted when it was looked last
#[derive(Clone, Copy, Debug)]
pub(crate) struct Off {
    why: Option<&'static str>,
    at: i64,
    /// For whom
    is_known: bool,
}

impl Default for Off {
    fn default() -> Self {
        Self { why: None, at: i64::MIN / 2, is_known: false }
    }
}

impl App {
    /// Why no press of the one who presses there counts now
    pub(crate) fn remote_look(&mut self) -> Option<&'static str> {
        self.remote_look_for(self.remote.next_known())
    }

    /// `is_known`: logged in, or on the cable. Whatever flies then, every press counts that Home can get. A guest
    /// only looks while a drone is there, or may be
    pub(crate) fn remote_look_for(&mut self, is_known: bool) -> Option<&'static str> {
        let is_ours = self.screen.is_some() || (self.place == Place::Live && self.places.hides && self.program.is_none() && !self.cover.away);
        let why = match is_ours && !self.over_dji.is_open() {
            false => Some(OTHER),
            true if is_known => None,
            true => self.why_not_now(),
        };
        self.remote_off = Off { why, at: self.now, is_known };
        why
    }

    /// The same, not looked at anew for each word
    pub(crate) fn remote_looked(&mut self, is_known: bool) -> Option<&'static str> {
        let is_new = self.now - self.remote_off.at < LOOK_MS && self.remote_off.is_known == is_known;
        if is_new {
            self.remote_off.why
        } else {
            self.remote_look_for(is_known)
        }
    }

    /// What there is of drones now, read again: one may have come a moment ago
    pub(crate) fn why_not_now(&mut self) -> Option<&'static str> {
        self.act(|r, _, t, _| r.why_only_look(t)).unwrap_or(Some(UNKNOWN))
    }

    /// The same for a plain setting, see `why_no_setting`
    pub(crate) fn why_no_setting(&mut self) -> Option<&'static str> {
        self.act(|r, _, t, _| r.why_no_setting(t)).unwrap_or(Some(UNKNOWN))
    }

    /// What it has begun does not go on
    pub(crate) fn remote_drops(&mut self) {
        if self.remote.acts(self.now) {
            self.forget_press();
            self.dirty = true;
        }
        self.remote.let_go();
    }

    /// `all`: the newest word last
    pub(crate) fn web_keys(&mut self, may: May, all: &[Said]) -> String {
        let is_known = may >= May::Sure;
        let all: &[Said] = &all.iter().map(|said| Said { known: is_known, ..*said }).collect::<Vec<_>>();
        let is_onlooker = self.remote.is_an_onlooker(all);
        if is_onlooker && may == May::Read {
            return web::show_keys("not now", false, self.now);
        }
        let Some(said) = all.last().copied().filter(|_| may != May::Read) else {
            self.remote_drops();
            self.remote.refuse(all);
            return web::show_keys("not now", false, self.now);
        };
        // another browser only looks: the one that presses goes on
        if is_onlooker {
            let why = self.remote_looked(is_known).filter(|_| !is_known);
            return web::show_keys(why.unwrap_or(""), false, self.now);
        }
        let scroll = said.scroll();
        let why = if scroll.is_some() { self.remote_look_for(is_known) } else { self.remote_looked(is_known) };
        let asks = scroll.is_none() && self.asks_something();
        let is_there = |s: &Said| s.point.map_or_else(|| self.is_meant(asks, s.page), |p| p.page == self.spots.page());
        let is_late = scroll.is_none() && self.remote.misses(all, is_there);
        let is_old = scroll.is_none() && self.remote.is_late(all, self.now);
        match (why, scroll) {
            // what was pressed after one that missed, or came too late, was meant for where that one leads
            (None, None) if !is_old && !is_late => {
                all.iter().for_each(|said| self.remote_hears(*said));
            }
            (None, Some((key, p))) => {
                if self.remote.scrolls(said, self.now) && self.spots.has(p.page) && !self.is_the_wearers(&said) {
                    self.scroll(key, p);
                }
            }
            _ => {
                self.remote_drops();
                self.remote.refuse(all);
            }
        }
        let is_late = is_late || is_old || scroll.is_some_and(|(_, p)| !self.spots.has(p.page));
        // to who is known it is said at the press, and the buttons stay
        let answer = web::show_keys(why.filter(|_| !is_known).unwrap_or(""), is_late, self.now);
        if let Some(why) = why.filter(|_| is_known && all.iter().any(|s| s.held.is_some())) {
            return web::with_no(answer, why);
        }
        match why.map_or_else(|| self.djis_keys_heard(all), |_| None) {
            Some(no) => web::with_no(answer, no),
            None => answer,
        }
    }

    /// It was meant for what was there before the wearer pressed, however long it was on its way
    pub(crate) fn is_the_wearers(&self, said: &Said) -> bool {
        said.when(self.now) - self.real_at < WEARER_MS
    }

    fn remote_hears(&mut self, said: Said) {
        // one that is only said again ends no newer one
        let is_new = self.remote.is_new(&said);
        self.remote.hear(said, self.now);
        if is_new && self.is_the_wearers(&said) {
            self.remote_drops();
        }
    }

    /// The wearer's next press would be the answer
    pub(crate) fn is_question(&mut self) -> bool {
        let nav = self.nav();
        self.with_home(|h| list::asks(h, &nav))
    }

    /// Whatever is asked, also over a picture and by itself
    fn asks_something(&mut self) -> bool {
        const ASKS: [Place; 6] = [Place::Ground, Place::Failed, Place::Stop, Place::PlayAsk, Place::DjiAsk, Place::VtxAsk];
        ASKS.contains(&self.place) || self.search.is_open() || self.is_question()
    }

    /// A row further, where Up and Down only move along a page. Elsewhere, at its end, and while the wearer presses: nothing
    fn scroll(&mut self, key: Key, p: Point) {
        // DJI's have rows, too
        let is_djis = matches!(self.place, Place::Dji | Place::DjiPair);
        let is_free = is_djis || matches!(self.place, Place::Home | Place::Channel | Place::Clips);
        let is_list = is_free || (Place::list(self.place as i32).is_some() && !self.is_question());
        let is_held = self.press_waits() || self.now - self.real_at < WEARER_MS;
        if !is_list || self.screen.is_none() || self.is_covered_page() || is_held {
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
        if !is_djis && !self.goes_on(key) {
            self.rail = was;
            return;
        }
        self.remote.scrolled(self.now);
        self.here_key();
        (self.key_at, self.pressed_at) = (self.now, self.now);
        self.key(key);
        // Left still leads to the list of sections
        self.fresh = fresh && self.is_section();
    }

    /// Another page is on the screen. A way neither leads to a question nor on from one: its answer is meant for nothing else, and it may
    /// have gone by itself
    pub(crate) fn remote_goes_on(&mut self, page: i64) {
        let (now, first) = self.remote_way;
        if page != now {
            let asks = self.asks_something();
            let had_asked = std::mem::replace(&mut self.remote_asked, asks);
            let goes_on = self.remote.acts(self.now) && !asks && !had_asked;
            self.remote_way = (page, if goes_on { first } else { page });
        }
    }

    /// Whether a button was pressed for the page that is open: with that one in the browser's picture, or on the way that the presses
    /// before it have led. The picture comes later than who knows the way presses. A question is answered only by who has seen it: with
    /// its own number. `None`: the browser had none in its picture
    fn is_meant(&self, asks: bool, page: Option<i64>) -> bool {
        let now = self.spots.page();
        if asks {
            return page == Some(now);
        }
        page.is_none_or(|page| self.spots.has(page) || (self.remote_way.1..=now).contains(&page))
    }

    fn is_for_it(&mut self, page: Option<i64>) -> bool {
        let asks = self.asks_something();
        self.is_meant(asks, page)
    }

    /// Whether the press that is due now is for what is on the screen
    fn is_for_this_page(&mut self, key: Key) -> bool {
        // the press before this one, or the core, may have led to another page that is not drawn yet
        self.spots_step(None);
        let Some(p) = self.remote.point() else {
            // Back that is held on is still the same press
            return key == Key::Exit || self.is_for_it(self.remote.page());
        };
        if self.place == Place::Name && self.typed.as_ref().is_some_and(|(typed, _)| self.is_for_login(*typed)) {
            // the mouse would move what the wearer types with
            (self.typing.why, self.dirty) = (LOGIN, true);
            return false;
        }
        self.point_at(p)
    }

    /// The next press, if it counts
    pub(crate) fn remote_next(&mut self) -> Option<Key> {
        let is_down = self.remote.down().is_some();
        if (self.remote.is_due() || (is_down && self.now - self.remote_off.at >= LOOK_MS)) && self.remote_look().is_some() {
            self.remote_drops();
            return None;
        }
        let was = self.remote.acts(self.now);
        match self.remote.step(self.now) {
            Step::Nothing => None,
            Step::Lost => {
                if was {
                    self.forget_press();
                    self.dirty = true;
                }
                None
            }
            Step::Press(key) => {
                if !self.is_for_this_page(key) {
                    self.remote_drops();
                    return None;
                }
                Some(key)
            }
        }
    }

    /// That one counts, and nobody else's for a while
    pub(crate) fn wearer_presses(&mut self) {
        self.remote.yields();
        self.real_at = self.now;
        self.remote_way.1 = self.spots.page();
    }

    /// Home is on the screen. `key`, `held`: of the real buttons
    pub(crate) fn with_remote(&mut self, key: Option<Key>, held: Option<Key>) -> (Option<Key>, Option<Key>) {
        if key.is_some() || held.is_some() {
            // a tile that the page holds must not open by a real button
            self.remote_drops();
            self.wearer_presses();
            return (key, held);
        }
        (self.remote_next(), self.remote.down())
    }

    /// Home is hidden behind a picture. Whether Back was pressed; the others wait in `remote_asks`
    pub(crate) fn remote_over_picture(&mut self) -> bool {
        if self.screen.is_some() {
            return false;
        }
        if let Some(comes) = self.djis_keys_step() {
            self.remote_asks = None;
            return comes;
        }
        let key = self.remote_next();
        if key == Some(Key::Back) {
            return true;
        }
        self.remote_asks = key.filter(|k| *k != Key::Exit && self.receive.running.source != Source::Dji);
        false
    }

    /// Pressed on the page, this may end the connection to it, and nobody there could undo that: it is done when it is pressed again
    pub(crate) fn remote_asks_again(&mut self, wish: &Wish) -> bool {
        // in Settings of the web page the browser has asked already
        if self.web.browser.acts || !self.remote.acts(self.now) {
            return false;
        }
        let (place, at) = (self.place, self.at);
        let Some(what) = self.with_home(|h| remote::cuts(h, place, at, wish)) else { return false };
        let is_new = self.is_new_cut(what);
        if is_new {
            self.say(AGAIN);
        }
        is_new
    }

    /// The same for the text that was typed there
    pub(crate) fn remote_asks_again_typed(&mut self) -> bool {
        if !self.remote.acts(self.now) {
            return false;
        }
        let (at, typed) = (self.at, self.typed.clone());
        let what = typed.and_then(|(typed, key)| self.with_home(|h| remote::cuts_typed(h, at, typed, &key)));
        what.is_some_and(|what| self.is_new_cut(what))
    }

    /// Whether it is still to be asked about. Only a later press is the answer
    fn is_new_cut(&mut self, what: String) -> bool {
        let (now, press) = (self.now, self.remote.press());
        let before = self.remote_cuts.take().filter(|c| c.what == what && now - c.since <= AGAIN_MS);
        let goes = before.as_ref().is_some_and(|c| c.goes || c.press != press);
        // what was turned off is asked about again
        if !goes || what.contains(" set ") {
            self.remote_cuts = Some(Cut { what, since: now, press, goes });
        }
        !goes
    }

    /// The login belongs to who has it, or holds the goggles: not to a guest of a trusted network
    pub(crate) fn is_for_login(&self, typed: Typed) -> bool {
        matches!(typed, Typed::User | Typed::Password) && self.is_of_a_guest()
    }

    /// What happens now is wanted by a browser that is logged in, or on the cable: on the page "Screen", or in Settings
    pub(crate) fn is_of_the_known(&self) -> bool {
        self.acts_known() == Some(true)
    }

    /// With which right it is done: that of the request that is answered, else that of the press. `None`: the wearer, or nobody
    fn acts_known(&self) -> Option<bool> {
        if self.web.browser.acts || self.web.is_asked {
            return Some(!self.web.is_guest);
        }
        self.remote.acts(self.now).then(|| self.remote.acts_known())
    }

    /// A button of the page "Screen", pressed by a guest of a trusted network
    pub(crate) fn is_of_a_guest(&self) -> bool {
        !self.web.browser.acts && self.acts_known() == Some(false)
    }
}
