//! The drone that is on, and the settings that it keeps for itself (own_set.rs): they are laid over the common ones here, and what the user
//! changes of them goes back to the drone. The common ones are not written with them.
//!
//! Picture and OSD count at once: they are numbers that the receiver's filters and our strip read anew, and no picture is lost. Another
//! bandwidth starts the receiver again. So the bandwidth of a run is the one that it was started with, until the user presses for another.

use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use home_pages::channels::Source;
use home_pages::drone_file::{self, Run, Said};
use home_pages::drone_osd;
use home_pages::fleet::{Craft, Fleet};
use home_pages::notes::field;
use home_pages::on_now::{which, Named, On};
use home_pages::osd_set::OsdSet;
use home_pages::own_set::{bandwidth_key, keys, Values, What, TONES};
use home_pages::parts::Part;
use home_pages::receive::Doing;
use home_pages::tones::{self, Tones};
use home_ui::tg;

use crate::web_slides::Kept;
use crate::App;

/// What was not written, not heard or not read is tried again after so long
const FILE_MS: i64 = 1000;
const PICTURE_MS: i64 = 500;

/// What the strip's thread draws by: the place among the receivers, and the drone's own
#[derive(Debug, Default)]
pub(crate) struct ForStrip(Mutex<Option<(usize, Values)>>);

impl ForStrip {
    pub(crate) fn tell(&self, own: Option<(usize, Values)>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = own;
    }

    /// The settings of all drones with those of the one that is on over them
    pub(crate) fn over(&self, all: OsdSet) -> OsdSet {
        let own = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        own.as_ref().map_or(all, |(at, values)| drone_osd::with(&all, *at, values))
    }
}

#[derive(Default)]
pub(crate) struct DroneValues {
    /// Which start of a receiver this is about. `None`: Home has just begun, or none runs
    run: Option<u32>,
    named: Named,
    pub(crate) on: Option<On>,
    /// Its number for what it keeps, and what was laid over: another value there is the user's
    number: u32,
    lent: Values,
    /// The bandwidth that this run has, when it is not the common one
    pub(crate) band: Option<String>,
    /// The common one, as it was seen last
    common_band: Option<String>,
    /// The receiver's file, as it is
    file: Option<String>,
    is_clear: bool,
    /// The file could not be written, or not be taken away: when that is tried again
    file_again: Option<i64>,
    /// Brightness, contrast and colour as Analog's picture has them, and when it is told again
    told: Option<[i32; 3]>,
    tell_again: i64,
    pub(crate) for_strip: Arc<ForStrip>,
}

fn of_drone(fleet: &Fleet, number: u32) -> Option<usize> {
    fleet.crafts.iter().position(|c| number != 0 && c.own.number == number)
}

impl App {
    /// What a start of this one would find: what the drone that is on then keeps for itself
    pub(crate) fn kept_for(fleet: &Fleet, parts: &home_pages::parts::Parts, craft: &Craft, heard: Option<home_pages::own_name::OwnName>) -> Option<Said> {
        let said = Said::of(fleet.crafts.get(which(fleet, craft, heard)?)?, parts);
        (said.band.is_some() || said.picture != Values::default()).then_some(said)
    }

    /// What starts or runs. `None`: nothing of ours
    fn on_receiver(&self) -> Option<Craft> {
        let craft = match self.receive.doing {
            Doing::Starting { .. } => &self.receive.wanted,
            Doing::Running => &self.receive.running,
            _ => return None,
        };
        (craft.source != Source::Dji).then(|| craft.clone())
    }

    pub(crate) fn drone_tick(&mut self) {
        self.take_changes();
        let Some(craft) = self.on_receiver() else { return self.nothing_runs() };
        self.drone.is_clear = false;
        let is_new = self.look_at_run(&craft);
        let on = which(&self.fleet, &craft, self.drone.named.name);
        let was = self.drone.on.clone();
        self.lay_over(craft.source, on);
        self.tell_receiver(&craft);
        self.tell_picture(&craft);
        if let Some(on) = self.drone.on.clone().filter(|on| !is_new && was.is_none_or(|was| was.name != on.name)) {
            self.say_recognised(&on);
        }
    }

