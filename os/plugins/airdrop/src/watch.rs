//! The live picture of the goggles' panel for the browsers that watch: made in a thread that runs only while somebody does, and as
//! often as it is taken. A browser that is slow gets fewer pictures, never old ones.
//!
//! What a browser gets, again and again: the length of what follows (4 bytes, the lowest first), a letter, and
//! - `P`: width, height and the strip's first row (2 bytes each, the lowest first), and the strip as a JPEG file;
//! - `N`: the number of Home's page that is in the picture ([`crate::shown`]), as text. Empty: another one is on its way;
//! - `O`: the same as `P` for what lies over the picture or the video, beside a receiver. The JPEG file is twice as high as its strip:
//!   the colours, as strong as they are opaque, and below them the opacity as brightness. Without a file: it is clear there;
//! - `S`: another video begins: its width and height (2 bytes each, the lowest first), and 1 when it is the receiver's picture alone,
//!   where a click means nothing, or 2 when `O` comes with it. Without it: 1920, 1080 and 0;
//! - `V`: a picture of the video: 1 for a key picture, when it came in ms (4 bytes, the lowest first), and its data;
//! - `W`: why there are only small pictures, for the user. Empty: no reason, or a lock beside a receiver;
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
use tg_panel::{Over, Panel, Picture, STRIP};

use crate::checks;
use crate::feed::{Feed, Is};
use crate::film::Film;
use crate::keys::Keys;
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
/// Beside a receiver its picture and what lies over it are made apart: a quarter as wide and high, it takes a quarter of the work of
/// all in one. So with the same tenth of a core it comes about four times as often.
const RATE_UNDER: u32 = 8;
/// What lies over it is made only when it was drawn. As long as something moves there it takes another tenth: a fifth for both.
const RATE_OVER: u32 = 5;
/// Without a press for a while the layer is read less often, for a 25th of a core at most: a receiver's own numbers change all the time, and
/// beside Analog each read takes memory and processor from it.
const REST_CALM: u32 = 24;
const RATE_CALM: u32 = 2;
/// So long after a press it is read as often as may be: a menu opens, moves and closes.
const QUICK: Duration = Duration::from_secs(2);
/// Each question costs the display half a millisecond.
const ASK_APART: Duration = Duration::from_millis(40);
/// And without a press, when nobody gets small pictures.
const ASK_CALM: Duration = Duration::from_millis(120);
/// It could not be told apart: all in one for so long.
const IN_ONE: Duration = Duration::from_secs(1);
/// How often it asks whether anything was drawn.
const ASK: Duration = Duration::from_millis(20);
const ASK_SLOWLY: Duration = Duration::from_millis(60);
/// So long after it was drawn a page is on the panel for certain.
const ON_PANEL: Duration = Duration::from_millis(60);
/// After something went wrong.
const AGAIN: Duration = Duration::from_secs(1);
#[cfg(any(target_os = "linux", target_os = "android"))]
const NICE: i32 = 10;
/// Beside a receiver, but for the time after a press: as the copy of its video, which comes first.
#[cfg(any(target_os = "linux", target_os = "android"))]
const NICE_CALM: i32 = 19;

/// How long the processor worked for this thread. Waiting for it does not count: a busy one would only make the rests longer.
fn worked() -> Duration {
    let now = clock_gettime(ClockId::ThreadCPUTime);
    Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
}

/// When the receiver's picture may be made again, and what lies over it. Each rests after its own work, so that neither waits for the other.
struct Turns {
    under: Instant,
    over: Instant,
    /// Somebody has pressed a button: until then.
    quick: Instant,
}

impl Turns {
    fn new(now: Instant) -> Self {
        Turns {
            under: now,
            over: now,
            quick: now,
        }
    }

    fn is_under(&self, now: Instant) -> bool {
        now >= self.under
    }

    fn is_over(&self, now: Instant) -> bool {
        now >= self.over
    }

    fn under_made(&mut self, begun: Instant, now: Instant, work: Duration) {
        self.under = Self::next(begun, now, work, (REST_SLOWLY, RATE_UNDER));
    }

    fn over_made(&mut self, begun: Instant, now: Instant, work: Duration) {
        self.over = if self.is_quick(now) {
            Self::next(begun, now, work, (REST_SLOWLY, RATE_OVER))
        } else {
            Self::next(begun, now, work, (REST_CALM, RATE_CALM))
        };
    }

    /// What it had rested for already counts no more: the next change is read at once.
    fn pressed(&mut self, now: Instant) {
        if !self.is_quick(now) {
            self.over = now;
        }
        self.quick = now + QUICK;
    }

