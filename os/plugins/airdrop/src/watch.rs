//! The live picture of the goggles' panel for the browsers that watch: made in a thread that runs only while somebody does, and as
//! often as it is taken. A browser that is slow gets fewer pictures, never old ones.
//!
//! What a browser gets, again and again: the length of what follows (4 bytes, the lowest first), a letter, and
//! - `P`: width, height and the strip's first row (2 bytes each, the lowest first), and the strip as a JPEG file;
//! - `N`: the number of Home's page that is in the picture ([`crate::shown`]), as text. Empty: another one is on its way;
//! - `S`: another video begins: its width and height (2 bytes each, the lowest first), and 1 when it is the receiver's picture alone,
//!   where a click means nothing. Without it: 1920, 1080 and 0;
//! - `V`: a picture of the video: 1 for a key picture, when it came in ms (4 bytes, the lowest first), and its data;
//! - `W`: why there are only small pictures, for the user. Empty: no reason;
//! - `T`: why there is no picture, for the user. Empty: there is one. It comes each second when nothing changes.

use std::io::{ErrorKind, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, sleep, JoinHandle};
use std::time::{Duration, Instant};

use rustix::time::{clock_gettime, ClockId};
use tg_panel::jpeg::Jpeg;
use tg_panel::{Panel, Picture, STRIP};

use crate::checks;
use crate::feed::{Feed, Is};
use crate::film::Film;
use crate::mp4::{self, Mp4};
use crate::shown::Shown;
use plugin_share::rules::Picture as Which;

const QUALITY: u8 = 75;
/// Pictures a second, at most.
const RATE: u32 = 15;
const RATE_SLOWLY: u32 = 4;
/// After its work it rests at least twice as long: a third of one processor core is the most it takes.
const REST: u32 = 2;
/// While a receiver runs, which needs the processor more: a tenth.
const REST_SLOWLY: u32 = 9;
/// For visitors while somebody watches who is in: a twentieth.
const REST_ASIDE: u32 = 19;
/// How often it asks whether anything was drawn.
const ASK: Duration = Duration::from_millis(20);
const ASK_SLOWLY: Duration = Duration::from_millis(60);
/// So long after it was drawn a page is on the panel for certain.
const ON_PANEL: Duration = Duration::from_millis(60);
/// After something went wrong.
const AGAIN: Duration = Duration::from_secs(1);
#[cfg(any(target_os = "linux", target_os = "android"))]
const NICE: i32 = 10;

/// How long the processor worked for this thread. Waiting for it does not count: a busy one would only make the rests longer.
fn worked() -> Duration {
    let now = clock_gettime(ClockId::ThreadCPUTime);
    Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
}

/// The newest picture.
#[derive(Default)]
struct Frame {
    number: u64,
    size: (u16, u16),
    /// Each with the number of the picture in which it was new.
    strips: Vec<(u64, Vec<u8>)>,
    trouble: String,
    page: String,
    /// Login data may be in it.
    is_secret: bool,
}

struct Shared {
    over: AtomicBool,
    /// A receiver's picture is not certain any more: nothing comes after it.
    cut: AtomicBool,
    slowly: AtomicBool,
    /// Somebody has all of the last one.
    wanted: AtomicBool,
    now: Mutex<Frame>,
}

impl Shared {
    fn frame(&self) -> MutexGuard<'_, Frame> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// It runs until this is dropped.
pub struct Show {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Show {
    /// `root`: `/` on the goggles. `bell`: gets a byte for each new picture; it must not block.
    pub fn start(root: PathBuf, slowly: bool, bell: UnixStream) -> std::io::Result<Self> {
        Self::of(None, root, slowly, bell)
    }

    /// Only the receiver's picture, without all that lies over it, and only as long as `feed` is certain.
    pub fn feed(feed: Feed, root: PathBuf, bell: UnixStream) -> std::io::Result<Self> {
        Self::of(Some(feed), root, false, bell)
    }

