//! The chosen background behind the pages, and its flock: when it may fly, and one picture of it.

use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::thread;
use std::time::Instant;

use home_pages::backdrop::{self, Backdrop, RATE};
use home_pages::flock::{Flock, Habits};
use home_pages::home::Place;
use home_pages::readings::{self, Heat};
use home_pages::rhythm::Rhythm;
use home_pages::scan::number;
use home_pages::sky::{Bounds, Painter, HEIGHT, WIDTH};
use home_ui::{tg, Canvas, Key};

use crate::picture::row;
use crate::App;

/// So many, as tight as starlings, and the predator
const BIRDS: usize = 1500;
/// Seconds of the flock's time, which is half as fast as ours. Between two steps each bird is drawn on its way
const STEP: f32 = 0.04;
const PACE: f32 = 0.5;
/// Until it looks like one
const FIRST_STEPS: usize = 240;
/// Home's start comes first: from its first picture on
const LATER_MS: i64 = 3000;
/// Nobody has pressed anything for so long: the goggles may lie on a table
const IDLE_MS: i64 = 120_000;
const HEAT_MS: i64 = 10_000;
/// Once hot, for at least so long
const COOL_MS: i64 = 60_000;
/// Longer than this, and it rested
const RESTED: f32 = 0.2;
/// Of what the log is told
const TELLS_MS: i64 = 10_000;

/// Something that takes long, in a thread of its own
struct Coming<T>(Receiver<T>);

impl<T: Send + 'static> Coming<T> {
    fn begin(make: impl FnOnce() -> T + Send + 'static) -> Option<Self> {
        let (to, from) = channel();
        let begun = thread::Builder::new().name("background".into()).spawn(move || {
            // nobody waits any more: Home has closed
            let _ = to.send(make());
        });
        begun.inspect_err(|why| tg::log('W', &format!("background: {why}"))).ok().map(|_| Self(from))
    }
}

fn hatch(seed: u32) -> Flock {
    let mut flock = Flock::new(BIRDS, seed);
    (0..FIRST_STEPS).for_each(|_| flock.step(STEP, Habits::default()));
    flock
}

pub(crate) struct Behind {
    name: String,
    is: Backdrop,
    coming: Option<(String, Coming<Backdrop>)>,
    painter: Option<Painter>,
    flock: Option<Flock>,
    hatches: Option<Coming<Flock>>,
    /// The page on the screen was drawn on it
    pub(crate) under_page: bool,
    first_at: Option<i64>,
    clock: Instant,
    /// Microseconds of `clock`
    last: i64,
    rhythm: Rhythm,
    /// Of the flock's time, since its last step
    due: f32,
    heat_at: i64,
    hot_until: i64,
    tells_at: i64,
    /// Microseconds of the pictures since it was last told: for the flight, the drawing, and until the screen has it. And how many
    /// pictures: more than the rhythm looked at, when it began anew in between
    spent: [i64; 3],
    pictures: i64,
}

impl Default for Behind {
    fn default() -> Self {
        Self {
            name: String::new(),
            is: Backdrop::Plain,
            coming: None,
            painter: None,
            flock: None,
            hatches: None,
            under_page: false,
            first_at: None,
            clock: Instant::now(),
            last: 0,
            rhythm: Rhythm::new(1, 0),
            due: 0.0,
            heat_at: 0,
            hot_until: 0,
            tells_at: 0,
            spent: [0; 3],
            pictures: 0,
        }
    }
}

impl Behind {
    fn now(&self) -> i64 {
        self.clock.elapsed().as_micros() as i64
    }

    /// The flock comes in a thread of its own, once
    fn has_flock(&mut self, seed: u32) -> bool {
        if self.flock.is_none() {
            let coming = self.hatches.take().or_else(|| Coming::begin(move || hatch(seed)));
            match coming.as_ref().map(|c| c.0.try_recv()) {
                Some(Ok(flock)) => self.flock = Some(flock),
                _ => self.hatches = coming,
            }
        }
        self.flock.is_some()
    }

    /// All that is large. The flock and the picture come anew when they are seen again
    fn let_go(&mut self) {
        if self.name.is_empty() && self.coming.is_none() && self.hatches.is_none() {
            return;
        }
        *self = Self { first_at: self.first_at, heat_at: self.heat_at, hot_until: self.hot_until, tells_at: self.tells_at, ..Self::default() };
    }

    fn goes_on(&mut self, dt: f32) {
        self.due += dt * PACE;
        while self.due >= STEP {
            self.due -= STEP;
            if let Some(flock) = &mut self.flock {
                flock.step(STEP, Habits::default());
            }
        }
        // every picture gets its share of the next step
        if let Some(flock) = &mut self.flock {
            flock.think(self.due / STEP, Habits::default());
        }
    }

