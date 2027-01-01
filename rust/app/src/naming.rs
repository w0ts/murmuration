//! Recordings get their names and subtitles (naming.rs and subtitle.rs of the pages): when that may be, and what is noted for it while
//! a receiver has the radio. Only when nothing records, plays or has the radio, one recording at a time, and never while a page is open
//! that is about one of them.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::{io, thread};

use home_pages::channels::Source;
use home_pages::clips::{self, Clip};
use home_pages::fleet::unnamed;
use home_pages::gps::{self, Fix};
use home_pages::group::GPS;
use home_pages::home::Place;
use home_pages::naming::{self, Known};
use home_pages::notes;
use home_pages::osd_text;
use home_pages::previews::Quiet;
use home_pages::recorded_by::{begun_at, Who};
use home_pages::seen;
use home_pages::slot::Is;
use home_pages::subtitle::{self, Flight};
use home_ui::tg;

use crate::receiver::wall;
use crate::App;

const GOGGLES: bool = cfg!(target_os = "android");
/// DJI's program says where it is once a second, and the log has the last 20 s of it
const GPS_MS: i64 = 15_000;
const SECOND_MS: i64 = 1_000;
const LOOK_MS: i64 = if GOGGLES { 5_000 } else { 100 };
const LATER_MS: i64 = 600_000;
const CALM_MS: i64 = if GOGGLES { 5_000 } else { 0 };
/// Its last bytes are on the card
const STILL_S: i64 = 5;
const SEEN: u64 = 4096;

#[derive(Default)]
pub(crate) struct Naming {
    flight: Flight,
    /// The goggles', and nowhere but here and in the flight's file
    last: Option<Fix>,
    reads: Option<Receiver<io::Result<Option<Fix>>>>,
    gps_at: i64,
    gps_fails: bool,
    second_at: i64,
    look_at: i64,
    /// Nothing waits, and nothing was recorded since
    is_done: bool,
    /// The DJI drone that is on, as the user calls it
    pub(crate) dji: String,
}

impl Naming {
    pub(crate) fn load(flight: PathBuf) -> Self {
        Self { flight: Flight::load(flight), ..Self::default() }
    }
}

fn say(what: &str, done: io::Result<()>) {
    if let Err(why) = done {
        tg::log('W', &format!("{what}: {why}"));
    }
}

impl App {
    /// The receiver that runs and its aircraft, or the DJI drone. No name is better than a wrong one: on another channel, or on one
    /// that is no aircraft of the user's, it may be anybody's
    pub(crate) fn who_records(&self) -> Option<Who> {
        let on = &self.receive.running;
        if self.is_running() && on.source != Source::Dji {
            let is_known = on.name != unnamed(on.source) && self.fleet.crafts.iter().any(|c| c.is_same(on));
            let name = if is_known { on.name.clone() } else { String::new() };
            return Some(Who { engine: self.engine.clone(), channel: on.channel.clone(), name });
        }
        let dji = &self.receive.dji;
        let who = || Who { engine: Source::Dji.about().id.into(), channel: dji.aircraft.clone(), name: self.naming.dji.clone() };
        (dji.linked == Some(true)).then(who)
    }

    /// By its id: which model it is does not say whose it is
    fn djis_name(&self) -> String {
        if self.receive.dji.linked != Some(true) {
            return String::new();
        }
        let text = notes::read(&self.places.root.join("run/radio/seen.dji"), SEEN).unwrap_or_default();
        let seen = seen::parse(&text, &self.bar.recorder.boot);
        let craft = seen.and_then(|s| self.fleet.crafts.iter().find(|c| s.has(c)));
        craft.map(|c| c.name.clone()).filter(|n| *n != unnamed(Source::Dji)).unwrap_or_default()
    }

