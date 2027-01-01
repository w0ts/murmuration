//! The bar over a receiver's picture.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use home_pages::bar::{self, Bar, Flight, Kind};
use home_pages::behind::{self, Blur, Tint, BUTTONS_FILE, PANEL_FILE};
use home_pages::channels::Source;
use home_pages::fleet::Craft;
use home_pages::home::{Place, Wish};
use home_pages::kit::{area, Area};
use home_pages::osd_signs::Signs;
use home_pages::parts::HOME;
use home_pages::{back, notes, panel, run_page};
use home_ui::contract::FILE_POPUP;
use home_ui::{tg, Canvas, Key};

use crate::App;

/// Percent, as on Home
const BATTERY_LOW: i32 = 15;
const SIGNS: u64 = 1023;
const SIGNS_MS: i64 = 200;
const SCAN_ARMED: &str = "Scan paused: armed";

/// The pages below the sections
const SETTINGS: [Place; 10] =
    [Place::DjiSettings, Place::Group, Place::Osd, Place::Name, Place::Part, Place::Advanced, Place::Service, Place::Log, Place::Sure, Place::Background];

/// As the bar counts them, 0 is none
fn number(key: Key) -> i32 {
    key as i32 + 1
}

/// The page that is on the screen, or the one after it (tg_popup.h, seq: even, and two more for each). 0: not known
pub(crate) fn page_number(root: &Path, next: bool) -> u32 {
    let mut head = [0; 8];
    let read = File::open(root.join("run").join(FILE_POPUP)).and_then(|mut f| f.read_exact(&mut head));
    let seq = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) & !1;
    match read {
        Ok(()) if seq > 0 => seq.wrapping_add(if next { 2 } else { 0 }),
        _ => 0,
    }
}

impl App {
    /// What is received, or on its way
    pub(crate) fn tuned(&self) -> &Craft {
        let r = &self.receive;
        if r.is_quiet() {
            &r.wanted
        } else {
            &r.running
        }
    }

    /// Settings, opened over a receiver's picture or from its panel. The picture is seen through them
    pub(crate) fn is_over_picture(&self) -> bool {
        let from = self.base.checked_sub(1).and_then(|i| self.trail.get(i));
        let page = self.is_section() || SETTINGS.contains(&self.place);
        page && from.is_some_and(|s| matches!(s.place, Place::Live | Place::Bar))
            && self.receive.receives()
            && self.tuned().source != Source::Dji
            && !self.search.is_open()
    }

    /// The part of the screen that Home needs while another picture is below it; `None`: all of it
    pub(crate) fn frame(&self) -> Option<Area> {
        match self.place {
            Place::Bar => Some(bar::frame(&self.bar, self.tuned().source)),
            Place::Play => Some(area(bar::X, bar::Y, bar::W, bar::H)),
            Place::Hold => Some(back::FRAME),
            _ => self.is_over_picture().then_some(bar::LEFT),
        }
    }

    /// Its ground, and what core.display says at other times
    pub(crate) fn draw_over(&mut self, c: &mut impl Canvas) {
        let alone = self.frame.is_some();
        if !alone {
            run_page::picture(c);
        }
        panel::ground(c, bar::LEFT, alone, self.tint().of(panel::GROUND));
        self.with_bar(false, |f, b| b.signs(f).draw(c, area(0, 76, 1770, 60)));
    }

    pub(crate) fn own_setting(&self, key: &str) -> &str {
        self.parts.find(HOME).and_then(|p| p.field(key)).map_or("", |f| &f.value)
    }

    /// Percent, as every panel over a picture says it
    pub(crate) fn low_battery(&self) -> Option<i32> {
        self.battery.percent.filter(|p| *p <= BATTERY_LOW && !self.battery.charging)
    }

    pub(crate) fn tint(&self) -> Tint {
        Tint::from_settings(self.own_setting(behind::DARKNESS), self.own_setting(behind::THROUGH))
    }

    /// `None`: off
    pub(crate) fn blur(&self) -> Option<Blur> {
        Blur::from_setting(self.own_setting(behind::BLUR))
    }

