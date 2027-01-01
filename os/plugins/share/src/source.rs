//! The feed's program (not in this source) made up: a test hands pictures over here, and hears whether somebody watches. Nothing here ever waits for the other side. A line there, a line back, then the pictures as in [`crate::client`]; more
//! lines may follow (`rate 15`, `key`).

use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use rustix::event::{poll, PollFd, PollFlags};

use crate::client::{END, FEED_SOCKET, PICTURE, PICTURE_MAX, ROOM_SOCKET};
use crate::seat::{later, put};
use crate::serve::open;

/// Its name among the plugins, and of its folder.
pub use crate::client::FEED as ID;
pub const PARAMETERS_MAX: usize = 256;
/// So much waits for the sharing service at most, or one picture.
const WAITING_MAX: usize = 128 << 10;
const LINE_MAX: usize = 128;
/// Pictures a second, unless less is asked for.
pub const RATE: u32 = 30;

#[derive(Default)]
struct State {
    is_watched: bool,
    /// So often it was asked to be ready.
    ahead: u32,
    rate: u32,
    key: bool,
    /// One was left out: the next ones are of no use until a key picture.
    needs_key: bool,
    waiting: Vec<u8>,
    /// Why there are no pictures now, for the user.
    closed: Option<String>,
    over: bool,
}

struct Shared {
    state: Mutex<State>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// It listens until this is dropped.
pub struct Source {
    shared: Arc<Shared>,
    bell: UnixStream,
    thread: Option<JoinHandle<()>>,
}

impl Source {
    /// `folder`: the plugin's own.
    pub fn listen(folder: &Path) -> io::Result<Self> {
        Self::listen_at(&folder.join(FEED_SOCKET))
    }

    /// The whole view while the front cameras are open.
    pub fn listen_room(folder: &Path) -> io::Result<Self> {
        Self::listen_at(&folder.join(ROOM_SOCKET))
    }

    fn listen_at(socket: &Path) -> io::Result<Self> {
        let listener = open(socket)?;
        let (bell, rung) = UnixStream::pair()?;
        bell.set_nonblocking(true)?;
        rung.set_nonblocking(true)?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                rate: RATE,
                ..State::default()
            }),
        });
        let talk = Talk {
            shared: shared.clone(),
            listener,
            rung,
            client: None,
        };
        let thread = std::thread::Builder::new().spawn(move || {
            if let Err(e) = talk.run() {
                eprintln!("no pictures for the sharing service any more: {e}");
            }
        })?;
        Ok(Source {
            shared,
            bell,
            thread: Some(thread),
        })
    }

    /// While it is not, nothing needs to be made.
    pub fn is_watched(&self) -> bool {
        self.shared.state().is_watched
    }

    /// How often it was asked to be ready before somebody watches.
    pub fn ahead(&self) -> u32 {
        self.shared.state().ahead
    }

    /// Pictures a second, at most.
    pub fn rate(&self) -> u32 {
        self.shared.state().rate
    }

    /// Somebody new waits for a key picture, or one was lost. True once for each time.
    pub fn wants_key(&self) -> bool {
        std::mem::take(&mut self.shared.state().key)
    }

    /// As soon as it is encoded. `parameters`: of a key picture (SPS and PPS), else empty. All with start codes.
    pub fn picture(&self, parameters: &[u8], data: &[u8]) {
        let is_key = !parameters.is_empty();
        let mut state = self.shared.state();
        if !state.is_watched {
            return;
        }
        let long = parameters.len() + data.len();
        let is_good = parameters.len() <= PARAMETERS_MAX && long <= PICTURE_MAX && !data.is_empty();
        let is_full = !state.waiting.is_empty() && state.waiting.len() + long > WAITING_MAX;
        if !is_good || is_full {
            // the next key picture may be far away
            (state.needs_key, state.key) = (true, true);
            return;
        }
        if state.needs_key && !is_key {
            return;
        }
        state.needs_key = false;
        let extra = (parameters.len() as u16).to_le_bytes();
        put(&mut state.waiting, PICTURE, &[&extra, parameters, data]);
        drop(state);
        self.ring();
    }

    /// There are no more, and why, for the user (up to 60 letters). Until [`Source::ready`] nobody gets any.
    pub fn end(&self, why: &str) {
        self.shared.state().closed = Some(why.replace(['\n', '\t'], " "));
        self.ring();
    }

    pub fn ready(&self) {
        self.shared.state().closed = None;
    }

    /// When it is full, it rings already.
    fn ring(&self) {
        let _ = (&self.bell).write(&[1]);
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        self.shared.state().over = true;
        self.ring();
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("the thread for the sharing service crashed");
        }
    }
}