    fn is_quick(&self, now: Instant) -> bool {
        now < self.quick
    }

    fn next(begun: Instant, now: Instant, work: Duration, (rest, rate): (u32, u32)) -> Instant {
        (now + work * rest).max(begun + Duration::from_secs(1) / rate)
    }
}

/// The newest picture.
#[derive(Default)]
struct Frame {
    number: u64,
    size: (u16, u16),
    /// Each with the number of the picture in which it was new.
    strips: Vec<(u64, Vec<u8>)>,
    /// The same of what lies over them. Empty ones are clear.
    over_size: (u16, u16),
    over: Vec<(u64, Vec<u8>)>,
    trouble: String,
    page: String,
    /// All in one, though a receiver runs: what lies over it is not to be had by itself.
    is_whole: bool,
    /// Login data may be in it.
    is_secret: bool,
}

struct Shared {
    over: AtomicBool,
    /// A receiver's picture is not certain any more: nothing comes after it.
    cut: AtomicBool,
    slowly: AtomicBool,
    /// A receiver's picture is on the panel.
    beside: AtomicBool,
    /// Somebody gets small pictures. Else only what lies over the receiver's video is made.
    wants_under: AtomicBool,
    /// Somebody has all of the last one.
    wanted: AtomicBool,
    /// A button on a page.
    pressed: AtomicBool,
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
    pub fn start(
        root: PathBuf,
        slowly: bool,
        beside: bool,
        bell: UnixStream,
    ) -> std::io::Result<Self> {
        Self::of(None, root, (slowly, beside), bell)
    }

    /// Only the receiver's picture, without all that lies over it, and only as long as `feed` is certain.
    pub fn feed(feed: Feed, root: PathBuf, bell: UnixStream) -> std::io::Result<Self> {
        Self::of(Some(feed), root, (false, true), bell)
    }

