//! The goggles' web page asks here for Settings and Logs, and for a change there: one request in a line of its own, one answer, and
//! the line ends. Never waited for. What may be asked is in home_pages::web.

use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};

use home_pages::home::{LogView, Place, Typed, Wish};
use home_pages::look::Look;
use home_pages::movie::State;
use home_pages::services::{GOGGLES, NETWORK};
use home_pages::slot::Is;
use home_pages::tones::Tones;
use home_pages::web::{self, May, What};
use home_pages::{health, logs};
use home_ui::tg;

use crate::grant::PASSWORD;
use crate::{App, Places, NOT_SAVED};

/// The web server of the goggles is the only one that asks
const LINES: usize = 4;
const REQUEST: usize = 4096;
/// Whoever does not ask, or does not take its answer
const PATIENCE_MS: i64 = 5000;
/// So many files are read for one answer: Home goes on meanwhile. The page asks again for the others
const READ_AT_ONCE: usize = 4;
const NO_CORE: &str = "Not done: no answer";

#[derive(Default)]
pub(crate) struct Web {
    door: Option<UnixListener>,
    lines: Vec<Line>,
    /// The browser is shown the recordings, whatever page is open here
    pub(crate) lists: bool,
}

struct Line {
    stream: UnixStream,
    since: i64,
    got: Vec<u8>,
    /// Empty: it still asks
    answer: Vec<u8>,
    sent: usize,
}

/// `None`: not now
fn later<T>(done: io::Result<T>) -> io::Result<Option<T>> {
    match done {
        Ok(done) => Ok(Some(done)),
        Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => Ok(None),
        Err(e) => Err(e),
    }
}

impl Line {
    /// Whether all of the request is there
    fn read(&mut self) -> io::Result<bool> {
        let mut bytes = [0; REQUEST];
        while let Some(n) = later(self.stream.read(&mut bytes))? {
            if n == 0 {
                return Ok(true);
            }
            self.got.extend(&bytes[..n]);
            if self.got.len() > REQUEST {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        Ok(false)
    }

    /// Whether it has all of it
    fn give(&mut self) -> io::Result<bool> {
        while self.sent < self.answer.len() {
            match later(self.stream.write(&self.answer[self.sent..]))? {
                Some(n) => self.sent += n,
                None => return Ok(false),
            }
        }
        Ok(true)
    }
}

impl Web {
    /// We are the only home screen: what is left there is of one that has ended
    pub(crate) fn open(places: &Places) -> Self {
        let path = places.root.join("run/home/web.sock");
        let _ = fs::remove_file(&path);
        let open = || {
            let door = UnixListener::bind(&path)?;
            door.set_nonblocking(true)?;
            Ok(door)
        };
        let door = open().inspect_err(|why: &io::Error| tg::log('W', &format!("no Settings on the web page: {why}"))).ok();
        Self { door, ..Self::default() }
    }

    fn greet(&mut self, now: i64) {
        while self.lines.len() < LINES {
            let Some(Ok((stream, _))) = self.door.as_ref().map(UnixListener::accept) else { return };
            if stream.set_nonblocking(true).is_ok() {
                self.lines.push(Line { stream, since: now, got: vec![], answer: vec![], sent: 0 });
            }
        }
    }
}

impl App {
    pub(crate) fn web_step(&mut self) {
        self.web.greet(self.now);
        for mut line in std::mem::take(&mut self.web.lines) {
            let is_late = self.now - line.since > PATIENCE_MS;
            if line.answer.is_empty() && line.read().unwrap_or(false) {
                let got = std::mem::take(&mut line.got);
                line.answer = std::str::from_utf8(&got).ok().and_then(web::parse).map_or("{}".into(), |r| self.web_answer(r.may, r.what)).into_bytes();
            }
            let is_done = !line.answer.is_empty() && line.give().unwrap_or(true);
            if !is_done && !is_late {
                self.web.lines.push(line);
            }
        }
    }

    /// No receiver of ours, and no DJI drone
    pub(crate) fn is_on_the_ground(&self) -> bool {
        let dji = &self.receive;
        !self.is_busy() && !dji.lost_one() && dji.dji.linked != Some(true)
    }

    fn web_answer(&mut self, asked: May, what: What) -> String {
        // the web server has looked, too; but a receiver or a drone may have come a moment ago
        let may = if self.is_on_the_ground() { asked } else { May::Read };
        let (place, at, said) = match what {
            What::Log(log) => return self.web_log(log),
            What::Clips => return self.web_clips(may),
            What::Keys(said) => return self.web_keys(asked, said),
            What::Page(page) => {
                let (place, at) = page.unwrap_or_else(|| self.with_home(web::first));
                self.web_look(place);
                (place, at, None)
            }
            What::Press { place, at, seen, key } => {
                self.web_look(place);
                let done = self.with_home(|h| web::wishes(h, may, place, at, seen, key));
                (place, at, done.and_then(|all| self.web_grant(place, at, all)).err())
            }
            What::Slide { place, at, seen, to } => {
                self.web_look(place);
                let done = self.with_home(|h| web::slid(h, may, place, at, seen, to));
                (place, at, done.and_then(|all| self.web_grant(place, at, all)).err())
            }
            What::Type { place, at, seen, text } => {
                self.web_look(place);
                let done = self.with_home(|h| web::typed(h, may, place, at, seen, text));
                (place, at, done.and_then(|(typed, key)| self.web_typed(at, typed, &key, text)).err())
            }
        };
        // what the core says to a change comes later, and then it is said here as on the goggles
        let said = said.map_or_else(|| self.notice.clone(), str::to_owned);
        self.with_home(|h| web::show(h, place, at, &said))
    }

    /// What Home reads when one of its own pages is opened
    fn web_look(&mut self, place: Place) {
        self.parts.list.iter_mut().for_each(|p| p.look_at_settings());
        self.parts.look(self.now);
        match place {
            Place::Part => (self.bar.own, self.bar.tones) = (Look::load(&self.places.root), Tones::load(&self.places.root)),
            Place::Group | Place::Osd => self.given = self.given_now(),
            Place::System | Place::Status => {
                let slot = self.slot_now();
                self.readings = self.meter.take(self.now, slot).into();
                self.health = health::load();
            }
            _ => {}
        }
    }

    fn web_grant(&mut self, place: Place, at: usize, all: Vec<Wish>) -> Result<(), &'static str> {
        for wish in all {
            match wish {
                Wish::Set(part, all) => {
                    if !all.into_iter().all(|(key, value)| self.set(part, &key, &value)) {
                        return Err(NOT_SAVED);
                    }
                }
                Wish::Ask { what, a, b } if place == Place::Service => self.web_ask_nth(at, what, &a, &b)?,
                Wish::Keep(fleet) => self.keep_by(*fleet, "web page"),
                Wish::KeepOsd(_) | Wish::Tones(_) | Wish::OwnLook(_) => self.grant(wish),
                _ => return Err("On goggles only"),
            }
        }
        self.dirty = true;
        Ok(())
    }

    fn web_typed(&mut self, at: usize, typed: Typed, key: &str, text: &str) -> Result<(), &'static str> {
        self.dirty = true;
        match typed {
            Typed::Part if self.set(at, key, text) => Ok(()),
            Typed::Part => Err(NOT_SAVED),
            Typed::Service => self.web_ask_nth(at, "set", key, text),
            Typed::Goggles => self.web_ask(NETWORK, "set", key, text),
            Typed::Password if text.len() < PASSWORD => Err("Password: 8 to 63 characters"),
            Typed::User | Typed::Password => self.web_ask(GOGGLES, "set", key, text),
            Typed::Name | Typed::RadioName => Err("On goggles only"),
        }
    }

