//! The goggles' web page asks here for Settings and Logs, and for a change there: one request in a line of its own, one answer, and
//! the line ends. Never waited for. What may be asked is in home_pages::web.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd};
use std::os::unix::net::{UnixListener, UnixStream};

use std::thread::sleep;
use std::time::Duration;

use home_pages::home::{Home, LogView, Place, Wish};
use home_pages::movie::State;
use home_pages::slot::Is;
use home_pages::web::{self, May, Photo, What};
use home_pages::{health, logs, photo};
use home_ui::{socket, tg};

use crate::browse::Browser;
use crate::web_slides::Slides;
use crate::{App, Places, NOT_SAVED};

/// The web server of the goggles is the only one that asks
const LINES: usize = 4;
const REQUEST: usize = 4096;
/// Whoever does not ask, or does not take its answer
const PATIENCE_MS: i64 = 5000;
/// So long the page waits for a look at the card. Then it is told what is known, and asks again
const LOOKS_MS: i64 = 2000;
/// So many files are read for one answer. The page asks again for the others
pub(crate) const READ_AT_ONCE: usize = 4;
/// So long an answer to a warning counts: the page asks for it anew every few seconds while it is open, and gets another word each time
const WARNED_MS: i64 = 120_000;
/// So many words count at once: of the browsers that have it open, and of an answer on its way
const WARNED: usize = 8;
/// After an answer nobody wakes Home for so long: else one that asks again and again would keep it busy, also beside a receiver. So long is
/// also waited for the rest of a request. As often as Home looks while somebody presses
const REST_MS: i64 = 20;

/// What the page of the recordings needs of the card besides its list
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reads {
    /// A receiver or a recorder needs the goggles
    Nothing,
    /// The lengths
    Files,
}

#[derive(Default)]
pub(crate) struct Web {
    door: Option<UnixListener>,
    lines: Vec<Line>,
    /// The door could not be opened, as without memory: until the next round nobody is waited for
    is_stuck: bool,
    /// The last answer
    answered: Option<i64>,
    /// The browser is shown the recordings, whatever page is open here
    pub(crate) lists: bool,
    /// The warnings that were shown in a browser, the last one at the end
    warned: Vec<Warned>,
    pub(crate) browser: Browser,
    /// It has changed the recordings
    pub(crate) lists_again: bool,
    /// The page of the recordings is asked for: a look at the card has to begin, see card_look.rs
    pub(crate) wants_look: Option<Reads>,
    /// So many of these looks have begun, and have ended
    begun: u64,
    pub(crate) looked: u64,
    /// Who asks now has no login, and gave no password with it: what is done is done with a guest's rights
    pub(crate) is_guest: bool,
    /// Who asks now has no login: the answer is a guest's, also to a change with the password
    pub(crate) is_for_guest: bool,
    /// A request for the pages is answered, and what is done meanwhile is done with its right. The buttons only wait then
    pub(crate) is_asked: bool,
    pub(crate) slides: Slides,
}

struct Warned {
    /// The region
    of: usize,
    since: i64,
    word: String,
}

