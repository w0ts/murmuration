//! The bar over a receiver's picture.

use home_pages::bar::{self, Bar, Flight, Kind};
use home_pages::behind::{self, Blur, Tint, BUTTONS_FILE, PANEL_FILE};
use home_pages::channels::Source;
use home_pages::fleet::Craft;
use home_pages::home::{Place, Wish};
use home_pages::kit::{area, Area};
use home_pages::osd_signs::Signs;
use home_pages::parts::HOME;
use home_pages::receive::can_scan;
use home_pages::{back, bar_channels, notes, panel, run_page};
use home_ui::{tg, Canvas, Key};

use crate::App;

/// Percent, as on Home
const BATTERY_LOW: i32 = 15;
const SIGNS: u64 = 1023;
const SIGNS_MS: i64 = 200;

/// The pages below the sections
const SETTINGS: [Place; 9] =
    [Place::DjiSettings, Place::Controls, Place::Osd, Place::Name, Place::Part, Place::Service, Place::Log, Place::Sure, Place::Background];

/// As the bar counts them, 0 is none
fn number(key: Key) -> i32 {
    key as i32 + 1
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
        panel::ground(c, bar::LEFT, alone, self.tint().of(panel::LEFT_GROUND));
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
    /// wants that
    pub(crate) fn blur_step(&mut self) {
        let blur = self.blur();
        let over = self.screen.is_some()
            && matches!(self.tuned().source, Source::Analog | Source::Hdzero | Source::Fpvos)
            && (self.place == Place::Bar || self.is_over_picture());
        let panel = self.frame.filter(|_| over).zip(blur).map(|(b, blur)| behind::panel(b, blur));
        let room = self.screen.is_some() && !self.buttons.is_empty() && self.room_ground().is_some();
        let buttons = blur.filter(|_| room).map(|blur| behind::buttons(&self.buttons, blur));
        for (word, name, what) in [(&mut self.behind, PANEL_FILE, panel), (&mut self.behind_buttons, BUTTONS_FILE, buttons)] {
            if let Err(why) = word.say(&self.places.root.join(name), what, tg::now()) {
                tg::log('W', &format!("{name}: {why}"));
            }
        }
    }

    /// Every round: the receiver may listen on the other channels while their panel is open. One that cannot does not look
    pub(crate) fn beside_step(&mut self) {
        let open = self.place == Place::Bar
            && self.bar.kind == Kind::Channels
            && self.screen.is_some()
            && self.receive.receives()
            && matches!(self.tuned().source, Source::Analog | Source::Hdzero);
        if let Err(why) = self.beside.say(&self.places.root, open, tg::now()) {
            tg::log('W', &format!("run/radio/beside: {why}"));
        }
    }

    /// `asks`: something may follow from it, so it is looked whether something is armed
    fn with_bar<T>(&mut self, asks: bool, then: impl FnOnce(&Flight, &mut Bar) -> T) -> T {
        let armed = asks && self.says_armed();
        let part = self.receivers_part().map(|p| p.clone());
        let craft = self.tuned().clone();
        let scans = self.turn(|_, _, t, _| can_scan(&t.a, craft.source)).is_some_and(|(can, _)| can);
        let flight = Flight {
            now: self.now,
            changes: self.receive.is_quiet(),
            picture: self.receive.said.picture,
            lost_picture: self.receive.said.picture == Some(false) && self.receive.was_lost(self.now),
            armed,
            can_scan: scans,
            engine: &self.engine,
            part,
            levels: self.receive.levels.clone(),
            heard_at: self.heard_at,
            battery: self.low_battery(),
            lost: self.lost,
            card: Some(&self.places.card),
            slot: self.recordings.slot,
            notice: self.notice.clone(),
            tint: self.tint(),
            fleet: Some(&self.fleet),
            craft,
        };
        then(&flight, &mut self.bar)
    }

    /// What this push over the picture opens. `pressed`: the key before "Up and Down"
    pub(crate) fn open_bar(&mut self, key: Key, pressed: Key) {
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
        self.pushed_at = Some(self.now);
        self.notice.clear();
        let wishes = self.with_bar(false, |f, b| match bar::open(b, key, number(pressed), f.now) {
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

    pub(crate) fn bar_key(&mut self, key: Key, pressed: Key) {
        self.dirty = true;
        let wishes = self.with_bar(true, |f, b| bar::key(f, b, number(pressed), key));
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

    /// The channels without a picture: the scan has the radio, and Back brings the receiver again
    fn scans_by_itself(&mut self) -> bool {
        if !self.with_bar(true, |f, b| bar_channels::may_scan(f, b)) || self.act(|r, _, t, _| r.may_scan_by_itself(t)) != Some(true) {
            return false;
        }
        self.bar.scanned = true;
        self.grant(Wish::ScanPicture);
        self.place != Place::Bar
    }

    pub(crate) fn bar_tick(&mut self) {
        self.look_at_signal();
        if self.place != Place::Bar || (self.now < self.bar.idle_at && self.now < self.bar.tick_at) {
            return;
        }
        if self.bar.kind == Kind::Channels && self.now >= self.bar.tick_at {
            self.act(|r, _, t, _| r.look_at_levels(t));
            if self.scans_by_itself() {
                return;
            }
        }
        let (changed, wishes): (bool, Vec<Wish>) = self.with_bar(false, bar::tick);
        self.dirty |= changed;
        self.grant_all(wishes);
    }
}