    fn web_ask_nth(&mut self, at: usize, what: &str, a: &str, b: &str) -> Result<(), &'static str> {
        let id = self.core.now.list.get(at).map(|s| s.id.clone()).ok_or(NO_CORE)?;
        self.web_ask(&id, what, a, b)
    }

    fn web_ask(&mut self, id: &str, what: &str, a: &str, b: &str) -> Result<(), &'static str> {
        self.core.ask(what, id, a, b).map_err(|_| NO_CORE)
    }

    /// A page that is open on one of them, or was before this one, keeps its place in the list
    fn holds_a_clip(&self) -> bool {
        let of_one = |p: Place| matches!(p, Place::Clip | Place::ClipDelete | Place::Play | Place::PlayAsk | Place::Tile);
        of_one(self.place) || self.trail.iter().any(|step| of_one(step.place))
    }

    fn web_clips(&mut self, may: May) -> String {
        self.recordings.web_wants = Some(self.now);
        if !self.holds_a_clip() {
            self.look_at_card();
            self.dirty = true;
        }
        let r = &self.recordings;
        let unknown: Vec<_> = r.movies.borrow().iter().enumerate().filter(|(_, m)| m.state == State::Unknown).map(|(i, _)| i).collect();
        // not while a receiver or a recorder needs the goggles
        let reads = may > May::Read;
        if reads {
            unknown.iter().take(READ_AT_ONCE).for_each(|i| drop(r.movie(&self.places.card, *i)));
        }
        // nobody asks for it now
        let trouble = if !reads && r.slot.is == Is::LetGo { r.slot.said() } else { r.slot_trouble.into() };
        let comes = trouble.is_empty() && matches!(r.slot.is, Is::Looks | Is::LetGo);
        let more = reads && (comes || unknown.len() > READ_AT_ONCE);
        self.web.lists = true;
        let list = self.with_home(|h| web::show_clips(h, &trouble, more));
        self.web.lists = false;
        list
    }

    fn web_log(&mut self, log: LogView) -> String {
        let all = self.parts.logs();
        let log = LogView { file: if log.file < all.len() { log.file } else { 0 }, ..log };
        let found = all.get(log.file).map(|l| logs::load(&l.path, log.level, &log.who)).unwrap_or_default();
        let names = self.with_home(web::known_names);
        let sources: Vec<_> = all.into_iter().map(|l| l.name).collect();
        web::show_log(&sources, &log, &found.names, &found.lines, &names)
    }
}