struct Client {
    stream: UnixStream,
    line: Vec<u8>,
    bytes: Vec<u8>,
    sent: usize,
    has_asked: bool,
    leaves: bool,
}

struct Talk {
    shared: Arc<Shared>,
    listener: UnixListener,
    rung: UnixStream,
    client: Option<Client>,
}

impl Talk {
    fn run(mut self) -> io::Result<()> {
        loop {
            let (is_new, has_news) = self.wait()?;
            while matches!(self.rung.read(&mut [0; 64]), Ok(1..)) {}
            if self.shared.state().over {
                return Ok(());
            }
            if is_new {
                self.greet();
            }
            let Some(mut client) = self.client.take() else {
                continue;
            };
            let stays = (!has_news || client.hear(&self.shared)) && client.tell(&self.shared);
            if stays {
                self.client = Some(client);
            } else {
                self.nobody();
            }
        }
    }

    /// Nobody watches: what is not sent yet is of no use.
    fn nobody(&self) {
        let mut state = self.shared.state();
        (state.is_watched, state.rate) = (false, RATE);
        state.waiting.clear();
    }

    fn wait(&self) -> io::Result<(bool, bool)> {
        let mut all = vec![
            PollFd::new(&self.rung, PollFlags::IN),
            PollFd::new(&self.listener, PollFlags::IN),
        ];
        if let Some(client) = &self.client {
            let wants = if client.sent < client.bytes.len() {
                PollFlags::IN | PollFlags::OUT
            } else {
                PollFlags::IN
            };
            all.push(PollFd::new(&client.stream, wants));
        }
        match poll(&mut all, None) {
            Err(rustix::io::Errno::INTR) => return Ok((false, false)),
            done => done?,
        };
        let is = |i: usize| all.get(i).is_some_and(|fd| !fd.revents().is_empty());
        Ok((is(1), is(2)))
    }

    fn greet(&mut self) {
        let Ok((mut stream, _)) = self.listener.accept() else {
            return;
        };
        if stream.set_nonblocking(true).is_err() {
            return;
        }
        if self.client.is_some() {
            // it may be gone already
            let _ = stream.write(b"no In use\n");
            return;
        }
        self.client = Some(Client {
            stream,
            line: vec![],
            bytes: vec![],
            sent: 0,
            has_asked: false,
            leaves: false,
        });
    }
}

