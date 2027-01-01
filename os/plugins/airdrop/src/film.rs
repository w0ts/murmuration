//! The goggles' picture as DJI's finished video (H.264, 1920x1080, 48 a second), for browsers that can play it: nothing is made
//! for them. While the front cameras are open it is 960x536, by our encoder (not in this source). Or the receiver's picture alone, from
//! its own encoder. While there is none [`crate::watch`] makes the pictures.

use std::collections::VecDeque;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tg_sys::mdc::{Buffer, Channel, Kind, Media, Receive, What};

use crate::mp4;
use crate::rates::Group;

const CHANNEL: Channel = Channel {
    name: c"zv900_app_liveview_chn",
    id: 1,
    kind: Kind::Encoded,
};
/// Without a new picture for so long there is no video.
const FRESH: Duration = Duration::from_millis(500);
/// A key picture comes every 30.
const UNITS_MAX: usize = 120;
const BYTES_MAX: usize = 4 << 20;
/// The parameters of a key picture, and how far behind it they lie.
const EXTRA_MAX: u32 = 256;
/// So much is copied for one browser at a time, or one picture: with a slow one little waits.
const MUCH: usize = 256 * 1024;
const SPS: u8 = 7;
/// Two seconds of pictures: when each came, and its size.
const SIZES_MAX: usize = 100;
/// So many times the usual size is a large one, and so many show what is usual.
const LARGE: usize = 3;
const USUAL_MIN: usize = 10;

/// One picture.
pub struct Unit {
    pub is_key: bool,
    /// Since the server began.
    pub ms: u32,
    pub data: Vec<u8>,
    /// See [`mp4::parts`].
    pub parts: Vec<(u32, u32)>,
    /// Of a key picture.
    pub size: [u16; 2],
    /// Login data may be in it, or in one that it needs: the sharing service says so.
    is_secret: bool,
}

/// What comes now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Numbers {
    /// Of a picture.
    pub size: [u16; 2],
    /// A second.
    pub pictures: f64,
    pub bytes: usize,
}

/// What came since the last key picture, with it.
#[derive(Default)]
struct Reel {
    /// The number of the first one. The first of all is 1.
    first: u64,
    units: Vec<Unit>,
    bytes: usize,
    last: Option<Instant>,
    /// Without the key pictures, which are always large.
    sizes: VecDeque<(Instant, usize)>,
    /// Since when these bytes and pictures came, and what came in the second before.
    counted: Option<(Instant, usize, usize)>,
    numbers: Numbers,
    /// The last whole one.
    group: Group,
    /// Why it ended.
    trouble: Option<String>,
}

struct Got {
    begun: Instant,
    /// Gets a byte for each picture; it does not block.
    bell: UnixStream,
    reel: Mutex<Reel>,
    ended: Sender<()>,
}

/// It receives until this is dropped.
pub struct Film {
    got: Arc<Got>,
    end: Sender<()>,
}

impl Drop for Film {
    fn drop(&mut self) {
        // an error: it has ended already
        let _ = self.end.send(());
    }
}

impl Film {
    /// The sharing service is asked in a thread of its own: it may take its time. `begun`: the pictures' times count from then.
    pub fn start(media: Arc<dyn Media>, bell: UnixStream, begun: Instant) -> std::io::Result<Self> {
        let (end, ended) = mpsc::channel::<()>();
        let got = Arc::new(Got {
            ended: end.clone(),
            begun,
            bell,
            reel: Mutex::new(Reel {
                // behind all of an earlier one: a player that had that goes on in this one
                first: begun.elapsed().as_micros() as u64,
                ..Reel::default()
            }),
        });
        let to = got.clone();
        std::thread::Builder::new().spawn(move || {
            let service = media.connect(to.clone()).and_then(|mut service| {
                service.receive(&CHANNEL)?;
                Ok(service)
            });
            match service {
                Ok(service) => {
                    // it is dropped, or has ended
                    let _ = ended.recv();
                    let why = service.why().unwrap_or("Not available".into());
                    to.reel().trouble = Some(why);
                }
                Err(why) => to.reel().trouble = Some(why),
            }
        })?;
        Ok(Film { got, end })
    }

    /// Whether pictures come now.
    pub fn runs(&self) -> bool {
        let reel = self.got.reel();
        reel.trouble.is_none() && reel.last.is_some_and(|at| at.elapsed() < FRESH)
    }

    /// Bytes a second.
    pub fn rate(&self) -> usize {
        self.got.reel().numbers.bytes
    }

    /// So many pictures of each group fit when only `may` bytes a second go. `None`: all.
    pub fn fits(&self, may: usize) -> Option<usize> {
        let reel = self.got.reel();
        reel.group.fits(reel.numbers.bytes, may)
    }

    /// Bytes a second of the key pictures alone.
    pub fn least(&self) -> usize {
        let reel = self.got.reel();
        reel.group.least(reel.numbers.bytes)
    }