    fn nothing_runs(&mut self) {
        if self.drone.is_clear && self.drone.file_again.is_none_or(|at| self.now < at) {
            return;
        }
        if !self.drone.is_clear {
            self.lay_over(Source::Dji, None);
            let for_strip = self.drone.for_strip.clone();
            self.drone = DroneValues { is_clear: true, for_strip, ..DroneValues::default() };
        }
        let cleared = drone_file::clear(&self.places.root);
        self.file_done(cleared);
    }

    /// Said once, and tried again
    fn file_done(&mut self, done: io::Result<()>) {
        if let (Err(why), None) = (&done, self.drone.file_again) {
            tg::log('W', &format!("run/radio/drone: {why}"));
        }
        self.drone.file_again = done.is_err().then_some(self.now + FILE_MS);
    }

    /// Whether it has just started
    fn look_at_run(&mut self, craft: &Craft) -> bool {
        let heard = self.calls.own_name();
        let starts = self.receive.starts;
        if self.drone.run == Some(starts) {
            self.drone.named = self.drone.named.hears(heard);
            return false;
        }
        let boot = self.boot();
        let run = Run { boot: &boot, engine: craft.source.about().id, channel: &craft.channel };
        let told = drone_file::told(&self.places.root, craft.source, run);
        // a Home before this one knew which drone it is
        let known = told.as_ref().filter(|_| self.drone.run.is_none()).and_then(|t| self.fleet.crafts.get(of_drone(&self.fleet, t.drone)?)?.own_name);
        self.drone.named = if heard.is_none() && known.is_some() { Named::begin(known).hears(None) } else { Named::begin(heard) };
        self.drone.run = Some(starts);
        self.drone.file = told.as_ref().map(|t| t.text.clone());
        self.drone.file_again = None;
        // the picture reads the files as it starts
        let of_file = told.as_ref().and_then(|t| tones::three(field(&t.text, TONES)?));
        self.drone.told = of_file.or_else(|| Some(Tones::load(&self.places.root).now()));
        self.drone.band = told.and_then(|t| t.band);
        self.drone.common_band = self.common_band(craft.source);
        true
    }

    fn boot(&self) -> String {
        self.radio.as_ref().map_or("", |r| r.boot()).to_owned()
    }

    fn common_band(&self, source: Source) -> Option<String> {
        self.parts.find(source.about().id)?.value(bandwidth_key(source)?, true)
    }

    // ---- laid over ----

    fn lay_over(&mut self, source: Source, at: Option<usize>) {
        let craft = at.and_then(|i| self.fleet.crafts.get(i)).cloned();
        let has = What::ALL.map(|w| craft.as_ref().is_some_and(|c| c.own.get(w).is_some()));
        let number = craft.as_ref().map_or(0, |c| c.own.number);
        if number != self.drone.number {
            // what a browser has moved before was for the one before
            self.web_rests();
        }
        self.drone.number = number;
        let own = |w: What| craft.as_ref().and_then(|c| c.own.get(w)).cloned();
        let with: Vec<What> = [What::Bandwidth, What::Picture].into_iter().filter(|w| has[*w as usize]).collect();
        let mine: Vec<&str> = with.iter().flat_map(|w| keys(source, *w)).collect();
        let values = with.iter().filter_map(|w| own(*w)).fold(Values::default(), |all, v| all.over(&v));
        for p in &mut self.parts.list {
            let is_it = source != Source::Dji && p.id == source.about().id;
            if is_it || !p.own.is_empty() {
                let was = p.own.clone();
                p.lend(if is_it { &mine } else { &[] }, &values);
                self.dirty |= p.own != was;
            }
        }
        let tones = own(What::Picture).filter(|_| source == Source::Analog);
        self.lay_tones_over(tones.as_ref());
        self.drone.lent = self.lent_now(source);
        let osd = own(What::Osd).and_then(|v| Some((drone_osd::place(source)?, v)));
        self.drone.for_strip.tell(osd);
        let waits = has[0] && self.waits(source);
        let on = craft.zip(at).map(|(c, at)| On { at, name: c.name, has, waits });
        self.dirty |= on != self.drone.on;
        self.drone.on = on;
    }