impl Client {
    /// False: it is gone.
    fn hear(&mut self, shared: &Shared) -> bool {
        let mut some = [0; LINE_MAX];
        loop {
            match later(self.stream.read(&mut some)) {
                Ok(Some(0)) | Err(_) => return false,
                Ok(None) => return true,
                Ok(Some(n)) => self.line.extend_from_slice(&some[..n]),
            }
            while let Some(end) = self.line.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.line.drain(..=end).collect();
                self.answer(&String::from_utf8_lossy(&line[..end]), shared);
            }
            if self.line.len() > LINE_MAX {
                return false;
            }
        }
    }

    fn answer(&mut self, line: &str, shared: &Shared) {
        let mut state = shared.state();
        if self.has_asked {
            match line.strip_prefix("rate ").map(str::parse) {
                Some(Ok(rate @ 1..=RATE)) => state.rate = rate,
                None if line == "key" => state.key = true,
                // of a newer one
                _ => {}
            }
            return;
        }
        let said = match &state.closed {
            _ if !["view", "open"].contains(&line) => "no\n".into(),
            Some(why) => format!("no {why}\n"),
            None if line == "open" => {
                state.ahead += 1;
                "yes\n".into()
            }
            None => {
                self.has_asked = true;
                state.waiting.clear();
                (state.is_watched, state.needs_key, state.key) = (true, true, true);
                "yes\n".into()
            }
        };
        self.leaves = !self.has_asked;
        self.bytes.extend(said.as_bytes());
    }

    /// Sends what it takes. False: it is gone, or has all that it gets.
    fn tell(&mut self, shared: &Shared) -> bool {
        loop {
            while self.sent < self.bytes.len() {
                match later(self.stream.write(&self.bytes[self.sent..])) {
                    Ok(Some(n)) => self.sent += n,
                    Ok(None) => return true,
                    Err(_) => return false,
                }
            }
            (self.bytes, self.sent) = (vec![], 0);
            if self.leaves {
                return false;
            }
            let mut state = shared.state();
            self.bytes = std::mem::take(&mut state.waiting);
            if let Some(why) = state.closed.as_ref().filter(|_| self.has_asked) {
                put(&mut self.bytes, END, &[why.as_bytes()]);
                (self.leaves, state.is_watched) = (true, false);
            }
            if self.bytes.is_empty() {
                return true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use tg_sys::mdc::{Buffer, Media, Receive, What};

    use super::*;
    use crate::client::{Feed, NOT_THERE};
    use crate::reel::CHANNEL;
    use crate::testing::{until, Goggles, KEY};

    #[derive(Default)]
    struct Seen {
        all: Mutex<Vec<(Vec<u8>, u32)>>,
        died: AtomicU32,
    }

    impl Seen {
        fn has(&self, wanted: &[&[u8]]) {
            until("all pictures", || {
                let all = self.all.lock().unwrap();
                all.iter()
                    .map(|(data, _)| &data[..])
                    .eq(wanted.iter().copied())
            });
        }
    }

    impl Receive for Seen {
        fn came(&self, buffer: &dyn Buffer) {
            let What::Encoded { len, extra_len, .. } = buffer.what() else {
                panic!("no video");
            };
            let mut data = vec![0; len as usize];
            buffer.open(&mut |memory| assert!(memory.read(0, &mut data)));
            self.all.lock().unwrap().push((data, extra_len));
        }
        fn died(&self) {
            self.died.fetch_add(1, Ordering::Relaxed);
        }
    }

    struct Bench {
        source: Option<Source>,
        feed: Feed,
        _g: Goggles,
    }

    fn bench(name: &str) -> Bench {
        let g = Goggles::new(name);
        g.write("run/feed/x", "");
        g.write("run/share/x", "");
        Bench {
            source: Some(Source::listen(&g.root().join("run/feed")).unwrap()),
            feed: Feed::beside(&g.root().join("run/share")),
            _g: g,
        }
    }

    #[test]
    fn pictures_only_while_somebody_watches_and_a_key_picture_first() {
        let b = bench("source");
        let source = b.source.as_ref().unwrap();
        source.picture(KEY, b"nobody");
        assert!(!source.is_watched() && !source.wants_key());
        let seen = Arc::new(Seen::default());
        let mut service = b.feed.connect(seen.clone()).unwrap();
        service.receive(&CHANNEL).unwrap();
        assert!(source.is_watched() && source.wants_key() && !source.wants_key());
        source.picture(b"", b"useless");
        source.picture(KEY, b"one");
        source.picture(b"", b"two");
        seen.has(&[b"one", b"two"]);
        assert_eq!(seen.all.lock().unwrap()[0].1, KEY.len() as u32);
        assert_eq!(source.rate(), RATE);
        b.feed.say("rate 15");
        b.feed.say("something new");
        b.feed.say("key");
        until("heard", || source.wants_key());
        assert_eq!(source.rate(), 15);
        let second = Arc::new(Seen::default());
        let why = b.feed.connect(second).unwrap().receive(&CHANNEL);
        assert_eq!(why, Err("In use".into()));
        drop(service);
        until("nobody watches", || !source.is_watched());
        assert_eq!(source.rate(), RATE);
    }

    #[test]
    fn it_says_why_it_ends_and_may_begin_again() {
        let mut b = bench("ends");
        let source = b.source.as_ref().unwrap();
        let seen = Arc::new(Seen::default());
        let mut service = b.feed.connect(seen.clone()).unwrap();
        service.receive(&CHANNEL).unwrap();
        source.picture(KEY, b"last");
        source.end("Receiver\nstopped");
        until("over", || seen.died.load(Ordering::Relaxed) == 1);
        seen.has(&[b"last"]);
        assert_eq!(service.why().as_deref(), Some("Receiver stopped"));
        assert!(!source.is_watched());
        assert_eq!(service.receive(&CHANNEL), Err("Receiver stopped".into()));
        source.ready();
        service.receive(&CHANNEL).unwrap();
        // killed
        b.source = None;
        until("over", || seen.died.load(Ordering::Relaxed) == 2);
        assert_eq!(service.why().as_deref(), Some(NOT_THERE));
        assert_eq!(service.receive(&CHANNEL), Err(NOT_THERE.into()));
    }

    #[test]
    fn who_takes_nothing_costs_pictures_and_no_time() {
        let b = bench("full");
        let source = b.source.as_ref().unwrap();
        let mut stuck =
            UnixStream::connect(b._g.root().join("run/feed").join(FEED_SOCKET)).unwrap();
        stuck.write_all(b"view\n").unwrap();
        until("asked", || source.is_watched());
        source.wants_key();
        let begun = std::time::Instant::now();
        for _ in 0..200 {
            source.picture(KEY, &[1; 60_000]);
        }
        assert!(begun.elapsed().as_millis() < 500, "{:?}", begun.elapsed());
        assert!(source.shared.state().waiting.len() <= WAITING_MAX);
        assert!(source.wants_key(), "one was left out");
        source.picture(b"", b"useless");
        source.picture(KEY, &vec![1; PICTURE_MAX]);
        // the last one that comes is whole
        stuck
            .set_read_timeout(Some(std::time::Duration::from_millis(300)))
            .unwrap();
        let mut all = vec![];
        let _ = stuck.read_to_end(&mut all);
        let mut rest = &all[4..];
        while !rest.is_empty() {
            let long = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
            assert_eq!(long, 1 + 2 + KEY.len() + 60_000);
            rest = &rest[4 + long..];
        }
    }

    /// One is about to go when the next one begins: it is let in, and hears what is said.
    #[test]
    fn the_next_one_waits_for_the_one_before_and_keeps_its_line() {
        let g = Goggles::new("next");
        std::fs::create_dir_all(g.root().join("run/feed")).unwrap();
        let source = Source::listen(&g.root().join("run/feed")).unwrap();
        let feed = Feed::beside(&g.root().join("run/share"));
        let mut one = feed.connect(Arc::new(Seen::default())).unwrap();
        one.receive(&CHANNEL).unwrap();
        until("watched", || source.is_watched());
        let next = feed.clone();
        let (end, ends) = std::sync::mpsc::channel::<()>();
        let begins = std::thread::spawn(move || {
            let mut two = next.connect(Arc::new(Seen::default())).unwrap();
            two.receive(&CHANNEL).unwrap();
            let _ = ends.recv();
        });
        std::thread::sleep(std::time::Duration::from_millis(100));
        drop(one);
        until("told", || {
            feed.say("rate 15");
            source.rate() == 15
        });
        drop(end);
        begins.join().unwrap();
    }
}
