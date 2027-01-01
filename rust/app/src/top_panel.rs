//! Up at the upper edge of Home and its pages: the panel with the goggles' own tiles (home_pages::top_panel) over the page, which stays
//! as it is below. And those tiles in the panel over a receiver's picture.
//!
//! It opens only with a push of its own: a direction that is held ends at the edge, as ever.

use home_pages::first::Line;
use home_pages::home::Place;
use home_pages::services::SHARE;
use home_pages::top_panel::{self, Sees, Sharing, Then, TopPanel, AGAIN_MS, FIRST_AGAIN_MS};
use home_pages::{bar, dji_page, dji_set, gallery, grid, list};
use home_ui::{Canvas, Key};

use crate::picture::row;
use crate::{remote, App};

/// DJI's part looks four times a second
const LOOK_MS: i64 = 200;
const OFF: &str = "Off";

#[derive(Default)]
pub(crate) struct Top {
    pub(crate) panel: Option<TopPanel>,
    /// Over which page it was opened
    over: (Place, usize),
    /// When Up was last pressed, or came again while it was held
    up_at: Option<i64>,
    /// "Goggles view" when it was last not off
    used: String,
    next_look: i64,
}

impl App {
    /// Something lies over the page that is open: that has the buttons
    pub(crate) fn is_covered_page(&self) -> bool {
        self.search.is_open() || self.top.panel.is_some()
    }

    /// Up was pressed, or goes on while it is held. Whether it is a push of its own. Before this press is noted as one that is down
    pub(crate) fn is_new_up(&mut self) -> bool {
        let gap = self.top.up_at.replace(self.now).map_or(i64::MAX, |at| self.now - at);
        let lets_go = self.lets_go[0];
        if lets_go.is_told() {
            gap > AGAIN_MS && !lets_go.is_down(Key::Up)
        } else {
            gap > FIRST_AGAIN_MS
        }
    }

    /// The joystick is on the uppermost of a page of ours, and nothing else is going on: no question, no text, no recording, no photo, no
    /// tile that is moved, no receiver that begins or ends
    pub(crate) fn top_would_open(&mut self) -> bool {
        let is_busy = self.press_waits() || self.backs.hold.counts();
        if self.is_covered_page() || is_busy {
            return false;
        }
        let (at, sel) = (usize::try_from(self.sel).ok(), row(self.sel));
        match self.place {
            Place::Home => self.focus.lifted.is_none() && self.focus.line == Line::Top,
            Place::Channel => {
                let mut to = at;
                at.is_some() && self.with_home(|h| grid::key(h, &mut to, Key::Up)).is_empty() && to == at
            }
            Place::Dji | Place::DjiPair => {
                let (mut to, is_pair) = (sel, self.place == Place::DjiPair);
                self.with_home(|h| if is_pair { dji_page::key_pair(&mut to, Key::Up) } else { dji_page::key(h, &mut to, Key::Up) });
                to == sel
            }
            Place::Clips => self.sel == gallery::SETTING,
            place if Place::list(place as i32).is_some() => {
                let nav = self.nav();
                self.with_home(|h| list::is_at_top(h, &nav))
            }
            _ => false,
        }
    }

    pub(crate) fn open_top(&mut self) {
        self.notice.clear();
        self.top.panel = Some(TopPanel::open(self.now));
        self.top.over = (self.place, self.at);
        self.look_at_display();
        self.dirty = true;
    }

    pub(crate) fn close_top(&mut self) {
        self.dirty |= self.top.panel.take().is_some();
    }

    fn with_top<T>(&self, then: impl FnOnce(&Sees) -> T) -> T {
        // sharing shows no receiver's picture yet
        let sharing = (!self.is_over_picture()).then(|| Sharing { view: top_panel::view(&self.core.now), used: &self.top.used });
        then(&Sees { now: self.now, set: &self.display, sharing, notice: &self.notice })
    }

    pub(crate) fn top_key(&mut self, key: Key) {
        let Some(mut panel) = self.top.panel else { return };
        self.dirty = true;
        let then = self.with_top(|s| panel.key(s, key));
        self.top.panel = Some(panel);
        self.notice.clear();
        match then {
            Then::Stay => {}
            Then::Close => self.close_top(),
            Then::Wish(wish) => self.grant(wish),
        }
    }

    pub(crate) fn top_goes_on(&self, key: Key) -> bool {
        self.top.panel.is_some_and(|panel| self.with_top(|s| panel.goes_on(s, key)))
    }

    pub(crate) fn draw_top(&self, c: &mut impl Canvas) {
        if let Some(panel) = self.top.panel {
            self.with_top(|s| panel.draw(c, s));
        }
    }

    // ---- what the tiles are set to ----

    /// A guest of a trusted network looks, and changes nothing of the goggles
    pub(crate) fn set_display(&mut self, kind: usize, up: bool) {
        if self.is_of_a_guest() {
            return self.say(remote::LOGIN);
        }
        self.dirty = true;
        if let Err(why) = self.display.step(kind, up, self.now) {
            self.say(why);
        }
    }

    pub(crate) fn set_view(&mut self, view: &str) {
        if self.is_of_a_guest() {
            return self.say(remote::LOGIN);
        }
        self.ask_of(Some(SHARE), "set", "view", view);
    }

    /// The services have said something new
    pub(crate) fn note_view(&mut self) {
        if let Some(view) = top_panel::view(&self.core.now).filter(|v| !v.is_empty() && *v != OFF && *v != self.top.used) {
            self.top.used = view.into();
        }
    }

    fn look_at_display(&mut self) {
        self.top.next_look = self.now + LOOK_MS;
        let answers = self.dji_answers();
        let (was, waited) = (self.display.choices.clone(), self.display.is_waiting());
        let said = self.display.look(answers, self.now);
        self.dirty |= was != self.display.choices || waited != self.display.is_waiting();
        // nobody reads it once the panel is closed
        if let Some(why) = said.filter(|_| self.shows_display()) {
            self.say(why);
        }
    }

    fn shows_display(&self) -> bool {
        self.top.panel.is_some() || (self.place == Place::Bar && self.bar.kind == bar::Kind::Recorder)
    }

    /// Every round
    pub(crate) fn top_tick(&mut self) {
        if let Some(panel) = self.top.panel {
            // a service may ask on the page that is open: it is seen at once
            let is_gone = self.search.is_open() || self.top.over != (self.place, self.at) || self.is_question();
            if is_gone || panel.is_over(self.now) {
                self.close_top();
            }
        }
        if self.now >= self.top.next_look && (self.shows_display() || self.display.is_waiting()) {
            self.look_at_display();
        }
    }

    pub(crate) fn begin_display(&mut self) {
        let boot = self.radio.as_ref().map_or("", |r| r.boot());
        self.display = dji_set::DjiSet::new(&self.places.root, boot);
    }
}