    /// One that cannot be is as for all drones, too
    fn lay_tones_over(&mut self, picture: Option<&Values>) {
        let is = self.bar.tones;
        let common = || Tones { own: None, ..is }.now();
        let own = picture.map(|v| v.get(TONES).and_then(tones::three).unwrap_or_else(common));
        if own == is.own {
            return;
        }
        // from the file: a computer may have changed it since
        self.bar.tones = Tones { own, ..is.look_again(&self.places.root) };
        self.dirty = true;
    }

    /// Until it has heard them. Nobody listens before there is a picture, and one that starts reads the files, perhaps from before
    fn tell_picture(&mut self, craft: &Craft) {
        let now = self.bar.tones.now();
        if craft.source != Source::Analog || self.drone.told == Some(now) || self.now < self.drone.tell_again {
            return;
        }
        match self.bar.tones.tell(&self.places.root) {
            Ok(()) => self.drone.told = Some(now),
            Err(_) => self.drone.tell_again = self.now + PICTURE_MS,
        }
    }

    /// What the receiver has, for the panel: another bandwidth than the one that is set
    pub(crate) fn as_it_runs(&self, part: Part) -> Part {
        let Some(source) = self.on_receiver().map(|c| c.source).filter(|s| s.about().id == part.id) else { return part };
        let runs = self.drone.band.clone().or_else(|| self.common_band(source));
        match bandwidth_key(source).zip(runs) {
            Some((key, band)) if self.drone.run == Some(self.receive.starts) => part.has_now(key, &band),
            _ => part,
        }
    }

    /// The user's press for a bandwidth: it counts for this run, also when it was set already and the receiver has another one
    pub(crate) fn band_pressed(&mut self, part: usize, key: &str) {
        let Some(source) = self.on_receiver().map(|c| c.source).filter(|s| bandwidth_key(*s) == Some(key)) else { return };
        if let Some(p) = self.parts.list.get(part).filter(|p| p.id == source.about().id) {
            self.drone.band = p.own_value(key).map(str::to_owned);
        }
    }

    /// The bandwidth of this run is not the one that is set for the drone
    fn waits(&self, source: Source) -> bool {
        let wanted = bandwidth_key(source).and_then(|k| self.parts.find(source.about().id)?.value(k, false));
        let runs = self.drone.band.clone().or_else(|| self.common_band(source));
        wanted.is_some() && wanted != runs
    }

    // ---- what the user changed ----

    fn lent_now(&self, source: Source) -> Values {
        let of_part = self.parts.find(source.about().id).map_or(&[][..], |p| &p.own);
        let all = of_part.iter().filter_map(|(k, v)| Some((&**k, v.clone()?)));
        all.chain(self.bar.tones.own.map(|t| (TONES, tones::said(t)))).collect()
    }

    /// They went no further than to the settings that are laid over: to the drone with them
    fn take_changes(&mut self) {
        let Some(at) = of_drone(&self.fleet, self.drone.number) else {
            if let Some(craft) = self.on_receiver() {
                self.look_at_common_band(craft.source);
            }
            return;
        };
        let source = self.fleet.crafts[at].source;
        let now = self.lent_now(source);
        let changed: Values = now.iter().filter(|(k, v)| self.drone.lent.get(k) != Some(v)).map(|(k, v)| (k, v.to_owned())).collect();
        if changed == Values::default() {
            return self.look_at_common_band(source);
        }
        for what in [What::Bandwidth, What::Picture] {
            let mine = |k: &str| keys(source, what).contains(&k) || (what == What::Picture && k == TONES);
            let of_what: Values = changed.iter().filter(|(k, _)| mine(k)).map(|(k, v)| (k, v.to_owned())).collect();
            if of_what == Values::default() {
                continue;
            }
            if what == What::Bandwidth {
                // the user's press: now, and not at the next start
                self.drone.band = bandwidth_key(source).and_then(|k| of_what.get(k)).map(str::to_owned);
            }
            self.drone_keeps(at, what, &of_what);
        }
        self.drone.lent = now;
        self.look_at_common_band(source);
    }