    /// `None`: nothing is drawn. Where, the canvas does not know yet
    fn paint(&mut self, c: &mut impl Canvas, dt: f32) -> Option<Bounds> {
        let (Backdrop::Sky(sky), Some(painter), Some(flock)) = (&self.is, &mut self.painter, &self.flock) else { return None };
        let px = c.pixels(0, 0, 0, 0).filter(|_| self.under_page)?;
        // on the way from the step before to the last one
        Some(painter.draw(px, sky, flock, (dt, self.due - STEP), &backdrop::through))
    }
}

impl App {
    /// The one that the joystick is on, else the one that is kept
    fn background(&self) -> &str {
        let Some((_, f)) = backdrop::setting(&self.parts) else { return "" };
        backdrop::chosen(f, (self.place == Place::Background).then(|| row(self.sel)))
    }

    /// The row of the one that is kept
    pub(crate) fn background_row(&self) -> i32 {
        backdrop::setting(&self.parts).map_or(0, |(_, f)| backdrop::row_of(f) as i32)
    }

    /// Home is hidden, or it is over a receiver's picture
    fn is_background_seen(&self, is_open: bool) -> bool {
        is_open && !(self.is_running() && (self.page_is_opaque() || self.is_over_picture()))
    }

    /// Every round. The first picture is drawn without any
    pub(crate) fn background_step(&mut self) {
        if !self.is_background_seen(self.screen.is_some()) {
            self.sky.let_go();
            return;
        }
        if !self.drew {
            return;
        }
        self.sky.first_at.get_or_insert(self.now);
        let name = self.background().to_owned();
        if let Some((what, coming)) = self.sky.coming.take() {
            match coming.0.try_recv() {
                Ok(is) if what == name => self.is_behind(name, is),
                Err(TryRecvError::Empty) => self.sky.coming = Some((what, coming)),
                // another one is wanted by now
                Ok(_) | Err(TryRecvError::Disconnected) => {}
            }
            return;
        }
        if name == self.sky.name {
            return;
        }
        if backdrop::is_file(&name) {
            let what = name.clone();
            match Coming::begin(move || backdrop::load(&what)) {
                Some(coming) => self.sky.coming = Some((name, coming)),
                None => self.is_behind(name, Backdrop::Plain),
            }
        } else {
            let is = backdrop::load(&name);
            self.is_behind(name, is);
        }
    }

    fn is_behind(&mut self, name: String, is: Backdrop) {
        let s = &mut self.sky;
        s.painter = match &is {
            Backdrop::Sky(sky) => Some(s.painter.as_ref().map_or_else(|| Painter::new(sky.look), |p| p.anew(sky.look))),
            _ => None,
        };
        (s.name, s.is, self.dirty) = (name, is, true);
    }

    /// Below a page that has nothing else below it. Whether it is more than one colour
    pub(crate) fn draw_background(&mut self, c: &mut impl Canvas) -> bool {
        let s = &mut self.sky;
        if s.is.is_plain() {
            return false;
        }
        let Some(px) = c.pixels(0, 0, WIDTH as i32, HEIGHT as i32) else { return false };
        s.is.fill(px);
        s.under_page = true;
        true
    }

    /// The flock where it is, on a page that was drawn anew
    pub(crate) fn draw_birds(&mut self, c: &mut impl Canvas) {
        if let Some(painter) = &mut self.sky.painter {
            painter.forget();
        }
        if !self.room.is_shown() {
            let b = self.sky.paint(c, 0.0).filter(|b| !b.is_empty());
            let _ = b.and_then(|b| c.pixels(b.x0 as i32, b.y0 as i32, (b.x1 - b.x0) as i32, (b.y1 - b.y0) as i32));
        }
    }

    fn is_too_hot(&mut self) -> bool {
        if self.now >= self.sky.heat_at {
            self.sky.heat_at = self.now + HEAT_MS;
            // also when nobody knows: it is only for the eyes
            if readings::heat() != Heat::Fine {
                self.sky.hot_until = self.now + COOL_MS;
            }
        }
        self.now < self.sky.hot_until
    }

    /// Only while it is seen and nothing else needs the processor. Else it stays where it is
    fn may_fly(&mut self) -> bool {
        let Some(first) = self.sky.first_at else { return false };
        self.sky.under_page
            && matches!(self.sky.is, Backdrop::Sky(_))
            && self.now >= first + LATER_MS
            && self.now < self.key_at.max(first) + IDLE_MS
            && self.screen.is_some()
            && !self.sky.rhythm.rests(self.sky.now())
            && self.is_quiet()
            && !self.is_too_hot()
    }