    /// Nothing while no picture comes.
    pub fn numbers(&self) -> Numbers {
        if self.runs() {
            self.got.reel().numbers
        } else {
            Numbers::default()
        }
    }

    /// Why it ended by itself.
    pub fn trouble(&self) -> Option<String> {
        self.got.reel().trouble.clone()
    }

    /// When the largest picture came between these two. `None`: none was much larger than usual, as a new page would make it.
    pub fn large(&self, from: Instant, to: Instant) -> Option<Instant> {
        let reel = self.got.reel();
        let mut usual: Vec<_> = reel
            .sizes
            .iter()
            .filter(|(at, _)| *at < from)
            .map(|(_, size)| *size)
            .collect();
        usual.sort_unstable();
        let middle = *usual
            .get(usual.len() / 2)
            .filter(|_| usual.len() >= USUAL_MIN)?;
        let then = reel.sizes.iter().filter(|(at, _)| (from..to).contains(at));
        let (at, size) = then.max_by_key(|(_, size)| *size)?;
        (*size > middle * LARGE).then_some(*at)
    }

    /// What comes behind the picture `has`, one after the other, until about [`MUCH`] of it is on its way. Who is too far behind goes
    /// on at the last key picture. `fits`: only so many of each group. `sees_all`: who does not keeps what it had, and goes on at the
    /// first key picture that has no login data in it. Returns the last one's number.
    pub fn after(
        &self,
        has: u64,
        fits: Option<usize>,
        sees_all: bool,
        mut put: impl FnMut(&Unit),
    ) -> u64 {
        let reel = self.got.reel();
        let next = (has + 1).max(reel.first);
        let skip = usize::try_from(next - reel.first).unwrap_or(usize::MAX);
        let (mut last, mut bytes) = (has, 0);
        let some = &reel.units[..reel.units.len().min(fits.unwrap_or(usize::MAX))];
        for (number, unit) in (reel.first..).zip(some).skip(skip) {
            if bytes >= MUCH || unit.is_secret && !sees_all {
                break;
            }
            bytes += unit.data.len();
            put(unit);
            last = number;
        }
        last
    }
}

impl Got {
    fn reel(&self) -> MutexGuard<'_, Reel> {
        self.reel.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Reel {
    fn next(&self) -> u64 {
        self.first.max(1) + self.units.len() as u64
    }

    /// `None`: one is lost, and those that need it are of no use.
    fn add(&mut self, unit: Option<Unit>) {
        let is_full = self.units.len() == UNITS_MAX || self.bytes > BYTES_MAX;
        let Some(unit) = unit.filter(|unit| unit.is_key || !is_full) else {
            return self.start_over();
        };
        let is_key = unit.is_key;
        if is_key {
            self.numbers.size = unit.size;
            if let Some(key) = self.units.first() {
                self.group = Group {
                    pictures: self.units.len(),
                    bytes: self.bytes,
                    key: key.data.len(),
                };
            }
            self.start_over();
        } else if self.units.is_empty() {
            return;
        }
        let now = Instant::now();
        self.last = Some(now);
        self.count(now, unit.data.len());
        if !is_key {
            self.sizes.push_back((now, unit.data.len()));
            if self.sizes.len() > SIZES_MAX {
                self.sizes.pop_front();
            }
        }
        self.bytes += unit.data.len();
        self.units.push(unit);
    }

    fn count(&mut self, now: Instant, bytes: usize) {
        // the first one only begins the time
        let Some((since, before, pictures)) = self.counted else {
            self.counted = Some((now, 0, 0));
            return;
        };
        let (long, all, pictures) = ((now - since).as_secs_f64(), before + bytes, pictures + 1);
        self.counted = Some((since, all, pictures));
        if long >= 1.0 {
            self.numbers.bytes = (all as f64 / long) as usize;
            self.numbers.pictures = pictures as f64 / long;
            self.counted = Some((now, 0, 0));
        }
    }

    fn start_over(&mut self) {
        self.first = self.next();
        self.units.clear();
        self.bytes = 0;
    }
}

impl Receive for Got {
    fn came(&self, buffer: &dyn Buffer) {
        let unit = copy(buffer).map(|(is_key, data)| {
            // it begins again after 49 days: the page only takes differences
            let ms = self.begun.elapsed().as_millis() as u32;
            let parts = mp4::parts(&data);
            let size = if is_key {
                mp4::size(&data, &parts)
            } else {
                None
            };
            Unit {
                size: size.unwrap_or(mp4::SIZE),
                is_key,
                ms,
                data,
                parts,
                is_secret: buffer.is_secret(),
            }
        });
        self.reel().add(unit);
        // when it is full, it rings already
        let _ = (&self.bell).write(&[1]);
    }

