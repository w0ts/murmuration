//! What is looked at again and again: the battery, the services, the parts, the logs.

use home_pages::home::Place;
use home_pages::logs::{self, Level};
use home_pages::parts::{self, HOME};
use home_pages::plugins::Plugins;
use home_pages::services::{Phase, Service, Tone};
use home_pages::{health, notes, service_page};
use home_ui::contract::PATH_CONFIG;
use home_ui::tg;

use crate::receiver::wall;
use crate::App;

const PARTS_MS: i64 = 1000;
const READINGS_MS: i64 = 2000;
const LOG_MS: i64 = 1500;
const GIVEN_MS: i64 = 500;
const ERRORS: usize = 3;
const GIVEN: u64 = 1023;
/// On the page of the logs the lines begin after so many rows
const LINES_FROM: i32 = 3;

/// Something to do, or that went wrong
fn news(s: &Service) -> &str {
    match s.phase {
        Phase::Failed => &s.why,
        Phase::On if s.tone >= Tone::Warning => &s.text,
        _ => "",
    }
}

impl App {
    pub(crate) fn tick(&mut self) {
        self.djis_keys.taps.mend();
        self.battery_tick();
        self.services_tick();
        self.held_tick();
        if self.screen.is_some() {
            self.parts_tick();
            self.log_tick();
        }
        self.receiver_tick();
        self.all_drones_tick();
        self.dji_off_tick();
        self.auto_record_tick();
        self.calls_tick();
        self.files_step();
        self.drone_tick();
        self.radio_wish_tick();
        self.turn_tick();
        self.bar_tick();
        self.top_tick();
        self.card_tick();
        self.naming_tick();
        self.clearing_tick();
        self.making_tick();
        self.play_tick();
        self.given_tick();
    }

    fn battery_tick(&mut self) {
        /// Hidden: only for how long it lasts
        const EVERY_MS: [i64; 2] = [60_000, 10_000];
        if self.now < self.battery.next {
            return;
        }
        self.battery.next = self.now + EVERY_MS[usize::from(self.screen.is_some())];
        let found = tg::battery().filter(|b| (0..=100).contains(&b.percent));
        let (percent, charging) = (found.map(|b| b.percent), found.is_some_and(|b| b.charging));
        self.meter.battery.note(percent.unwrap_or(-1), charging, self.now);
        let minute = wall() / 60;
        self.dirty |= (percent, charging, minute) != (self.battery.percent, self.battery.charging, self.battery.minute);
        (self.battery.percent, self.battery.charging, self.battery.minute) = (percent, charging, minute);
    }

    /// It is said once, on whatever page the user is, and goes when it is over. The service's own page shows it already
    pub(crate) fn tell_news(&mut self) {
        let here = (self.place == Place::Service).then_some(self.at);
        self.told.resize(self.told.len().max(self.core.now.list.len()), String::new());
        let (mut lines, mut over) = (Vec::new(), Vec::new());
        for (i, (s, told)) in self.core.now.list.iter().zip(&mut self.told).enumerate() {
            let news = news(s);
            if told != news {
                over.push(format!("{}: {told}", s.name));
                news.clone_into(told);
                if !news.is_empty() && here != Some(i) {
                    lines.push(format!("{}: {news}", s.name));
                }
            }
        }
        over.iter().for_each(|line| self.unsay(line));
        lines.into_iter().for_each(|line| self.say(line));
    }

    fn service_shown(&self) -> Option<&Service> {
        self.core.now.list.get(self.at).filter(|_| self.place == Place::Service)
    }

    fn services_tick(&mut self) {
        let shown = self.service_shown();
        let row = shown.and_then(|s| service_page::row_at(s, usize::try_from(self.sel).unwrap_or(0))).map(str::to_owned);
        let coded = shown.is_some_and(|s| s.wants_code().is_some());
        if !self.core.step(&self.places.core, self.now) {
            return;
        }
        self.note_view();
        let place = self.service_shown().zip(row).and_then(|(s, row)| service_page::place_of(s, &row));
        self.sel = place.map_or(self.sel, |i| i as i32);
        if let Some(wish) = self.service_shown().filter(|_| !coded).and_then(service_page::code) {
            self.grant(wish);
        }
        if self.core.left_out != std::mem::replace(&mut self.left_out, self.core.left_out) && self.left_out > 0 {
            tg::log('W', &format!("services: {} left out, there is room for {}", self.left_out, self.core.now.list.len()));
        }
        self.tell_news();
        let said = std::mem::take(&mut self.core.said);
        if !said.is_empty() {
            self.say(said);
        }
        self.dirty = true;
    }