    fn of(
        feed: Option<Feed>,
        root: PathBuf,
        slowly: bool,
        bell: UnixStream,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            over: AtomicBool::new(false),
            cut: AtomicBool::new(false),
            slowly: AtomicBool::new(slowly),
            wanted: AtomicBool::new(true),
            now: Mutex::default(),
        });
        let maker = Maker {
            shared: shared.clone(),
            shown: Shown::new(root.clone()),
            feed,
            root,
            bell,
            panel: None,
            jpeg: Jpeg::new(QUALITY),
            before: Picture::default(),
            is_secret: false,
        };
        let thread = thread::Builder::new()
            .name("screen".into())
            .spawn(move || maker.run())?;
        Ok(Show {
            shared,
            thread: Some(thread),
        })
    }

    pub fn slowly(&self, slowly: bool) {
        self.shared.slowly.store(slowly, Ordering::Relaxed);
    }

    /// See [`Show::feed`]: it has ended by itself.
    pub fn is_cut(&self) -> bool {
        let is_gone = self.thread.as_ref().is_none_or(JoinHandle::is_finished);
        is_gone || self.shared.cut.load(Ordering::Acquire)
    }
}

impl Drop for Show {
    fn drop(&mut self) {
        self.shared.over.store(true, Ordering::Relaxed);
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("the screen's thread crashed");
        }
    }
}

struct Maker {
    shared: Arc<Shared>,
    root: PathBuf,
    shown: Shown,
    /// `None`: all that is on the panel.
    feed: Option<Feed>,
    bell: UnixStream,
    panel: Option<Panel>,
    jpeg: Jpeg,
    before: Picture,
    /// Login data may be in the last picture.
    is_secret: bool,
}

impl Maker {
    fn run(mut self) {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if let Err(e) = rustix::process::nice(NICE) {
            eprintln!("the screen is not made with less right to the processor: {e}");
        }
        let mut next = Instant::now();
        let ask = if self.feed.is_some() { ASK_SLOWLY } else { ASK };
        while !self.shared.over.load(Ordering::Relaxed) {
            if self.feed.as_mut().is_some_and(|f| f.look() == Is::Over) {
                return self.cut();
            }
            let slowly = self.shared.slowly.load(Ordering::Relaxed);
            if Instant::now() < next || !self.shared.wanted.load(Ordering::Relaxed) {
                sleep(ask);
                continue;
            }
            let begun = Instant::now();
            match self.picture() {
                Ok(None) => sleep(if slowly { ASK_SLOWLY } else { ask }),
                Ok(Some(work)) => {
                    let (rest, rate) = match (&self.feed, slowly) {
                        (Some(_), true) => (REST_ASIDE, RATE_SLOWLY),
                        (Some(_), false) | (None, true) => (REST_SLOWLY, RATE_SLOWLY),
                        (None, false) => (REST, RATE),
                    };
                    let rests = Instant::now() + work * rest;
                    next = rests.max(begun + Duration::from_secs(1) / rate);
                }
                Err(e) => {
                    eprintln!("the screen cannot be read: {e}");
                    if self.feed.is_some() {
                        return self.cut();
                    }
                    self.panel = None;
                    self.shared.frame().trouble = "Screen not available".into();
                    self.ring();
                    next = Instant::now() + AGAIN;
                }
            }
        }
    }

    /// Nothing is left that a visitor could still get.
    fn cut(&mut self) {
        *self.shared.frame() = Frame::default();
        self.shared.cut.store(true, Ordering::Release);
        self.ring();
    }

    /// `None`: nothing was drawn. Else how long the processor worked.
    fn picture(&mut self) -> std::io::Result<Option<Duration>> {
        // before the picture is taken: a newer page is not in it for certain
        let page = match self.feed {
            None => self.shown.page(ON_PANEL, Instant::now()),
            Some(_) => None,
        };
        let page = page.map(str::to_string);
        let panel = match &mut self.panel {
            Some(panel) => panel,
            none => none.insert(Panel::open(&self.root)?),
        };
        // it is gone, and nothing was drawn since the last picture: who may not see that waits for this one
        let is_over = self.is_secret && !checks::is_secret(&self.root);
        if !panel.is_drawn() && !is_over {
            // so the last picture is still what is seen
            self.has_page(page);
            return Ok(None);
        }
        let begun = worked();
        let now = match &mut self.feed {
            None => panel.read()?,
            Some(feed) => {
                if feed.look() != Is::Sure {
                    return Ok(None);
                }
                let now = panel.video()?;
                // the layer may have got another program's picture while it was read
                if feed.look() != Is::Sure {
                    return Ok(None);
                }
                now
            }
        };
        // after it was read: Home says so before it draws it, and for a while afterwards
        self.is_secret = self.feed.is_none() && checks::is_secret(&self.root);
        let is_new = self.publish(&now);
        if !self.has_page(page) && is_new {
            self.ring();
        }
        self.before = now;
        Ok(Some(worked().saturating_sub(begun)))
    }

