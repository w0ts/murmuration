//! Whether Home is on the screen. It is, except while a picture is live or another program has the screen.

use std::fs;

use home_pages::back;
use home_pages::home::Place;
use home_pages::kit::area;
use home_pages::parts::screen_is_taken;
use home_pages::repeat::LetsGo;
use home_pages::{lease, notes};
use home_ui::{tg, Key, Screen, HEIGHT, WIDTH};

use crate::{App, Over, Step, NOT_SAVED, SHOW_MS};

const OPEN_AGAIN_MS: i64 = 1000;
const PROGRAM_STARTS_MS: i64 = 8000;
const COVER_MS: i64 = 200;
/// A phone that is turned gets a new picture: Home is not back for that moment
const COVER_GONE_MS: i64 = 1000;
/// In the file "show": Settings, not the first page
pub(crate) const SHOW_SETTINGS: &str = "settings";

/// What another Home asked for, which Back or Left started
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Home,
    Settings,
}

impl App {
    /// Taken away
    fn asked_to_show(&self) -> Option<Asked> {
        let file = self.places.show();
        let what = notes::beginning(&file, 15)?;
        fs::remove_file(file).ok()?;
        Some(if what.starts_with(SHOW_SETTINGS) { Asked::Settings } else { Asked::Home })
    }

    /// Who asked before did not mean what is there now
    pub(crate) fn forget_asked(&self) {
        // mostly there is none
        let _ = fs::remove_file(self.places.show());
    }

    pub(crate) fn hide(&mut self) {
        self.forget_press();
        self.close_top();
        self.focus.put_back();
        self.lets_go.iter_mut().for_each(LetsGo::lost);
        let for_receiver = self.has_radio();
        self.room.leave(for_receiver, self.now);
        if let Some(mut screen) = self.screen.take() {
            self.quit |= screen.is_told_to_end();
        }
    }

    /// A program with a page of its own can only open it while nobody else has one
    fn program_step(&mut self) {
        let Some(mut p) = self.program.take() else { return };
        let Some(until) = p.until else {
            self.hide();
            p.until = Some(self.now + PROGRAM_STARTS_MS);
            let e = &mut self.parts.list[p.part].entries[p.entry];
            match e.press(self.now) {
                Ok(()) => self.program = Some(p),
                Err(why) => {
                    tg::log('E', &format!("cannot ask for {}: {why}", e.id));
                    self.say(NOT_SAVED);
                }
            }
            return;
        };
        let taken = screen_is_taken(&self.parts.list[p.part].id);
        let waits = !p.has_it && !taken && self.now < until;
        if taken || waits {
            p.has_it |= taken;
            self.program = Some(p);
            return;
        }
        if !p.has_it {
            let label = &self.parts.list[p.part].entries[p.entry].label;
            let line = format!("{} did not start. See Logs", home_pages::scan::cut(label, 40));
            self.say(line);
        }
        self.forget_asked(); // a Back in there was not for us
    }

    /// A picture that is not a receiver's: those are started and ended from here, and have a page of their own
    fn is_covered(&mut self) -> bool {
        if self.has_radio() {
            self.cover.is = false;
        } else if self.now >= self.next.cover {
            self.next.cover = self.now + COVER_MS;
            if lease::is_held() {
                (self.cover.at, self.cover.is) = (self.now, true);
            } else {
                self.cover.is = (self.cover.away || self.cover.over.is_some()) && self.now - self.cover.at < COVER_GONE_MS;
            }
        }
        self.cover.is
    }

    /// Out of the way while such a picture is there, and back on the same page when it has ended. Its keys, Back too, are that
    /// program's. A question about an aircraft is answered first. Whether Home is not visible now
    fn away_step(&mut self) -> bool {
        let was = self.cover.away;
        self.cover.away = false;
        // the picture is there for us
        if matches!(self.place, Place::Live | Place::Play) {
            self.cover.over = None;
            return false;
        }
        if !self.is_covered_since(was) {
            if was {
                tg::log('I', "the picture has ended: back");
            }
            self.cover.over = None;
            return false;
        }
        if self.cover.over == Some(Over::Settings(self.place)) {
            self.cover.over = None;
        }
        if self.cover.over.is_some() || self.search.is_open() || matches!(self.place, Place::Ground | Place::DjiAsk | Place::VtxAsk) {
            return false;
        }
        if !was {
            tg::log('I', "another program shows a picture: out of its way");
            self.hide();
            self.forget_asked();
        }
        match self.asked_to_show() {
            None => self.cover.away = true,
            Some(Asked::Home) => self.cover.over = Some(Over::Asked),
            Some(Asked::Settings) => {
                let in_settings = self.is_section() || matches!(self.place, Place::Part | Place::Service);
                let back = if in_settings { Place::Home } else { self.place };
                self.cover.over = Some(Over::Settings(back));
                self.settings_from(back);
            }
        }
        self.cover.away
    }