    fn died(&self) {
        // an error: it was dropped
        let _ = self.ended.send(());
    }
}

/// With its parameters in front, and whether it is a key picture. `None`: it is lost.
fn copy(buffer: &dyn Buffer) -> Option<(bool, Vec<u8>)> {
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
    whole.then_some((is_key, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Frame, Studio};

    fn film(studio: &Arc<Studio>) -> (Film, UnixStream) {
        let (bell, rung) = UnixStream::pair().unwrap();
        bell.set_nonblocking(true).unwrap();
        let film = Film::start(studio.clone(), bell, Instant::now()).unwrap();
        (film, rung)
    }
    /// The numbers' last one, and what was put.
    fn after(film: &Film, has: u64) -> (u64, Vec<(bool, Vec<u8>)>) {
        let mut all = vec![];
        let last = film.after(has, None, true, |unit| {
            all.push((unit.is_key, unit.data.clone()))
        });
        (last, all)
    }
    fn key(data: &[u8]) -> Vec<u8> {
        [b"\0\0\0\x01\x67", data].concat()
    }

    #[test]
    fn a_viewer_begins_with_a_key_picture_and_gets_each_once() {
        let studio = Arc::new(Studio::default());
        let (film, _rung) = film(&studio);
        studio.send(&Frame::next(b"early"));
        assert!(!film.runs());
        assert_eq!(after(&film, 0).1, []);
        studio.send(&Frame::key(b"one"));
        studio.send(&Frame::next(b"two"));
        assert!(film.runs());
        let (has, all) = after(&film, 0);
        assert_eq!(all, [(true, key(b"one")), (false, b"two".to_vec())]);
        assert_eq!(after(&film, has), (has, vec![]));
        studio.send(&Frame::next(b"three"));
        assert_eq!(
            after(&film, has),
            (has + 1, vec![(false, b"three".to_vec())])
        );
    }

    #[test]
    fn who_is_behind_goes_on_at_the_key_picture() {
        let studio = Arc::new(Studio::default());
        let (film, _rung) = film(&studio);
        studio.send(&Frame::key(b"one"));
        let (has, _) = after(&film, 0);
        for data in [b"two", b"six"] {
            studio.send(&Frame::next(data));
        }
        studio.send(&Frame::key(b"new"));
        let (last, all) = after(&film, has);
        assert_eq!((last, all), (has + 3, vec![(true, key(b"new"))]));
    }

    #[test]
    fn after_a_lost_picture_or_too_many_a_key_picture_comes_first() {
        let studio = Arc::new(Studio::default());
        let (film, _rung) = film(&studio);
        studio.send(&Frame::key(b"one"));
        studio.send(&Frame::next(b""));
        studio.send(&Frame::next(b"useless"));
        assert_eq!(after(&film, 0).1, []);
        studio.send(&Frame::key(b"new"));
        for _ in 0..UNITS_MAX {
            studio.send(&Frame::next(b"more"));
        }
        assert_eq!(after(&film, 0).1, []);
    }

    #[test]
    fn a_new_page_makes_a_large_picture() {
        let studio = Arc::new(Studio::default());
        let (film, _rung) = film(&studio);
        let begun = Instant::now();
        studio.send(&Frame::key(&[7; 9000]));
        for _ in 0..USUAL_MIN {
            studio.send(&Frame::next(&[7; 100]));
        }
        let page = Instant::now();
        studio.send(&Frame::next(&[7; 250]));
        let end = page + Duration::from_secs(1);
        assert_eq!(film.large(page, end), None);
        assert_eq!(film.large(begun, end), None, "nothing says what is usual");
        studio.send(&Frame::key(&[7; 9000]));
        let before = Instant::now();
        studio.send(&Frame::next(&[7; 900]));
        let after = Instant::now();
        studio.send(&Frame::next(&[7; 400]));
        assert!((before..=after).contains(&film.large(page, end).unwrap()));
        assert_eq!(film.large(page, before), None);
    }

    #[test]
    fn it_counts_what_comes() {
        let mut reel = Reel::default();
        let begun = Instant::now();
        for n in 0..=48 {
            reel.count(begun + Duration::from_millis(n * 25), 1000);
        }
        // the first second: 40 pictures behind the first one
        assert_eq!((reel.numbers.pictures, reel.numbers.bytes), (40.0, 40_000));
    }

    #[test]
    fn it_says_why_there_is_none() {
        let studio = Arc::new(Studio::default());
        let (one, _rung) = film(&studio);
        studio.send(&Frame::key(b"one"));
        std::thread::sleep(FRESH);
        assert!(!one.runs() && one.trouble().is_none());
        studio.send(&Frame::key(b"two"));
        studio.end();
        let until = Instant::now() + Duration::from_secs(10);
        while one.trouble().is_none() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!one.runs());
        drop(one);
        let refuses = Arc::new(Studio::closed());
        let (film, _rung) = film(&refuses);
        let until = Instant::now() + Duration::from_secs(5);
        while film.trouble().is_none() && Instant::now() < until {
            std::thread::yield_now();
        }
        assert_eq!(film.trouble().as_deref(), Some("closed"));
    }
}