    /// Whether it rang for it.
    fn has_page(&mut self, page: Option<String>) -> bool {
        let mut frame = self.shared.frame();
        let page = page.unwrap_or_default();
        if page == frame.page {
            return false;
        }
        frame.page = page;
        drop(frame);
        self.ring();
        true
    }

    /// Only the strips that are not as before are packed. False: there are none.
    fn publish(&self, now: &Picture) -> bool {
        let same = (self.before.w, self.before.h) == (now.w, now.h);
        let is_new = |i: &usize| !same || self.before.strips.get(*i) != Some(&now.strips[*i]);
        let file = |i: usize| {
            let rows = STRIP.min(now.h - i * STRIP);
            (i, self.jpeg.file(&now.strips[i], now.w, rows))
        };
        let new: Vec<_> = (0..now.strips.len()).filter(is_new).map(file).collect();
        let mut frame = self.shared.frame();
        let turned = std::mem::replace(&mut frame.is_secret, self.is_secret) != self.is_secret;
        if new.is_empty() && frame.trouble.is_empty() {
            return turned;
        }
        frame.trouble.clear();
        frame.number += 1;
        frame.size = (now.w as u16, now.h as u16);
        let number = frame.number;
        frame.strips.resize_with(now.strips.len(), Default::default);
        for (i, file) in new {
            frame.strips[i] = (number, file);
        }
        true
    }

    fn ring(&mut self) {
        self.shared.wanted.store(false, Ordering::Relaxed);
        match self.bell.write(&[1]) {
            // when it is full, it rings already
            Err(e) if e.kind() != ErrorKind::WouldBlock => eprintln!("the screen's bell: {e}"),
            _ => {}
        }
    }
}

/// What one browser has, and what is on its way there.
#[derive(Default)]
pub struct Viewer {
    bytes: Vec<u8>,
    sent: usize,
    has: u64,
    trouble: String,
    /// It can play the video.
    pub plays: bool,
    /// It gets the video now.
    is_film: bool,
    /// The number of the video's last picture that it has.
    seen: u64,
    /// The page that it was told.
    page: String,
    /// It is a player, and gets the video as a file.
    file: Option<Mp4>,
    /// It has the login, so it may see login data.
    pub is_known: bool,
    /// It may not see what is there now.
    pub is_out: bool,
    /// Which video it wants. `None`: the best there is.
    pub wants: Option<Which>,
    /// The one that it may have now.
    pub video: Option<Which>,
    /// Without the video it gets small pictures: they are of all that is on the panel.
    pub may_small: bool,
    /// Said to the page: the size of the video, and whether it is the feed.
    said: ([u16; 2], bool),
    /// To say: why it gets no video.
    pub note: String,
    noted: String,
}

impl Viewer {
    /// See [`crate::mp4`].
    pub fn player(head: Vec<u8>) -> Self {
        Viewer {
            file: Some(Mp4::default()),
            ..Viewer::new(head, true)
        }
    }

    pub fn is_player(&self) -> bool {
        self.file.is_some()
    }

    /// Whether it gets small pictures now.
    pub fn is_small(&self) -> bool {
        !self.is_film && !self.is_player() && self.may_small
    }

    /// It gets the video, or waits for it.
    pub fn is_far(&self) -> bool {
        self.is_film || self.is_player()
    }

    /// From now on it gets this one.
    pub fn sees(&mut self, video: Option<Which>) {
        if self.video != video {
            self.video = video;
            // the numbers of the other one say nothing here
            self.seen = 0;
        }
    }

    /// `head`: what is sent first.
    pub fn new(head: Vec<u8>, plays: bool) -> Self {
        Viewer {
            bytes: head,
            plays,
            said: (mp4::SIZE, false),
            ..Viewer::default()
        }
    }

