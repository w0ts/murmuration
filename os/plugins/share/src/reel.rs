//! What came of a picture since the last key picture: once, however many watch. The whole view is DJI's finished video (H.264, 1920x1080,
//! about 48 a second), and nothing is made for them. The feed comes from its own program, see [`crate::source`].

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tg_sys::mdc::{Buffer, Channel, Kind, Media, Receive, What};

pub const CHANNEL: Channel = Channel {
    name: c"zv900_app_liveview_chn",
    id: 1,
    kind: Kind::Encoded,
};
/// A key picture comes every 30.
const UNITS_MAX: usize = 120;
pub const BYTES_MAX: usize = 4 << 20;
/// The parameters of a key picture, and how far behind it they lie.
pub const EXTRA_MAX: u32 = 256;
/// So much is copied for one viewer at a time, or one picture: with a slow one little waits.
const MUCH: usize = 256 * 1024;
const SPS: u8 = 7;
const GIVES_BACK: Duration = Duration::from_secs(1);

/// One picture, its parameters in front.
struct Unit {
    data: Vec<u8>,
    extra: u16,
    /// Login data may be in it, or in one that it needs.
    is_secret: bool,
}

#[derive(Default)]
struct Reel {
    /// The number of the first one. The first of all is 1.
    first: u64,
    units: Vec<Unit>,
    /// Those before. Only [`Got::look`] frees them, for its thread ends with the source. DJI's threads bring the pictures and never end, and
    /// the C library keeps up to 16 freed pieces of each size for each thread: megabytes that nobody else can use.
    old: Vec<Unit>,
    old_bytes: usize,
    bytes: usize,
    /// Up to this one it was looked whether there is login data in them. The others wait.
    seen: u64,
    /// So many came, also those that were of no use.
    came: u64,
    /// Since when these bytes came, and how many came in the second before.
    counted: Option<(Instant, usize)>,
    rate: usize,
    /// Why it ended.
    trouble: Option<String>,
    over: bool,
}

struct Got {
    /// Gets a byte for each picture that may go out; it does not block.
    bell: UnixStream,
    reel: Mutex<Reel>,
    /// For each picture that came.
    came: Condvar,
    /// It ended by itself.
    ended: Sender<()>,
}

/// It reads until this is dropped.
pub struct Source {
    got: Arc<Got>,
    end: Sender<()>,
    /// Closed once the service is given back.
    gone: Receiver<()>,
}

impl Source {
    /// DJI's service is asked in a thread of its own: it may take its time. `is_secret`: whether login data is on the screen. It is asked
    /// for each picture after it came, in one more thread, so that a slow answer holds up nothing but the pictures it is about. Home says
    /// so before it draws such a page, and for a while after it.
    pub fn start(
        media: Arc<dyn Media>,
        bell: UnixStream,
        is_secret: impl Fn() -> bool + Send + 'static,
    ) -> std::io::Result<Self> {
        let (end, ended) = mpsc::channel::<()>();
        let got = Arc::new(Got {
            ended: end.clone(),
            bell,
            reel: Mutex::default(),
            came: Condvar::new(),
        });
        let looks = got.clone();
        std::thread::Builder::new().spawn(move || looks.look(is_secret))?;
        let to = got.clone();
        let (is_there, gone) = mpsc::channel::<()>();
        std::thread::Builder::new().spawn(move || {
            let _is_there = is_there;
            let service = media.connect(to.clone()).and_then(|mut service| {
                service.receive(&CHANNEL)?;
                Ok(service)
            });
            let why = match service {
                Ok(service) => {
                    // it is dropped, or has ended
                    let _ = ended.recv();
                    service.why().unwrap_or("DJI video service stopped".into())
                }
                Err(why) => why,
            };
            to.reel().trouble = Some(why);
            to.ring();
        })?;
        Ok(Source { got, end, gone })
    }

    /// Why it ended by itself.
    pub fn trouble(&self) -> Option<String> {
        self.got.reel().trouble.clone()
    }

    /// Before this process ends: gives the service back, and waits until that is done, but not for ever.
    pub fn close(self) {
        // an error: it has ended already
        let _ = self.end.send(());
        if let Err(mpsc::RecvTimeoutError::Timeout) = self.gone.recv_timeout(GIVES_BACK) {
            eprintln!("the video service is not given back in time");
        }
    }