    /// The Mac, or a browser, may have changed them
    pub(crate) fn look_at_plugins(&mut self) {
        let now = Plugins::load();
        if now != self.plugins {
            (self.plugins, self.dirty) = (now, true);
        }
    }

    /// What is always included and was switched off with a version before this one
    pub(crate) fn bring_plugins_back(&mut self) {
        match self.plugins.bring_back() {
            Ok(false) => {}
            Ok(true) => {
                tg::log('I', "plugins: what is always included is on again from the next start");
                self.look_at_plugins();
            }
            Err(why) => tg::log('W', &format!("plugins: what is always included stays off: {why}")),
        }
    }

    /// Only while somebody can see it: the switches and status files each second, the rest where it is shown
    fn parts_tick(&mut self) {
        if self.now >= self.next.parts {
            self.next.parts = self.now + PARTS_MS;
            self.dirty |= self.parts.look(self.now);
            // tgd puts the last good ones back while Home runs
            if matches!(self.place, Place::Plugins | Place::Status) {
                self.look_at_plugins();
            }
        }
        if !self.is_section() || self.now < self.next.readings {
            return;
        }
        self.next.readings = self.now + READINGS_MS;
        let slot = self.slot_now();
        self.readings = self.meter.take(self.now, slot).into();
        self.health = health::load();
        if self.place == Place::Status {
            self.errors = self.parts.errors(&mut self.log_errors, ERRORS);
        }
        self.dirty = true;
    }

    // ---- the logs ----

    /// It stands still while a line is looked at
    fn log_tick(&mut self) {
        if self.place == Place::Logs && self.sel < LINES_FROM && self.now >= self.next.log {
            self.next.log = self.now + LOG_MS;
            self.load_log();
        }
    }

    /// One that is gone: the first
    pub(crate) fn load_log(&mut self) {
        let all = self.parts.logs();
        self.log.file = if self.log.file < all.len() { self.log.file } else { 0 };
        self.logs = all.get(self.log.file).map(|l| logs::load(&l.path, self.log.level, &self.log.who)).unwrap_or_default();
        self.dirty = true;
    }

    /// `part`: empty for the log they share
    pub(crate) fn show_log(&mut self, part: &str, level: Level) {
        (self.log.file, self.log.level) = (self.parts.log_of(part), level);
        self.log.who.clear();
        self.load_log();
    }

    // ---- the settings that Home shares with its part inside DJI's UI ----

    /// What that part could do of them; empty when it is of another start
    pub(crate) fn given_now(&self) -> String {
        let boot = self.radio.as_ref().map_or("", |r| r.boot());
        let text = notes::read(&self.places.given(), GIVEN).unwrap_or_default();
        notes::of_boot(&text, boot).unwrap_or_default().to_owned()
    }

    /// It says something new: a choice needs a moment to get there
    fn given_tick(&mut self) {
        if matches!(self.place, Place::Group | Place::Osd | Place::General) && self.now >= self.next.given {
            self.next.given = self.now + GIVEN_MS;
            self.dirty |= self.given_now() != self.given;
        }
    }

    /// Home takes over what was chosen for the parts it has itself now. A choice that is not saved is tried again next time
    pub(crate) fn adopt(&mut self) {
        let Some(own) = self.parts.place(HOME) else { return };
        let kept = std::fs::read(tg::path(&format!("{PATH_CONFIG}/home.conf"))).unwrap_or_default();
        for (key, value) in parts::adopt(&self.parts, &String::from_utf8_lossy(&kept), tg::setting) {
            self.set(own, key, &value);
        }
    }
}