    /// What is still to be sent.
    pub fn rest(&self) -> &[u8] {
        &self.bytes[self.sent..]
    }

    pub fn took(&mut self, bytes: usize) {
        self.sent += bytes;
    }

    /// `runs`: the video comes. True: this one gets it.
    pub fn takes(&mut self, runs: bool) -> bool {
        let is_film = self.plays && runs;
        if is_film != self.is_film {
            self.is_film = is_film;
            // of the other kind it needs all, from a whole picture on
            self.has = 0;
            // but a player goes on where it was: what it had already would come at the wrong time
            if !self.is_player() {
                self.seen = 0;
            }
            // what was wrong with the pictures is not wrong with the video
            self.trouble.clear();
            self.page.clear();
        }
        is_film
    }

    /// What is new for it, once it has taken all before.
    /// `page`: that is in the video by now. `None`: not known.
    pub fn fill(&mut self, show: Option<&Show>, film: Option<&Film>, page: Option<&str>) {
        if !self.rest().is_empty() {
            return;
        }
        self.bytes.clear();
        self.sent = 0;
        if self.note != self.noted {
            self.noted.clone_from(&self.note);
            put(&mut self.bytes, b'W', &[self.note.as_bytes()]);
        }
        if self.is_film {
            if let Some(film) = film {
                let bytes = &mut self.bytes;
                if let Some(file) = &mut self.file {
                    let is_out = &mut self.is_out;
                    self.seen = film.after(self.seen, |unit| {
                        *is_out |= unit.is_key && file.is_other(unit.size);
                        if !*is_out {
                            file.add(bytes, unit.ms, unit.is_key, &unit.data, &unit.parts);
                        }
                    });
                    return;
                }
                let (said, is_feed) = (&mut self.said, self.video == Some(Which::Feed));
                self.seen = film.after(self.seen, |unit| {
                    if unit.is_key && *said != (unit.size, is_feed) {
                        *said = (unit.size, is_feed);
                        let size = unit.size.map(u16::to_le_bytes).concat();
                        put(bytes, b'S', &[&size, &[is_feed.into()]]);
                    }
                    let head = [u8::from(unit.is_key)];
                    put(bytes, b'V', &[&head, &unit.ms.to_le_bytes(), &unit.data]);
                });
                let page = page.unwrap_or("");
                if self.seen > 0 && page != self.page {
                    page.clone_into(&mut self.page);
                    put(&mut self.bytes, b'N', &[page.as_bytes()]);
                }
            }
            return;
        }
        let Some(show) = show.filter(|_| self.is_small()) else {
            return;
        };
        let frame = show.shared.frame();
        if frame.is_secret && !self.is_known {
            self.is_out = true;
            return;
        }
        if frame.trouble != self.trouble {
            self.trouble.clone_from(&frame.trouble);
            put(&mut self.bytes, b'T', &[self.trouble.as_bytes()]);
        }
        let (w, h) = frame.size;
        let new = frame.strips.iter().enumerate();
        for (i, (_, file)) in new.filter(|(_, strip)| strip.0 > self.has) {
            let place = [w, h, (i * STRIP) as u16].map(u16::to_le_bytes);
            put(&mut self.bytes, b'P', &[&place.concat(), file]);
        }
        self.has = frame.number;
        if frame.page != self.page {
            self.page.clone_from(&frame.page);
            put(&mut self.bytes, b'N', &[self.page.as_bytes()]);
        }
        if self.bytes.is_empty() {
            show.shared.wanted.store(true, Ordering::Relaxed);
        }
    }

    /// So that a browser that is gone is noticed, and the page knows that we are there.
    pub fn beat(&mut self) {
        if self.rest().is_empty() && self.file.is_none() {
            (self.bytes, self.sent) = (vec![], 0);
            put(&mut self.bytes, b'T', &[self.trouble.as_bytes()]);
        }
    }
}

fn put(to: &mut Vec<u8>, kind: u8, parts: &[&[u8]]) {
    let long = 1 + parts.iter().map(|p| p.len()).sum::<usize>();
    to.extend((long as u32).to_le_bytes());
    to.push(kind);
    parts.iter().for_each(|p| to.extend_from_slice(p));
}