    /// Bytes a second.
    pub fn rate(&self) -> usize {
        self.got.reel().rate
    }

    /// What came behind the picture `has`, one after the other, until about [`MUCH`] of it is on its way: how long its parameters are,
    /// its data, and whether login data may be in it. Who is too far behind goes on at the last key picture. `sees_all`: who does not
    /// keeps what it had, and goes on at the first key picture that has none. Returns the last one's number.
    pub fn after(&self, has: u64, sees_all: bool, mut put: impl FnMut(u16, &[u8], bool)) -> u64 {
        let reel = self.got.reel();
        let next = (has + 1).max(reel.first);
        let skip = usize::try_from(next - reel.first).unwrap_or(usize::MAX);
        let (mut last, mut bytes) = (has, 0);
        for (number, unit) in (reel.first..).zip(&reel.units).skip(skip) {
            if bytes >= MUCH || number > reel.seen || unit.is_secret && !sees_all {
                break;
            }
            bytes += unit.data.len();
            put(unit.extra, &unit.data, unit.is_secret);
            last = number;
        }
        last
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        self.got.reel().over = true;
        self.got.came.notify_all();
        // an error: it has ended already
        let _ = self.end.send(());
    }
}

impl Got {
    fn reel(&self) -> MutexGuard<'_, Reel> {
        self.reel.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// No picture goes out before it was looked whether login data may be in it.
    fn look(&self, is_secret: impl Fn() -> bool) {
        let (mut was_secret, mut looked) = (false, 0);
        loop {
            let waits = |reel: &mut Reel| !reel.over && reel.came == looked;
            let reel = self.came.wait_while(self.reel(), waits);
            let mut reel = reel.unwrap_or_else(PoisonError::into_inner);
            let old = reel.take_old();
            if reel.over {
                return;
            }
            let newest = reel.newest();
            looked = reel.came;
            drop(reel);
            drop(old);
            let is_secret = is_secret();
            let mut reel = self.reel();
            // gone now, it may still have been there when these were made
            reel.looked(newest, is_secret || was_secret);
            was_secret = is_secret;
            drop(reel);
            self.ring();
        }
    }

    /// When it is full, it rings already.
    fn ring(&self) {
        let _ = (&self.bell).write(&[1]);
    }
}

impl Reel {
    /// `None`: one is lost, and those that need it are of no use.
    fn add(&mut self, unit: Option<Unit>) {
        if self.over {
            return;
        }
        self.came += 1;
        let is_full = self.units.len() == UNITS_MAX || self.bytes > BYTES_MAX;
        let is_key = unit.as_ref().is_some_and(|unit| unit.extra > 0);
        if is_key || is_full || unit.is_none() {
            self.start_over();
        }
        let Some(unit) = unit else {
            return;
        };
        if !is_key && self.units.is_empty() {
            return self.put_away(vec![unit]);
        }
        self.count(Instant::now(), unit.data.len());
        self.bytes += unit.data.len();
        self.units.push(unit);
    }

    fn count(&mut self, now: Instant, bytes: usize) {
        let (since, before) = self.counted.unwrap_or((now, 0));
        let (long, all) = ((now - since).as_secs_f64(), before + bytes);
        self.counted = Some((since, all));
        if long >= 1.0 {
            self.rate = (all as f64 / long) as usize;
            self.counted = Some((now, 0));
        }
    }

    /// The number of the last one that came.
    fn newest(&self) -> u64 {
        self.first.max(1) + self.units.len() as u64 - 1
    }

    /// Up to this one. With one, all that need it are secret, too.
    fn looked(&mut self, newest: u64, is_secret: bool) {
        let (first, seen) = (self.first, self.seen);
        let mut before = false;
        for (number, unit) in (first..=newest).zip(&mut self.units) {
            if number > seen {
                unit.is_secret = is_secret || before;
            }
            before = unit.is_secret;
        }
        self.seen = newest;
    }

    fn start_over(&mut self) {
        self.first = self.newest() + 1;
        let units = std::mem::take(&mut self.units);
        self.put_away(units);
        self.bytes = 0;
    }

    fn put_away(&mut self, mut units: Vec<Unit>) {
        let bytes: usize = units.iter().map(|unit| unit.data.len()).sum();
        // the look hangs
        if self.old.len() >= UNITS_MAX || self.old_bytes + bytes > BYTES_MAX {
            self.old.clear();
            self.old_bytes = 0;
        }
        self.old.append(&mut units);
        self.old_bytes += bytes;
    }