/// Nobody can guess it
fn new_word() -> io::Result<String> {
    let mut bytes = [0; 16];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

struct Line {
    stream: UnixStream,
    since: i64,
    got: Vec<u8>,
    /// It is answered when so many looks at the card have ended
    waits: Option<u64>,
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
            if self.got.len() > if web::is_photo(&self.got) { web::PHOTO_MOST } else { REQUEST } {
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

    pub(crate) fn look_begins(&mut self) {
        self.begun += u64::from(self.wants_look.take().is_some());
    }

    fn waits_for_card(&self) -> bool {
        self.lines.iter().any(|l| l.waits.is_some())
    }

    /// The warning before this region goes to a browser: the word for its answer. `None`: it cannot be answered there
    fn warns(&mut self, of: usize, now: i64) -> Option<String> {
        let word = new_word().inspect_err(|why| tg::log('W', &format!("no word for a warning on the web page: {why}"))).ok()?;
        let kept = self.warned.len().saturating_sub(WARNED - 1);
        self.warned.drain(..kept);
        self.warned.push(Warned { of, since: now, word: word.clone() });
        Some(word)
    }

    /// Whether this answers that warning. Then all of them are to be read anew
    pub(crate) fn is_answered(&mut self, of: usize, word: &str, now: i64) -> bool {
        let is = self.warned.iter().any(|w| w.of == of && w.word == word && now - w.since < WARNED_MS);
        if is {
            self.warned.clear();
        }
        is
    }

    /// How long may be waited, `ms` at most, and what ends it: somebody at the door, who is heard in this round. While there is no room for
    /// another one nothing is listened to
    pub(crate) fn bell(&self, now: i64, ms: i32) -> (i32, Option<RawFd>) {
        let (ms, door) = self.door_for(now, ms);
        (ms, door.map(|fd| fd.as_raw_fd()))
    }

    fn door_for(&self, now: i64, ms: i32) -> (i32, Option<BorrowedFd<'_>>) {
        // the clock may be of the round before
        let rest = self.answered.map_or(0, |at| (at + REST_MS - now).min(REST_MS) as i32);
        if rest > 0 {
            return (ms.min(rest), None);
        }
        // who has not said everything keeps nobody else waiting
        let ms = if self.lines.iter().any(|l| l.answer.is_empty()) { ms.min(REST_MS as i32) } else { ms };
        let door = self.door.as_ref().filter(|_| self.lines.len() < LINES && !self.is_stuck);
        (ms, door.map(AsFd::as_fd))
    }

    /// Whether somebody is at the door, and may wake us
    #[cfg(test)]
    pub(crate) fn is_rung(&self, now: i64) -> bool {
        self.door_for(now, 0).1.is_some_and(|fd| socket::has_news(fd, 0))
    }

    /// Until somebody asks, `ms` at most
    pub(crate) fn wait(&self, now: i64, ms: i32) {
        match self.door_for(now, ms) {
            (ms, Some(fd)) => _ = socket::has_news(fd, ms),
            (ms, None) => sleep(Duration::from_millis(u64::try_from(ms).unwrap_or(0))),
        }
    }

    fn greet(&mut self, now: i64) {
        self.is_stuck = false;
        while self.lines.len() < LINES {
            let stream = match self.door.as_ref().map(|door| later(door.accept())) {
                Some(Ok(Some((stream, _)))) => stream,
                Some(Err(_)) => return self.is_stuck = true,
                Some(Ok(None)) | None => return,
            };
            if stream.set_nonblocking(true).is_ok() {
                self.lines.push(Line { stream, since: now, got: vec![], waits: None, answer: vec![], sent: 0 });
            }
        }
    }
}

impl App {
    pub(crate) fn web_step(&mut self) {
        self.web_slides_step();
        self.web.greet(self.now);
        if self.web.waits_for_card() {
            self.found_tick();
        }
        for mut line in std::mem::take(&mut self.web.lines) {
            let is_late = self.now - line.since > PATIENCE_MS;
            // one that fails is gone
            let asked = if line.answer.is_empty() && line.waits.is_none() { line.read() } else { Ok(false) };
            let Ok(is_whole) = asked else { continue };
            if is_whole && self.web_wants_card(&line.got) {
                // one that is under way may have begun before
                line.waits = Some(self.web.begun + 1);
            }
            let has_card = line.waits.is_some_and(|n| self.web.looked >= n || self.now - line.since >= LOOKS_MS);
            if has_card || is_whole && line.waits.is_none() {
                line.waits = None;
                let got = std::mem::take(&mut line.got);
                self.web.answered = Some(self.now);
                let answer = match web::sent_photo(&got) {
                    Some(photo) => self.web_photo(&photo),
                    None => std::str::from_utf8(&got).ok().and_then(web::parse).map_or("{}".into(), |r| self.web_answer_to(r)),
                };
                line.answer = answer.into_bytes();
            }
            let is_done = !line.answer.is_empty() && line.give().unwrap_or(true);
            if !is_done && !is_late {
                self.web.lines.push(line);
            }
        }
        if self.web.waits_for_card() {
            self.look_tick();
        }
    }

    /// The recordings are asked for: the card is looked at first, and no press waits for it
    fn web_wants_card(&mut self, got: &[u8]) -> bool {
        let request = std::str::from_utf8(got).ok().filter(|_| !web::is_photo(got)).and_then(web::parse);
        let Some(web::Request { may, what: What::Clips, .. }) = request else { return false };
        self.recordings.web_wants = Some(self.now);
        if !self.holds_a_clip() {
            self.slot_now();
            self.look_at_room_again();
        }
        let reads = self.web_may(may, &What::Clips) > May::Read;
        self.web.wants_look = Some(if reads { Reads::Files } else { Reads::Nothing });
        true
    }

    /// No receiver of ours, and no DJI drone
    pub(crate) fn is_on_the_ground(&self) -> bool {
        !self.is_busy() && self.is_without_dji()
    }

    fn is_without_dji(&self) -> bool {
        let dji = &self.receive;
        !dji.lost_armed() && dji.dji.linked != Some(true)
    }

    /// The web server has looked, too; but a receiver or a drone may have come a moment ago. Neither locks a page for who is logged in, or
    /// on the cable, or gave the password with it; for a guest without it a drone does, and beside a receiver of ours each row says for
    /// itself. The recordings' files are read for nobody then
    fn web_may(&mut self, asked: May, what: &What) -> May {
        let is_fine = match what {
            What::Clips => web::settled(asked) == asked && self.is_on_the_ground(),
            _ => !self.web.is_guest || self.is_without_dji(),
        };
        if is_fine {
            web::settled(asked)
        } else {
            May::Read
        }
    }

    /// The web server names a guest, and says whether the password was right. Who is not sure to be known is a guest, too
    fn web_is_by(&mut self, is_guest: bool, may: May) {
        self.web.is_guest = web::acts_as_guest(is_guest, may);
        self.web.is_for_guest = self.web.is_guest || is_guest;
    }

    fn web_is_by_nobody(&mut self) {
        (self.web.is_guest, self.web.is_for_guest) = (false, false);
    }

    /// The answer is the drone's page as it is then
    fn web_photo(&mut self, sent: &Photo) -> String {
        self.web_is_by(sent.is_guest, sent.may);
        let (at, page) = (sent.at, What::Page(Some((Place::Picture, sent.at))));
        let may = self.web_may(sent.may, &page);
        let said = self.take_sent_photo(may, sent).err().unwrap_or_default();
        let answer = self.browse(Place::Picture, at, |app| app.with_home(|h| web::show(h, may, Place::Picture, at, &said)));
        self.web_is_by_nobody();
        answer
    }

    fn take_sent_photo(&mut self, may: May, sent: &Photo) -> Result<(), String> {
        let at = sent.at;
        let all = self.browse(Place::Picture, at, |app| app.with_home(|h| web::takes_photo(h, may, at, sent.mark)))?;
        self.web_guard(Place::Picture, at, &all, "")?;
        let cut = photo::sent(sent.picture).ok_or("Invalid image")?;
        let craft = self.fleet.crafts.get(at).cloned().ok_or("Not in the list")?;
        self.notice.clear();
        let is_kept = self.browse(Place::Picture, at, |app| app.keep_photo(at, craft, &cut));
        self.dirty = true;
        is_kept.then_some(()).ok_or_else(|| NOT_SAVED.into())
    }

    fn web_answer_to(&mut self, request: web::Request) -> String {
        self.web_is_by(request.is_guest, request.may);
        self.web.is_asked = !matches!(request.what, What::Keys(_));
        let answer = self.web_answer_of_now(request.may, request.what);
        self.web_is_by_nobody();
        self.web.is_asked = false;
        answer
    }

    fn web_answer(&mut self, asked: May, what: What) -> String {
        let may = self.web_may(asked, &what);
        let is_opened = matches!(what, What::Page(_));
        let (place, at, said) = match what {
            What::Log(log) => return self.web_log(log),
            What::Clips => return self.web_clips(asked, may),
            What::Keys(all) => return self.web_keys(asked, &all),
            What::Page(page) => {
                let (place, at) = page.unwrap_or_else(|| self.with_home(web::first));
                self.web_look(place, at);
                (place, at, None)
            }
            What::Of(id) => {
                let Some((place, at)) = self.with_home(|h| web::service_page(h, id)) else { return "{}".into() };
                self.web_look(place, at);
                (place, at, None)
            }
            What::Choose { place, at, seen, to } => self.web_does(place, at, "", |h| web::chosen(h, may, place, at, seen, to)),
            What::Press { place, at, seen, key, word } => self.web_does(place, at, word, |h| web::wishes(h, may, place, at, seen, key)),
            What::Slide { place, at, seen, to } => {
                self.web_look(place, at);
                let all = self.browse(place, at, |app| app.with_home(|h| web::slid(h, may, place, at, seen, to)));
                let done = all.map_err(String::from).and_then(|all| self.web_slid(place, at, all));
                Self::web_done(place, at, done)
            }
            What::Type { place, at, seen, text } => {
                self.web_look(place, at);
                let wish = self.browse(place, at, |app| app.with_home(|h| web::typed(h, may, place, at, seen, text)));
                let done = wish.map_err(String::from).and_then(|wish| self.web_typed(place, at, wish, text));
                Self::web_done(place, at, done)
            }
        };
        // the recordings have a page of their own there, and what needs the goggles' own screen has none
        let (place, at) = match place {
            Place::Clips => return web::show_moved(place, &self.notice),
            place if web::address(place, at).is_none() => (Place::Home, 0),
            place => (place, at),
        };
        // what the core says to a change comes later, and then it is said here as on the goggles
        let said = said.unwrap_or_else(|| self.notice.clone());
        let page = self.browse(place, at, |app| app.with_home(|h| web::show(h, may, place, at, &said)));
        // only who opens the warning gets a word, not who is refused. It says that it was read; a guest's answer needs the password, too
        let is_warned = is_opened && place == Place::RegionAsk && (may >= May::Sure || self.web.is_for_guest);
        let word = if is_warned { self.web.warns(at, self.now) } else { None };
        match word {
            Some(word) => web::with_word(page, &word),
            None => page,
        }
    }

    /// `word`: what came with the page, of a warning
    fn web_does(
        &mut self,
        place: Place,
        at: usize,
        word: &str,
        wishes: impl FnOnce(&Home) -> Result<Vec<Wish>, &'static str>,
    ) -> (Place, usize, Option<String>) {
        self.web_look(place, at);
        let all = self.browse(place, at, |app| app.with_home(wishes));
        let done = all.map_err(String::from).and_then(|all| self.web_grant(place, at, all, word));
        Self::web_done(place, at, done)
    }

    /// Why not, on the page that it was
    fn web_done(place: Place, at: usize, done: Result<(Place, usize), String>) -> (Place, usize, Option<String>) {
        match done {
            Ok((place, at)) => (place, at, None),
            Err(why) => (place, at, Some(why)),
        }
    }

    /// What a browser sees of Status is of now, whatever the page that is open on the goggles has kept
    fn web_answer_of_now(&mut self, asked: May, what: What) -> String {
        let kept = std::mem::take(&mut self.on_status);
        let answer = self.web_answer(asked, what);
        self.on_status = kept;
        answer
    }

    /// What Home reads when one of its own pages is opened
    fn web_look(&mut self, place: Place, at: usize) {
        self.parts.list.iter_mut().for_each(|p| p.look_at_settings());
        self.parts.look(self.now);
        match place {
            Place::Part => self.look_at_picture(),
            Place::Plugins | Place::Sure => self.look_at_plugins(),
            Place::Clip | Place::ClipDelete => self.web_look_at_clip(at),
            Place::Group | Place::Osd | Place::General => self.given = self.given_now(),
            Place::System | Place::Status => {
                let slot = self.slot_now();
                self.readings = self.meter.take(self.now, slot).into();
                self.health = health::load();
            }
            _ => {}
        }
    }

    /// A page that is open on one of them, or was before this one, keeps its place in the list
    pub(crate) fn holds_a_clip(&self) -> bool {
        let of_one = |p: Place| matches!(p, Place::Clip | Place::ClipDelete | Place::Play | Place::PlayAsk | Place::Tile);
        of_one(self.place) || self.trail.iter().any(|step| of_one(step.place))
    }

    fn web_clips(&mut self, asked: May, may: May) -> String {
        let r = &self.recordings;
        let is_unknown = r.movies.borrow().iter().any(|m| m.state == State::Unknown);
        // the card is slow: it is not known yet what is new
        let is_late = self.web.wants_look.is_some() || r.looking.as_ref().is_some_and(|l| l.for_web);
        // not while a receiver or a recorder needs the goggles
        let reads = may > May::Read;
        // nobody asks for it now
        let trouble = if !reads && r.slot.is == Is::LetGo { r.slot.said() } else { r.slot_trouble.into() };
        let comes = trouble.is_empty() && matches!(r.slot.is, Is::Looks | Is::LetGo);
        let more = reads && (comes || is_unknown || is_late);
        self.web.lists = true;
        // the files are one thing, and the settings above them another
        let may = if self.web.is_guest { may } else { web::settled(asked) };
        let list = self.with_home(|h| web::show_clips(h, may, &trouble, more));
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