    /// Each round
    pub(crate) fn naming_tick(&mut self) {
        self.gps_tick();
        if self.now >= self.naming.second_at {
            self.naming.second_at = self.now + SECOND_MS;
            self.naming.dji = self.djis_name();
            self.flight_tick();
        }
        if self.now >= self.naming.look_at {
            self.naming.look_at = self.now + LOOK_MS;
            self.names_tick();
        }
    }

    fn gps_tick(&mut self) {
        let is_wanted = self.own_setting(GPS) == "on";
        if !is_wanted {
            (self.naming.last, self.naming.reads) = (None, None);
            say("positions stay noted", self.naming.flight.forget_places());
            return;
        }
        if let Some(read) = self.naming.reads.as_ref().and_then(|r| r.try_recv().ok()) {
            self.naming.reads = None;
            let failed = read.as_ref().err().map(|e| format!("no position: the system's log cannot be read: {e}"));
            if let Some(why) = failed.as_ref().filter(|_| !self.naming.gps_fails) {
                tg::log('W', why);
            }
            self.naming.gps_fails = failed.is_some();
            self.naming.last = read.ok().flatten().or(self.naming.last);
        }
        // DJI's own recordings have DJI's data
        if !GOGGLES || self.now < self.naming.gps_at || self.naming.reads.is_some() || self.receive.dji.linked == Some(true) {
            return;
        }
        self.naming.gps_at = self.now + GPS_MS;
        let (tell, told) = channel();
        let day = wall();
        // when nobody waits for it any more, it was switched off
        let begun = thread::Builder::new().name("gps".into()).spawn(move || _ = tell.send(gps::read(day)));
        say("no position", begun.map(|_| self.naming.reads = Some(told)));
    }

    /// What the receiver that runs says, once a second
    fn flight_tick(&mut self) {
        if !self.is_running() || self.receive.running.source == Source::Dji {
            return say("the flight's data is not kept", self.naming.flight.keep());
        }
        self.naming.is_done = false;
        let at = wall();
        if let Some(fix) = self.naming.last {
            say("the position is not noted", self.naming.flight.is_at(fix));
        }
        let letters = notes::bytes(&self.places.root.join("run/radio/osd"), osd_text::FILE_MOST);
        let said = letters.and_then(|b| osd_text::parse(&b, &self.engine)).and_then(|(then, grid)| Some((osd_text::since(then, self.now)?, grid.volts()?)));
        if let Some((ago, volts)) = said {
            say("the battery is not noted", self.naming.flight.has_volts(at - ago, volts));
        }
    }

    fn may_name(&mut self) -> bool {
        // these pages are about one of the recordings, by its place in the list
        let on_one = matches!(self.place, Place::Clip | Place::ClipDelete | Place::Play | Place::PlayAsk);
        let presses = self.place == Place::Clips && self.now - self.key_at < CALM_MS;
        if on_one || presses || self.recordings.making.goes_on() {
            return false;
        }
        let Quiet { receiver, aircraft, playing, .. } = self.quiet();
        // the recorder puts a recording's times right when it is over, and finds it by its first name
        let is_mended = !self.places.root.join("data/home/recorder.times").exists();
        !(receiver || aircraft || playing || self.bar.recorder.somebody_records()) && is_mended
    }

    fn names_tick(&mut self) {
        say("recordings get no names", self.recordings.by.gives_names(wall()));
        if self.naming.is_done || !self.may_name() {
            return;
        }
        if self.slot_now().is != Is::Ready || self.recordings.slot.cannot_write().is_some() {
            return;
        }
        match self.name_one() {
            Ok(true) => {
                // it may be a lossless one: that has the same name as before
                self.recordings.positions.some_come();
                self.look_at_card();
            }
            Ok(false) => {}
            Err(why) => {
                tg::log('W', &format!("a recording has no name yet: {why}"));
                self.naming.look_at = self.now + LATER_MS;
            }
        }
    }