    /// Every round: the receiver softens its picture where our panel is, and the room is soft behind our buttons, if the User
    /// wants that. `next`: that of the page that is shown right after this. Its screen is with who draws it, and not in `self`
    pub(crate) fn blur_step(&mut self, next: bool) {
        let blur = self.blur();
        let has_screen = next || self.screen.is_some();
        let over = has_screen
            && matches!(self.tuned().source, Source::Analog | Source::Hdzero | Source::Fpvos)
            && (matches!(self.place, Place::Bar | Place::Hold) || self.is_over_picture());
        let panel = self.frame.filter(|_| over).zip(blur).map(|(b, blur)| behind::panel(b, blur));
        let room = has_screen && !self.buttons.is_empty() && self.room_ground().is_some();
        let buttons = blur.filter(|_| room).map(|blur| behind::buttons(&self.buttons, blur));
        // the page's number stays with the places: it is not told anew for each that has the same
        if buttons != self.buttons_from.0 {
            let page = buttons.as_ref().map_or(0, |_| page_number(&self.places.root, next));
            self.buttons_from = (buttons.clone(), page);
        }
        let buttons = buttons.map(|all| behind::from_page(&all, self.buttons_from.1));
        for (word, name, what) in [(&mut self.behind, PANEL_FILE, panel), (&mut self.behind_buttons, BUTTONS_FILE, buttons)] {
            if let Err(why) = word.say(&self.places.root.join(name), what, tg::now()) {
                tg::log('W', &format!("{name}: {why}"));
            }
        }
    }

    /// Every round: the receiver may listen on the other channels while their panel is open. One that cannot does not look. Not
    /// while a DJI drone is there or may be, and not while the receiver's own drone is armed: looked at anew for each word,
    /// and in every round for Backpack's "armed"
    pub(crate) fn beside_step(&mut self) {
        // one for all: what is judged here is no younger when it is written
        let now = tg::now();
        let open = self.place == Place::Bar
            && self.bar.kind == Kind::Channels
            && self.screen.is_some()
            && self.receive.receives()
            && matches!(self.tuned().source, Source::Analog | Source::Hdzero);
        if open {
            self.beside.hears(&self.engine, &self.receive.levels.clone().of(&self.engine), now);
        }
        // "armed" does not wait for the next word: the antennas are to be back within half a second
        let looks = open && (self.is_newly_armed(now) || self.beside.is_due(now));
        let (may, armed) = match looks {
            true => {
                let own = self.receive.said_armed(self.now);
                self.act(|r, _, t, _| (!own && r.may_listen_beside(t), own || r.in_flight(t))).unwrap_or_default()
            }
            false => (open, open && self.beside.armed),
        };
        self.beside.armed = armed;
        // only in a word that is written now: it is as old as what it goes by
        self.beside.disarmed = looks && !armed && self.tuned().source == Source::Analog && self.is_surely_disarmed(now);
        let open = open && may;
        if let Err(why) = self.beside.say(&self.places.root, open, now) {
            tg::log('W', &format!("run/radio/beside: {why}"));
        }
    }

    /// `asks`: something may follow from it, so it is looked whether something is armed. A browser that is logged in is not
    /// refused for that: the panel asks before it applies
    pub(crate) fn with_bar<T>(&mut self, asks: bool, then: impl FnOnce(&Flight, &mut Bar) -> T) -> T {
        let armed = asks && !self.is_of_the_known() && self.says_armed();
        let part = self.receivers_part().map(|p| p.clone()).map(|p| self.as_it_runs(p));
        let craft = self.tuned().clone();
        let mut levels = self.receive.levels.clone().of(&self.engine);
        if self.beside.is_paused(&self.engine) {
            levels.say = SCAN_ARMED.into();
        }
        let flight = Flight {
            now: self.now,
            changes: self.receive.is_quiet(),
            picture: self.receive.said.picture,
            armed,
            engine: &self.engine,
            part,
            heard_at: levels.heard,
            levels,
            battery: self.low_battery(),
            lost: self.lost,
            card: Some(&self.places.card),
            slot: self.recordings.slot,
            notice: self.notice.clone(),
            tint: self.tint(),
            fleet: Some(&self.fleet),
            backpack: self.receive.armed.backpack,
            display: Some(&self.display),
            on: self.drone.on.clone(),
            craft,
        };
        then(&flight, &mut self.bar)
    }