    /// A press for another common bandwidth counts for this run, too
    fn look_at_common_band(&mut self, source: Source) {
        let common = self.common_band(source);
        if self.drone.run.is_some() && common != self.drone.common_band {
            self.drone.band = None;
            self.drone.common_band = common;
        }
    }

    /// Over what it has. Written when it rests, as a slider in a browser is
    fn drone_keeps(&mut self, at: usize, what: What, new: &Values) {
        let craft = &self.fleet.crafts[at];
        let Some(was) = craft.own.get(what) else { return };
        let own = craft.own.with(what, Some(was.over(new)));
        self.fleet = self.fleet.with(at, Craft { own, ..craft.clone() });
        self.dirty = true;
        self.keeps_soon(Kept::Fleet);
    }

    /// The OSD as a page wants it: what is the drone's goes to the drone
    pub(crate) fn keep_osd(&mut self, new: OsdSet) {
        self.dirty = true;
        let own = of_drone(&self.fleet, self.drone.number).and_then(|at| {
            let c = &self.fleet.crafts[at];
            Some((at, drone_osd::place(c.source)?, c.own.get(What::Osd)?.clone()))
        });
        let Some((at, place, values)) = own else {
            self.osd = new;
            return self.keeps(Kept::Osd);
        };
        let (common, own) = drone_osd::split(&new, &self.osd, place, &values);
        if own != values {
            self.drone_keeps(at, What::Osd, &own);
        }
        if common != self.osd {
            self.osd = common;
            self.keeps(Kept::Osd);
        }
    }

    /// The OSD settings as they count now
    pub(crate) fn osd_now(&self) -> OsdSet {
        self.drone.for_strip.over(self.osd)
    }

    /// The drone that is on has another name in the list from now on: it is still what is received
    pub(crate) fn renamed(&mut self, new: &Fleet) {
        let Some(at) = self.drone.on.as_ref().map(|on| on.at) else { return };
        let (Some(was), Some(is)) = (self.fleet.crafts.get(at), new.crafts.get(at)) else { return };
        let is_moved = new.crafts.iter().any(|c| c.is_same(was));
        if new.crafts.len() != self.fleet.crafts.len() || is_moved || was.source != is.source || was.name == is.name {
            return;
        }
        for c in [&mut self.receive.running, &mut self.receive.wanted] {
            if (c.source, &c.name) == (was.source, &was.name) {
                c.name.clone_from(&is.name);
            }
        }
    }

    // ---- the receiver's file ----

    /// Only when it says something else. While a receiver runs there is one if there has been one: without it the bandwidth of the run would
    /// not be known
    fn tell_receiver(&mut self, craft: &Craft) {
        let boot = self.boot();
        let of_drone = self.drone.on.as_ref().and_then(|on| self.fleet.crafts.get(on.at)).map(|c| Said::of(c, &self.parts));
        let said = Said { band: self.drone.band.clone(), ..of_drone.unwrap_or_default() };
        let has = said.band.is_some() || said.picture != Values::default();
        let run = Run { boot: &boot, engine: craft.source.about().id, channel: &craft.channel };
        let text = said.text(craft.source, run);
        let is_done = self.drone.file.as_ref() == Some(&text) || (self.drone.file.is_none() && !has);
        if self.drone.file_again.map_or(is_done, |at| self.now < at) {
            return;
        }
        let stored = drone_file::store(&self.places.root, craft.source, run, &said);
        self.drone.file = stored.is_ok().then_some(text);
        // the values of the drone before are not to stay: without a file the common ones count
        let done = stored.or_else(|why| drone_file::clear(&self.places.root).and(Err(why)));
        self.file_done(done);
    }

    /// The bandwidth comes with a start from its tile: before a start no name is heard, and its channel may be another drone's, too
    fn say_recognised(&mut self, on: &On) {
        let at_once: Vec<_> = [What::Picture, What::Osd].into_iter().filter(|w| on.has[*w as usize]).map(What::label).collect();
        let waits = on.waits.then_some("bandwidth at next start from tile");
        let all: Vec<_> = Some(at_once.join(", ")).filter(|s| !s.is_empty()).into_iter().chain(waits.map(String::from)).collect();
        if !all.is_empty() {
            self.say(format!("{}: {}", on.name, all.join(", ")));
        }
    }
}