    /// At the end all of them.
    fn take_old(&mut self) -> Vec<Unit> {
        if self.over {
            self.start_over();
        }
        self.old_bytes = 0;
        std::mem::take(&mut self.old)
    }
}

impl Receive for Got {
    fn came(&self, buffer: &dyn Buffer) {
        let unit = copy(buffer);
        self.reel().add(unit);
        self.came.notify_all();
    }

    fn died(&self) {
        // an error: it was dropped
        let _ = self.ended.send(());
    }
}

/// `None`: it is lost.
fn copy(buffer: &dyn Buffer) -> Option<Unit> {
    let What::Encoded {
        len,
        extra_at,
        extra_len,
    } = buffer.what()
    else {
        return None;
    };
    if len == 0 || len as usize > BYTES_MAX {
        return None;
    }
    let gap = extra_at.checked_sub(len);
    let near = extra_len <= EXTRA_MAX && gap.is_some_and(|gap| gap <= EXTRA_MAX);
    let extra = if near { extra_len as usize } else { 0 };
    let mut data = vec![0; extra + len as usize];
    let mut whole = false;
    buffer.open(&mut |memory| {
        let (front, rest) = data.split_at_mut(extra);
        whole = memory.read(extra_at as usize, front) && memory.read(0, rest);
    });
    let is_key = extra > 4 && data[4] & 31 == SPS;
    let extra = if is_key { extra as u16 } else { 0 };
    whole.then_some(Unit {
        data,
        extra,
        is_secret: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Studio, KEY};

    fn source(studio: &Arc<Studio>) -> (Source, UnixStream) {
        let (bell, rung) = UnixStream::pair().unwrap();
        bell.set_nonblocking(true).unwrap();
        let source = Source::start(studio.clone(), bell, || false).unwrap();
        (source, rung)
    }
    fn after(source: &Source, has: u64) -> (u64, Vec<Vec<u8>>) {
        crate::testing::until("looked at", || {
            let reel = source.got.reel();
            reel.newest() <= reel.seen
        });
        let mut all = vec![];
        let last = source.after(has, true, |extra, data, _| {
            all.push(data[usize::from(extra)..].to_vec())
        });
        (last, all)
    }

    #[test]
    fn it_begins_with_a_key_picture_and_each_comes_once() {
        let studio = Arc::new(Studio::default());
        let (source, _rung) = source(&studio);
        studio.next(b"early");
        assert_eq!(after(&source, 0).1, Vec::<Vec<u8>>::new());
        studio.key(b"one");
        studio.next(b"two");
        let (has, all) = after(&source, 0);
        assert_eq!(all, [b"one", b"two"]);
        source.after(0, true, |extra, data, _| {
            assert!(extra == 0 || data.starts_with(KEY))
        });
        assert_eq!(after(&source, has), (has, vec![]));
        studio.next(b"six");
        assert_eq!(after(&source, has), (has + 1, vec![b"six".to_vec()]));
        studio.key(b"new");
        assert_eq!(
            after(&source, has),
            (has + 2, vec![b"new".to_vec()]),
            "behind"
        );
    }

    #[test]
    fn after_a_lost_one_too_many_or_what_is_forgotten_a_key_picture_comes_first() {
        let studio = Arc::new(Studio::default());
        let (source, _rung) = source(&studio);
        let nothing = Vec::<Vec<u8>>::new();
        studio.key(b"one");
        studio.next(b"");
        studio.next(b"useless");
        assert_eq!(after(&source, 0).1, nothing);
        studio.key(b"two");
        for _ in 0..UNITS_MAX {
            studio.next(b"more");
        }
        assert_eq!(after(&source, 0).1, nothing);
    }

    #[test]
    fn each_waits_until_it_was_looked_at() {
        let studio = Arc::new(Studio::default());
        let (bell, mut rung) = UnixStream::pair().unwrap();
        let (say, says) = mpsc::channel();
        let look = move || says.recv().unwrap_or(true);
        let source = Source::start(studio.clone(), bell, look).unwrap();
        // for who sees all, with a mark at what is not for the others, and then for these
        let has = |all: &[(&[u8], bool)], others: &[&[u8]]| {
            let (mut mine, mut theirs) = (vec![], vec![]);
            source.after(0, true, |extra, data, is_secret| {
                mine.push((data[usize::from(extra)..].to_vec(), is_secret))
            });
            source.after(0, false, |extra, data, _| {
                theirs.push(data[usize::from(extra)..].to_vec())
            });
            let mine: Vec<_> = mine.iter().map(|(data, is)| (&data[..], *is)).collect();
            assert_eq!(
                (&mine[..], &theirs[..]),
                (
                    all,
                    &others.iter().map(|o| o.to_vec()).collect::<Vec<_>>()[..]
                )
            );
        };
        let mut rings = || std::io::Read::read_exact(&mut rung, &mut [0]).unwrap();
        studio.key(b"one");
        std::thread::sleep(std::time::Duration::from_millis(50));
        has(&[], &[]);
        // this one came after the look had begun
        studio.next(b"two");
        say.send(false).unwrap();
        rings();
        has(&[(b"one", false)], &[b"one"]);
        say.send(true).unwrap();
        rings();
        has(&[(b"one", false), (b"two", true)], &[b"one"]);
        // it was gone when it was looked again, but not surely when this one was made
        studio.key(b"six");
        say.send(false).unwrap();
        rings();
        has(&[(b"six", true)], &[]);
        // it needs that one
        studio.next(b"ten");
        say.send(false).unwrap();
        rings();
        has(&[(b"six", true), (b"ten", true)], &[]);
        studio.key(b"new");
        say.send(false).unwrap();
        rings();
        has(&[(b"new", false)], &[b"new"]);
    }

    #[test]
    fn dropped_it_reads_no_more() {
        let studio = Arc::new(Studio::default());
        let (source, _rung) = source(&studio);
        studio.key(b"one");
        studio.end();
        crate::testing::until("said", || source.trouble().is_some());
        drop(source);
        crate::testing::until("over", || !studio.is_read());
    }

    #[test]
    fn who_brings_the_pictures_frees_none() {
        let studio = Arc::new(Studio::default());
        let (bell, mut rung) = UnixStream::pair().unwrap();
        let (say, says) = mpsc::channel();
        let look = move || says.recv().unwrap_or(false);
        let source = Source::start(studio.clone(), bell, look).unwrap();
        let old = || source.got.reel().old.len();
        studio.key(b"one");
        std::thread::sleep(Duration::from_millis(50));
        // the look goes on
        studio.next(b"two");
        studio.key(b"six");
        assert_eq!(old(), 2);
        say.send(false).unwrap();
        std::io::Read::read_exact(&mut rung, &mut [0]).unwrap();
        crate::testing::until("freed", || old() == 0);
        // it hangs: they do not become more and more
        for _ in 0..UNITS_MAX * 5 {
            studio.key(b"new");
        }
        assert!(old() <= UNITS_MAX * 2);
        drop(say);
    }

    #[test]
    fn nor_does_it_free_what_is_of_no_use_and_what_waits_stays_small() {
        let studio = Arc::new(Studio::default());
        let (bell, _rung) = UnixStream::pair().unwrap();
        let (say, says) = mpsc::channel();
        let look = move || says.recv().unwrap_or(false);
        let source = Source::start(studio.clone(), bell, look).unwrap();
        studio.next(b"early");
        std::thread::sleep(Duration::from_millis(50));
        // the look goes on. Before the first key picture, and after a lost one
        studio.next(b"early");
        studio.key(b"one");
        studio.next(b"");
        studio.next(b"useless");
        assert_eq!(source.got.reel().old.len(), 3);
        // it hangs, and they are large
        let large = vec![7; 400 << 10];
        for _ in 0..40 {
            studio.key(&large);
            let bytes: usize = source.got.reel().old.iter().map(|u| u.data.len()).sum();
            assert!(bytes <= BYTES_MAX, "{bytes}");
        }
        drop(say);
    }

    #[test]
    fn after_the_last_viewer_nothing_is_left() {
        let studio = Arc::new(Studio::default());
        let (source, _rung) = source(&studio);
        for data in [b"one", b"two"] {
            studio.key(data);
            studio.next(b"more");
        }
        let got = source.got.clone();
        let left = || {
            let reel = got.reel();
            reel.units.len() + reel.old.len()
        };
        let late = got.reel().units.pop();
        assert!(late.is_some() && left() > 0);
        drop(source);
        crate::testing::until("freed", || left() == 0);
        // one that was on its way
        got.reel().add(late);
        assert_eq!(left(), 0);
    }
}