    fn of(
        feed: Option<Feed>,
        root: PathBuf,
        (slowly, beside): (bool, bool),
        bell: UnixStream,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            over: AtomicBool::new(false),
            cut: AtomicBool::new(false),
            slowly: AtomicBool::new(slowly),
            beside: AtomicBool::new(beside),
            wants_under: AtomicBool::new(true),
            wanted: AtomicBool::new(true),
            pressed: AtomicBool::new(false),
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
            before_over: Over::default(),
            turns: Turns::new(Instant::now()),
            keys: None,
            asked: None,
            #[cfg(any(target_os = "linux", target_os = "android"))]
            nice: 0,
            in_one: None,
            is_whole: false,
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

    pub fn beside(&self, beside: bool) {
        self.shared.beside.store(beside, Ordering::Relaxed);
    }

    /// Whether somebody gets small pictures, and not only what lies over the receiver's video.
    pub fn under(&self, is_wanted: bool) {
        self.shared.wants_under.store(is_wanted, Ordering::Relaxed);
    }

    /// A button on a page: a menu may open or move now.
    pub fn pressed(&self) {
        self.shared.pressed.store(true, Ordering::Relaxed);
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
    /// See [`Maker::apart`]. Without strips: the last one was all in one.
    before_over: Over,
    turns: Turns,
    /// The goggles' own buttons, beside a receiver.
    keys: Option<Keys>,
    /// When the display was asked last.
    asked: Option<Instant>,
    #[cfg(any(target_os = "linux", target_os = "android"))]
    nice: i32,
    /// It could not be told apart: until then.
    in_one: Option<Instant>,
    is_whole: bool,
    /// Login data may be in the last picture.
    is_secret: bool,
}

impl Maker {
    fn run(mut self) {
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
            let beside = self.shared.beside.load(Ordering::Relaxed);
            if beside {
                self.hear(begun);
            }
            self.step_back(beside && !self.turns.is_quick(begun));
            let is_apart =
                beside && self.feed.is_none() && self.in_one.is_none_or(|at| begun >= at);
            let made = if is_apart {
                self.apart()
            } else {
                self.picture()
            };
            match made {
                Ok(None) if is_apart => sleep(ASK_APART),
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
        let panel = opened(&mut self.panel, &self.root)?;
        // it is gone, and nothing was drawn since the last picture: who may not see that waits for this one
        let is_over = self.is_secret && !checks::is_secret(&self.root);
        // beside a receiver the display does not say it: Analog draws into the picture that is on the panel
        let is_beside = self.shared.beside.load(Ordering::Relaxed);
        if !is_beside && !panel.is_drawn() && !is_over {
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
        self.is_whole = true;
        // nothing lies over this one any more
        let over = std::mem::take(&mut self.before_over);
        let clear = Over {
            strips: vec![vec![]; over.strips.len()],
            ..over
        };
        let is_new = self.publish(Some(&now), Some(&clear));
        if !self.has_page(page) && is_new {
            self.ring();
        }
        self.before = now;
        Ok(Some(worked().saturating_sub(begun)))
    }

    /// Whether somebody has pressed a button, here or on the goggles.
    fn hear(&mut self, now: Instant) {
        let keys = self.keys.get_or_insert_with(|| Keys::open(&self.root));
        let is_on_page = self.shared.pressed.swap(false, Ordering::Relaxed);
        if keys.is_pressed() || is_on_page {
            self.turns.pressed(now);
        }
        // behind the question: that lets go of the ones that are gone
        keys.look_again(now);
    }

    /// The same everywhere for a page of the goggles alone; the least while a receiver runs and nobody presses.
    fn step_back(&mut self, is_calm: bool) {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            let nice = if is_calm { NICE_CALM } else { NICE };
            if nice == self.nice {
                return;
            }
            // `None`: this thread
            if let Err(e) = rustix::process::setpriority_process(None, nice) {
                eprintln!("the screen's right to the processor stays: {e}");
            }
            self.nice = nice;
        }
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let _ = is_calm;
    }

    /// Beside a receiver: what lies over its picture as soon as it was drawn, for that is where a press is seen, and the picture itself as
    /// often as the processor may be used for it, without asking whether it is new: see [`tg_panel::News`]. `None`, always: it looks itself when it may do what.
    fn apart(&mut self) -> std::io::Result<Option<Duration>> {
        let now = Instant::now();
        let is_calm = !self.turns.is_quick(now) && !self.shared.wants_under.load(Ordering::Relaxed);
        if is_calm && self.asked.is_some_and(|at| now - at < ASK_CALM) {
            return Ok(None);
        }
        self.asked = Some(now);
        let page = self.shown.page(ON_PANEL, now).map(str::to_string);
        let wants_under = self.shared.wants_under.load(Ordering::Relaxed);
        if !wants_under && !self.before.strips.is_empty() {
            // it would be an old one when somebody wants it again
            self.before = Picture::default();
            self.shared.frame().strips.clear();
        }
        let panel = opened(&mut self.panel, &self.root)?;
        let news = panel.news();
        // the first ones, and when login data is gone: both at once, for who has the last ones of another kind
        let is_first =
            self.before_over.strips.is_empty() || self.is_secret && !checks::is_secret(&self.root);
        let is_over = is_first || news.over && self.turns.is_over(now);
        let may_under = is_first || !is_over && self.turns.is_under(now);
        let begun = worked();
        let over = if is_over { Some(panel.over()?) } else { None };
        let under = if may_under && wants_under {
            Some(panel.under()?)
        } else {
            None
        };
        if matches!(over, Some(None)) || matches!(under, Some(None)) {
            self.in_one = Some(now + IN_ONE);
            return Ok(None);
        }
        let (over, under) = (over.flatten(), under.flatten());
        let mut is_new = false;
        if over.is_some() || under.is_some() {
            // after it was read, as in `picture`
            self.is_secret = checks::is_secret(&self.root);
            self.is_whole = false;
            is_new = self.publish(under.as_ref(), over.as_ref());
        }
        let worked = worked().saturating_sub(begun);
        if let Some(under) = under {
            self.before = under;
            self.turns.under_made(now, Instant::now(), worked);
        }
        // a page whose panels are still to come is not told
        let has_page = over.is_some() || !news.over;
        if let Some(over) = over {
            self.before_over = over;
            // the look once a second does not make a press wait
            if is_new || news.is_over_drawn {
                self.turns.over_made(now, Instant::now(), worked);
            }
        }
        if !(has_page && self.has_page(page)) && is_new {
            self.ring();
        }
        Ok(None)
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
    fn publish(&self, now: Option<&Picture>, over: Option<&Over>) -> bool {
        let new = now.map_or(vec![], |now| {
            let before = &self.before;
            let same = (before.w, before.h) == (now.w, now.h);
            let is_new = |i: &usize| !same || before.strips.get(*i) != Some(&now.strips[*i]);
            let file = |i: usize| {
                let rows = STRIP.min(now.h - i * STRIP);
                (i, self.jpeg.file(&now.strips[i], now.w, rows))
            };
            (0..now.strips.len()).filter(is_new).map(file).collect()
        });
        let new_over = over.map_or(vec![], |over| self.new_over(over));
        let mut frame = self.shared.frame();
        let turned = (frame.is_secret, frame.is_whole) != (self.is_secret, self.is_whole);
        (frame.is_secret, frame.is_whole) = (self.is_secret, self.is_whole);
        if new.is_empty() && new_over.is_empty() && frame.trouble.is_empty() {
            return turned;
        }
        frame.trouble.clear();
        frame.number += 1;
        let number = frame.number;
        if let Some(now) = now {
            frame.size = (now.w as u16, now.h as u16);
            frame.strips.resize_with(now.strips.len(), Default::default);
        }
        for (i, file) in new {
            frame.strips[i] = (number, file);
        }
        if let Some(over) = over.filter(|o| !o.strips.is_empty()) {
            frame.over_size = (over.w as u16, over.h as u16);
            frame.over.resize_with(over.strips.len(), Default::default);
        }
        for (i, file) in new_over {
            frame.over[i] = (number, file);
        }
        true
    }

    fn new_over(&self, over: &Over) -> Vec<(usize, Vec<u8>)> {
        let frame = self.shared.frame();
        let same = frame.over_size == (over.w as u16, over.h as u16);
        // the last whole one is gone when nothing lies over it any more: then what was sent says it
        let was_clear = |i: usize| frame.over.get(i).is_some_and(|(_, file)| file.is_empty());
        let is_same = |i: usize| match &over.strips[i][..] {
            [] => was_clear(i),
            strip => self.before_over.strips.get(i).is_some_and(|b| b == strip),
        };
        let new: Vec<_> = (0..over.strips.len())
            .filter(|i| !same || !is_same(*i))
            .collect();
        drop(frame);
        let file = |i: usize| match &over.strips[i][..] {
            [] => (i, vec![]),
            strip => (i, self.jpeg.file(strip, over.w, 2 * STRIP)),
        };
        new.into_iter().map(file).collect()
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

fn opened<'a>(
    panel: &'a mut Option<Panel>,
    root: &std::path::Path,
) -> std::io::Result<&'a mut Panel> {
    Ok(match panel {
        Some(panel) => panel,
        none => none.insert(Panel::open(root)?),
    })
}

/// Said to the page of a video.
const WHOLE: u8 = 0;
const ALONE: u8 = 1;
const WITH_OVER: u8 = 2;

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
    /// It may see login data. Who may not keeps the last picture before it.
    pub sees_all: bool,
    /// Which video it wants. `None`: the best there is.
    pub wants: Option<Which>,
    /// The one that it may have now.
    pub video: Option<Which>,
    /// So many pictures of each group, when all are too much for the Wi-Fi. `None`: all.
    pub fits: Option<usize>,
    /// Without the video it gets small pictures: they are of all that is on the panel.
    pub may_small: bool,
    /// Said to the page: the size of the video, and what it is.
    said: ([u16; 2], u8),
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

    /// It gets the receiver's video, but asked for all that is on the panel, and may see it: the rest is laid over it.
    pub fn has_over(&self) -> bool {
        let is_feed = self.is_film && self.video == Some(Which::Feed);
        is_feed && self.wants.is_none() && self.may_small && !self.is_player()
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
            (self.seen, self.has) = (0, 0);
        }
    }

    /// `head`: what is sent first.
    pub fn new(head: Vec<u8>, plays: bool) -> Self {
        Viewer {
            bytes: head,
            plays,
            said: (mp4::SIZE, WHOLE),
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
                let kind = match self.video {
                    Some(Which::Feed) if self.has_over() => WITH_OVER,
                    Some(Which::Feed) => ALONE,
                    _ => WHOLE,
                };
                let bytes = &mut self.bytes;
                if let Some(file) = &mut self.file {
                    self.seen = film.after(self.seen, self.fits, self.sees_all, |unit| {
                        file.add(bytes, unit.ms, unit.is_key, &unit.data, &unit.parts);
                    });
                    return;
                }
                let (said, has, told) = (&mut self.said, &mut self.has, &mut self.page);
                self.seen = film.after(self.seen, self.fits, self.sees_all, |unit| {
                    if unit.is_key && *said != (unit.size, kind) {
                        *said = (unit.size, kind);
                        // its page begins anew
                        *has = 0;
                        told.clear();
                        let size = unit.size.map(u16::to_le_bytes).concat();
                        put(bytes, b'S', &[&size, &[kind]]);
                    }
                    let head = [u8::from(unit.is_key)];
                    put(bytes, b'V', &[&head, &unit.ms.to_le_bytes(), &unit.data]);
                });
                if self.has_over() {
                    // once its page knows
                    if let Some(show) = show.filter(|_| self.seen > 0 && self.said.1 == WITH_OVER) {
                        self.lay(show);
                    }
                    return;
                }
                let page = page.unwrap_or("");
                if self.seen > 0 && page != self.page {
                    page.clone_into(&mut self.page);
                    put(&mut self.bytes, b'N', &[page.as_bytes()]);
                }
            }
            return;
        }
        if let Some(show) = show.filter(|_| self.is_small()) {
            self.lay(show);
        }
    }

    /// The small pictures, or only what lies over the video.
    fn lay(&mut self, show: &Show) {
        let frame = show.shared.frame();
        let before = self.bytes.len();
        if frame.is_secret && !self.sees_all {
            // the next one is made for it, too: only then it is known that this is over
            show.shared.wanted.store(true, Ordering::Relaxed);
            return;
        }
        if !self.is_film && frame.trouble != self.trouble {
            self.trouble.clone_from(&frame.trouble);
            put(&mut self.bytes, b'T', &[self.trouble.as_bytes()]);
        }
        let (w, h) = frame.size;
        let under = if self.is_film { &[] } else { &frame.strips[..] };
        let all = [
            (b'P', (w, h), under),
            (b'O', frame.over_size, &frame.over[..]),
        ];
        for (kind, (w, h), strips) in all {
            let new = strips.iter().enumerate();
            for (i, (_, file)) in new.filter(|(_, strip)| strip.0 > self.has) {
                let place = [w, h, (i * STRIP) as u16].map(u16::to_le_bytes);
                put(&mut self.bytes, kind, &[&place.concat(), file]);
            }
        }
        self.has = frame.number;
        // buttons that are not shown over the video are not pressed there
        let is_shown = !(self.is_film && frame.is_whole);
        let page = if is_shown { &frame.page[..] } else { "" };
        if page != self.page {
            page.clone_into(&mut self.page);
            put(&mut self.bytes, b'N', &[self.page.as_bytes()]);
        }
        if self.bytes.len() == before {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// What each layer takes of a core in a minute in which something moves all the time. `presses`: somebody holds a button down.
    fn part(under: Option<u64>, over: u64, presses: bool) -> f32 {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let (mut turns, mut now, mut all) = (Turns::new(start), start, Duration::ZERO);
        while now < start + Duration::from_secs(60) {
            if presses {
                turns.pressed(now);
            }
            let begun = now;
            if turns.is_over(now) {
                now += ms(over);
                all += ms(over);
                turns.over_made(begun, now, ms(over));
            } else if let Some(under) = under.filter(|_| turns.is_under(now)) {
                now += ms(under);
                all += ms(under);
                turns.under_made(begun, now, ms(under));
            }
            now += ASK_APART;
        }
        all.as_secs_f32() / 60.0
    }

    #[test]
    fn both_parts_together_take_a_fifth_of_a_core() {
        for (under, over) in [(24, 70), (24, 30), (60, 60), (5, 5)] {
            let part = part(Some(under), over, true);
            assert!(part <= 0.205, "{under}, {over}: {part}");
        }
    }

    /// A receiver's own numbers change all the time: without a press that is not worth more of the processor.
    #[test]
    fn over_the_video_it_takes_a_25th_of_a_core_until_somebody_presses() {
        for over in [70, 30, 5] {
            let (calm, pressed) = (part(None, over, false), part(None, over, true));
            assert!(calm <= 0.042, "{over}: {calm}");
            assert!(pressed > calm * 1.9, "{over}: {pressed}, {calm}");
        }
    }

    #[test]
    fn after_a_press_the_next_change_is_read_at_once_and_quickly_for_a_while() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let mut turns = Turns::new(start);
        turns.over_made(start, start + ms(70), ms(70));
        assert!(!turns.is_over(start + ms(1500)));
        turns.pressed(start + ms(100));
        assert!(turns.is_over(start + ms(100)));
        // the next press does not take the rest away, or a held button would take the whole core
        turns.over_made(start + ms(100), start + ms(130), ms(20));
        turns.pressed(start + ms(140));
        assert!(!turns.is_over(start + ms(300)) && turns.is_over(start + ms(310)));
        assert!(turns.is_quick(start + ms(2100)) && !turns.is_quick(start + ms(2200)));
        turns.over_made(start + ms(2200), start + ms(2220), ms(20));
        assert!(!turns.is_over(start + ms(2690)) && turns.is_over(start + ms(2700)));
    }
}