    /// What this push over the picture opens
    pub(crate) fn open_bar(&mut self, key: Key) {
        self.look_at_own_settings(); // one may have been changed from a computer since
        if key == Key::Left {
            return self.open_settings();
        }
        if !self.receive.receives() || !matches!(key, Key::Up | Key::Down | Key::Right) {
            return;
        }
        // it may have been changed from a computer since
        if let Some(p) = self.receivers_part() {
            p.look_at_settings();
        }
        if key == Key::Up {
            self.look_at_card();
        }
        // it reads the picture's numbers from the card: what a browser has just moved has to be there
        self.web_rests();
        self.pushed_at = Some(self.now);
        self.notice.clear();
        let wishes = self.with_bar(false, |f, b| match bar::open(b, key, number(key), f.now) {
            Some(fresh) => {
                *b = fresh;
                bar::begin(f, b)
            }
            None => vec![],
        });
        self.grant_all(wishes);
        self.go(Place::Bar, 0);
    }

    /// Its first picture is on the screen: what it needed for that does not count as held
    pub(crate) fn bar_is_shown(&mut self) {
        let Some(pushed) = self.pushed_at.take() else { return };
        let name = match self.bar.kind {
            Kind::Recorder => "recorder",
            Kind::Settings => "settings",
            Kind::Channels => "channels",
        };
        tg::log('I', &format!("bar: {name}, {} ms after the push", self.now - pushed));
        self.bar.held_until += self.now - pushed;
    }

    pub(crate) fn draw_bar(&mut self, c: &mut impl Canvas) {
        let alone = self.frame.is_some();
        self.with_bar(true, |f, b| bar::draw(c, f, b, alone));
    }

    pub(crate) fn bar_key(&mut self, key: Key) {
        self.dirty = true;
        let wishes = self.with_bar(true, |f, b| bar::key(f, b, number(key), key));
        self.grant_all(wishes);
    }

    pub(crate) fn bar_goes_on(&mut self, key: Key) -> bool {
        self.with_bar(false, |f, b| bar::goes_on(f, b, key))
    }

    /// For how many seconds the signal is lost, by run/radio/signs
    pub(crate) fn lost_for(&self) -> Option<i64> {
        let text = notes::read(&self.places.root.join("run/radio/signs"), SIGNS).unwrap_or_default();
        let since = Signs::parse(&text).filter(|s| s.is_fresh(self.now)).and_then(|s| s.lost);
        since.map(|at| ((self.now - at) / 1000).max(0))
    }

    /// The signal is lost, as the receiver says it: a panel hides the strip, so it says it itself
    fn look_at_signal(&mut self) {
        if self.frame().is_none() || self.now < self.signs_at {
            return;
        }
        self.signs_at = self.now + SIGNS_MS;
        let lost = self.lost_for();
        self.dirty |= lost != self.lost;
        self.lost = lost;
    }

    pub(crate) fn bar_tick(&mut self) {
        self.look_at_signal();
        if self.place != Place::Bar || (self.now < self.bar.idle_at && self.now < self.bar.tick_at) {
            return;
        }
        if self.bar.kind == Kind::Channels && self.now >= self.bar.tick_at {
            self.act(|r, _, t, _| r.look_at_levels(t));
        }
        let (changed, wishes): (bool, Vec<Wish>) = self.with_bar(false, bar::tick);
        self.dirty |= changed;
        self.grant_all(wishes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_number_of_the_page() {
        let root = std::env::temp_dir().join(format!("home-page-{}", std::process::id()));
        fs::create_dir_all(root.join("run/display")).unwrap();
        let of = |seq: u32| {
            fs::write(root.join("run").join(FILE_POPUP), [b"TGP2".as_slice(), &seq.to_le_bytes(), &[0; 32]].concat()).unwrap();
            (page_number(&root, false), page_number(&root, true))
        };
        assert_eq!((of(0), of(12), of(13)), ((0, 0), (12, 14), (12, 14)));
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(page_number(&root, true), 0);
    }
}
