//! The goggles' picture as DJI's finished video (H.264, 1920x1080, 48 a second), for browsers that can play it: nothing is made
//! for them. There is none while the front camera is open: then [`crate::watch`] makes the pictures.

use std::collections::VecDeque;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tg_sys::mdc::{Buffer, Channel, Kind, Media, Receive, What};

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
const SPS: u8 = 7;
/// Two seconds of pictures: when each came, and its size.
const SIZES_MAX: usize = 100;
/// So many times the usual size is a large one, and so many show what is usual.
const LARGE: usize = 3;
const USUAL_MIN: usize = 10;

/// One picture.
struct Unit {
    /// Since the beginning.
    ms: u32,
    data: Vec<u8>,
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
    /// Why it ended.
    trouble: Option<String>,
}

struct Got {
    begun: Instant,
    /// Gets a byte for each picture; it does not block.
    bell: UnixStream,
    reel: Mutex<Reel>,
}

/// It receives until this is dropped.
pub struct Film {
    got: Arc<Got>,
    _end: Sender<()>,
}

impl Film {
    /// DJI's service is asked in a thread of its own: it may take its time.
    pub fn start(media: Arc<dyn Media>, bell: UnixStream) -> std::io::Result<Self> {
        let got = Arc::new(Got {
            begun: Instant::now(),
            bell,
            reel: Mutex::default(),
        });
        let (end, ended) = mpsc::channel::<()>();
        let to = got.clone();
        std::thread::Builder::new().spawn(move || {
            let service = media.connect(to.clone()).and_then(|mut service| {
                service.receive(&CHANNEL)?;
                Ok(service)
            });
            match service {
                // it says nothing: it is dropped
                Ok(_service) => drop(ended.recv()),
                Err(why) => to.reel().trouble = Some(why),
            }
        })?;
        Ok(Film { got, _end: end })
    }

    /// Whether pictures come now.
    pub fn runs(&self) -> bool {
        let reel = self.got.reel();
        reel.trouble.is_none() && reel.last.is_some_and(|at| at.elapsed() < FRESH)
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

    /// What comes behind the picture `has`, one after the other: whether it is a key picture, its time and its data. Who is
    /// too far behind goes on at the last key picture. Returns the last one's number.
    pub fn after(&self, has: u64, mut put: impl FnMut(bool, u32, &[u8])) -> u64 {
        let reel = self.got.reel();
        let next = (has + 1).max(reel.first);
        let skip = usize::try_from(next - reel.first).unwrap_or(usize::MAX);
        for (i, unit) in reel.units.iter().enumerate().skip(skip) {
            put(i == 0, unit.ms, &unit.data);
        }
        has.max((reel.first + reel.units.len() as u64).saturating_sub(1))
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
    fn add(&mut self, unit: Option<(bool, Unit)>) {
        let is_full = self.units.len() == UNITS_MAX || self.bytes > BYTES_MAX;
        let Some((is_key, unit)) = unit.filter(|(is_key, _)| *is_key || !is_full) else {
            return self.start_over();
        };
        if is_key {
            self.start_over();
        } else if self.units.is_empty() {
            return;
        }
        let now = Instant::now();
        self.last = Some(now);
        if !is_key {
            self.sizes.push_back((now, unit.data.len()));
            if self.sizes.len() > SIZES_MAX {
                self.sizes.pop_front();
            }
        }
        self.bytes += unit.data.len();
        self.units.push(unit);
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
            (is_key, Unit { ms, data })
        });
        self.reel().add(unit);
        // when it is full, it rings already
        let _ = (&self.bell).write(&[1]);
    }

    fn died(&self) {
        self.reel().trouble = Some("DJI's video service ended".into());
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
        let film = Film::start(studio.clone(), bell).unwrap();
        (film, rung)
    }
    /// The numbers' last one, and what was put.
    fn after(film: &Film, has: u64) -> (u64, Vec<(bool, Vec<u8>)>) {
        let mut all = vec![];
        let last = film.after(has, |is_key, _, data| all.push((is_key, data.to_vec())));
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
    fn it_says_why_there_is_none() {
        let studio = Arc::new(Studio::default());
        let (one, _rung) = film(&studio);
        studio.send(&Frame::key(b"one"));
        std::thread::sleep(FRESH);
        assert!(!one.runs() && one.trouble().is_none());
        studio.send(&Frame::key(b"two"));
        studio.end();
        assert!(!one.runs() && one.trouble().is_some());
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