    /// Whether something was done
    fn name_one(&mut self) -> io::Result<bool> {
        let (card, note, previews) = (self.places.card.clone(), self.places.naming(), self.places.previews());
        let r = &mut self.recordings;
        let mut known = Known { by: &mut r.by, favourites: &mut r.favourites, previews: &previews };
        if !naming::finish(&note, &card, &mut known)? {
            // the card that it is on is somewhere else
            return Ok(false);
        }
        let list = clips::all(&card);
        let read = |i: usize| list[i].movie(&card);
        known.by.all_there(&list)?;
        known.by.collect(&list, read)?;
        let Some((i, who)) = known.by.next(&list, read) else {
            self.naming.is_done = true;
            self.naming.flight.forget()?;
            return Ok(false);
        };
        let clip = &list[i];
        if (0..STILL_S).contains(&(wall() - clip.when)) {
            return Ok(false);
        }
        let movie = read(i);
        let began = begun_at(clip, &movie);
        let srt = began.and_then(|at| {
            let flight = &self.naming.flight;
            subtitle::text(at, movie.ms, &who, flight.place(at, at + movie.ms / 1000), |n| flight.volts(at + n))
        });
        if clip.parts > 0 {
            // lossless: it keeps its name, by which its parts and HDZero's program find it. A video made of it gets one
            if let Some(text) = srt {
                subtitle::store(&clip.file(&card, 1).with_extension(naming::SUBTITLES), &text)?;
            }
            known.by.is_named(&clip.name, clip.bytes, &clip.name)?;
            return Ok(true);
        }
        let Some(stem) = began.and_then(|at| naming::stem(at, &who)) else {
            known.by.is_named(&clip.name, clip.bytes, &clip.name)?;
            return Ok(true);
        };
        naming::give(&note, &card, &mut known, clip, &stem, srt.as_deref()).map(|_| true)
    }

    /// A video was made of the lossless recording `of`: it gets the name that the recording would have. What it is called now
    pub(crate) fn name_made(&mut self, of: &Path, file: &str) -> Option<String> {
        self.name_video(of, file).unwrap_or_else(|why| {
            tg::log('W', &format!("{file} has no other name: {why}"));
            None
        })
    }

    fn name_video(&mut self, of: &Path, file: &str) -> io::Result<Option<String>> {
        let (card, note, previews) = (self.places.card.clone(), self.places.naming(), self.places.previews());
        let list = clips::all(&card);
        let find = |name: &Path| list.iter().find(|c| c.name == name);
        let (Some(from), Some(video)) = (find(of), find(&of.with_file_name(file))) else { return Ok(None) };
        let movie = from.movie(&card);
        let r = &mut self.recordings;
        let who = r.by.noted(from, &movie).cloned();
        // of one from before Home noted who it was: at least the receiver
        let who = who.unwrap_or_else(|| Who { engine: Source::Hdzero.about().id.into(), ..Who::default() });
        let Some((at, stem)) = begun_at(from, &movie).and_then(|at| Some((at, naming::stem(at, &who)?))) else { return Ok(None) };
        let beside = from.file(&card, 1).with_extension(naming::SUBTITLES);
        let kept = notes::read(&beside, subtitle::MOST_BYTES);
        let text = kept.clone().or_else(|| subtitle::text(at, movie.ms, &who, None, |_| None));
        let mut known = Known { by: &mut r.by, favourites: &mut r.favourites, previews: &previews };
        if !naming::finish(&note, &card, &mut known)? {
            return Ok(None);
        }
        let Some(name) = naming::give(&note, &card, &mut known, video, &stem, text.as_deref())? else { return Ok(None) };
        if let Some(kept) = kept {
            // it went with the video; the next one made of the recording needs it, too
            subtitle::store(&beside, &kept)?;
        }
        let video = Clip { name: name.clone(), ..video.clone() };
        let is = video.movie(&card);
        known.by.is_made_of(who, &video, &is)?;
        Ok(name.file_name().map(|n| n.to_string_lossy().into_owned()))
    }
}