    fn is_covered_since(&mut self, was_away: bool) -> bool {
        self.cover.away = was_away;
        let covered = self.is_covered();
        self.cover.away = false;
        covered
    }

    /// Whether Left over the picture is refused. A link that is not known does not refuse it: settings_over() asks. Without the switch
    /// nobody can answer
    pub(crate) fn no_settings(&mut self) -> bool {
        let no = !self.is_of_the_known() && self.act(|r, _, t, _| r.no_settings(t)) != Some(false);
        if no {
            tg::log('I', "Left: a DJI drone is there: no settings over its picture");
        }
        no
    }

    /// Settings, or one of its sections, over the picture. Nobody knows of DJI's link: the question first. Its Cancel leads to the picture,
    /// as Back out of Settings does
    pub(crate) fn settings_over(&mut self, place: Place, section: Option<(Place, usize)>) {
        self.trail.clear();
        (self.place, self.sel) = (place, 0);
        if !self.is_of_the_known() && self.act(|r, _, t, _| r.asks_for_settings(t, section)) == Some(true) {
            tg::log('I', "Settings: DJI's link is not known: a question");
            self.trail.push(Step { place, sel: 0, at: 0 });
            return;
        }
        self.settings_from(place);
        if let Some((place, at)) = section {
            self.section(place, at);
        }
    }

    /// While a picture is live. Whether Home stays out of its way
    fn live_step(&mut self) -> bool {
        if self.screen.is_some() {
            self.forget_asked(); // asked while it was visible: means nothing now
        }
        let mut asked = self.asked_to_show();
        if asked == Some(Asked::Settings) && self.no_settings() {
            asked = None;
        }
        if asked == Some(Asked::Home) && self.turn(|r, _, t, _| r.flight_quiet(t)).is_some_and(|(quiet, _)| quiet) {
            tg::log('I', "Back again right after it was closed in flight: not opened");
            asked = None;
        }
        if asked != Some(Asked::Settings) {
            let afar = self.remote_over_picture();
            asked = self.back_opens(asked.is_some() || afar).then_some(Asked::Home);
            if self.place != Place::Live {
                return false; // held
            }
        }
        match asked {
            Some(Asked::Settings) => self.settings_over(Place::Live, None),
            Some(Asked::Home) => {
                self.go(Place::Home, 0);
                self.backs.shows = true;
            }
            None => {
                if self.screen.is_some() {
                    self.turn(|r, _, t, _| r.flight_closed(t));
                }
                self.hide();
                self.pair_step();
                return true;
            }
        }
        false
    }

    /// Whether it is visible now
    pub(crate) fn screen_step(&mut self) -> bool {
        self.program_step();
        if self.program.is_some() || self.away_step() {
            return false;
        }
        if self.place == Place::Live && self.places.hides && self.live_step() {
            return false;
        }
        if self.screen.is_some() && self.place == Place::Home && back::is_early(self.backs.opened, self.now) && self.asked_to_show() == Some(Asked::Home) {
            self.key(Key::Back);
        }
        let frame = self.frame().filter(|_| self.places.hides);
        if self.screen.is_some() && frame != self.frame {
            self.hide();
            self.next.screen = 0;
        }
        if self.screen.is_some() {
            return true;
        }
        if self.now < self.next.screen {
            return false;
        }
        self.frame = frame;
        self.open();
        self.screen.is_some()
    }

    /// Over whatever is on the screen, DJI's own or a receiver's picture
    pub(crate) fn open(&mut self) {
        self.takes(SHOW_MS);
        let b = self.frame.unwrap_or(area(0, 0, WIDTH, HEIGHT));
        self.screen = Screen::open(c"home", b.x, b.y, b.w, b.h);
        self.forget_press();
        self.life.blind(self.screen.is_none());
        self.arrows.forget();
        self.djis_keys.rest();
        self.lets_go.iter_mut().for_each(LetsGo::lost);
        self.takes(0);
        self.dirty = true;
        self.now = tg::now();
        self.next.screen = self.now + OPEN_AGAIN_MS;
        if std::mem::take(&mut self.backs.shows) {
            self.backs.opened = Some(self.now);
            if let Some(screen) = &mut self.screen {
                screen.early_back(); // the second Back may come at once
            }
        }
    }
}