    /// Nothing needs the processor more, or the User's eyes. The front camera is the most expensive of all, also below a page that does
    /// not show it
    fn is_quiet(&self) -> bool {
        self.frame.is_none()
            && !self.room.is_shown()
            && !self.cover.is
            && !self.search.is_open()
            && !self.has_radio()
            && !self.says_armed()
            && self.receive.dji.linked != Some(true)
            && self.receive.dji.armed != Some(true)
            && !self.receive.lost_one()
            && self.low_battery().is_none()
            && !self.recordings.making.goes_on()
            && !self.core.now.list.iter().any(|s| s.sends_picture())
    }

    /// The next key, `wait` ms at most, and the flock goes on meanwhile: the rest of a round is not needed so often
    pub(crate) fn wait_for_key(&mut self, wait: i32) -> Option<Key> {
        let flies = !self.dirty && self.may_fly() && self.sky.has_flock(self.now as u32 | 1);
        if !flies {
            return self.screen.as_mut().and_then(|s| s.key(wait));
        }
        let rate = number(self.own_setting(RATE)).map_or(30, |(n, _)| n);
        let begun = self.sky.now();
        if !self.sky.rhythm.is_for(rate) {
            self.sky.rhythm = Rhythm::new(rate, begun);
        } else if begun - self.sky.last > (RESTED * 1e6) as i64 {
            self.sky.rhythm.rested(begun);
        }
        let end = begun + i64::from(wait) * 1000;
        loop {
            let due = self.sky.rhythm.due();
            let now = self.sky.now();
            // a whole ms at least: the buttons are looked at in between
            let ms = ((due.min(end) - now) / 1000).max(0) as i32;
            if let Some(key) = self.screen.as_mut().and_then(|s| s.key(ms)) {
                return Some(key);
            }
            let left = due.min(end) - self.sky.now();
            if left > 0 {
                thread::sleep(std::time::Duration::from_micros(left as u64));
            }
            if due >= end {
                return None;
            }
            self.fly();
        }
    }

    fn fly(&mut self) {
        let Some(mut screen) = self.screen.take() else { return };
        let begun = self.sky.now();
        // after a rest it goes on where it was
        let dt = Some((begun - self.sky.last) as f32 / 1e6).filter(|dt| *dt < RESTED).unwrap_or(0.0);
        self.sky.last = begun;
        self.sky.goes_on(dt);
        let flown = self.sky.now();
        let is_drawn = self.sky.paint(screen.canvas(), dt).is_some();
        let drawn = self.sky.now();
        match self.sky.painter.as_ref().filter(|_| is_drawn) {
            Some(painter) => screen.present_lines(&painter.changed()),
            None => screen.present(),
        }
        self.screen = Some(screen);
        let done = self.sky.now();
        let parts = [flown - begun, drawn - flown, done - drawn];
        self.sky.spent = std::array::from_fn(|i| self.sky.spent[i] + parts[i]);
        self.sky.pictures += 1;
        let Some(told) = self.sky.rhythm.done(begun, done) else { return };
        let [flies, draws, shows] = std::mem::take(&mut self.sky.spent).map(|us| us / self.sky.pictures);
        self.sky.pictures = 0;
        // a new pace is always told
        if self.now >= self.sky.tells_at || told.next != told.per_second {
            self.sky.tells_at = self.now + TELLS_MS;
            tg::log(
                'I',
                &format!(
                    "flock: {} a second, {} us each (flight {flies}, drawing {draws}, screen {shows}), {} at most, {} late{}",
                    told.per_second,
                    told.each,
                    told.worst,
                    told.late,
                    if told.next == told.per_second { String::new() } else { format!(": now {} a second", told.next) }
                ),
            );
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// From the one walk through Home: `calm` is without any drone, `lost` has lost a DJI one
    pub(crate) fn it_steps_back(mut calm: App, lost: &App) {
        assert!(calm.is_quiet());
        assert!(!lost.is_quiet() && lost.receive.lost_one() && lost.receive.dji.linked != Some(true));
        // no flock beside the front camera, whatever page is open
        calm.room.is_shown_in_test(true);
        for place in [Place::Home, Place::Background] {
            calm.place = place;
            assert!(!calm.is_quiet(), "{place:?}");
        }
        calm.room.is_shown_in_test(false);
        assert!(calm.is_quiet());
        // Home is hidden: nothing large is kept, and the next time it comes anew
        assert!(calm.is_background_seen(true) && !calm.is_background_seen(false));
        calm.is_behind("Last light".into(), backdrop::load("Last light"));
        (calm.sky.flock, calm.sky.under_page, calm.sky.first_at) = (Some(Flock::new(9, 1)), true, Some(5));
        calm.background_step();
        let s = &calm.sky;
        assert!(s.is.is_plain() && s.painter.is_none() && s.flock.is_none() && s.hatches.is_none() && !s.under_page && s.name.is_empty());
        assert_eq!(s.first_at, Some(5));
    }
}
