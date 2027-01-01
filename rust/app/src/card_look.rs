//! A look at the card in a thread of its own: it may sleep, or be slow while somebody writes to it, and no press waits for that. Only
//! one at a time.

use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::{fs, io};

use home_pages::clips::{self, Clip, Clips, Now};
use home_pages::movie::{Movie, State};
use home_pages::positions::Positions;
use home_pages::previews;
use home_pages::recorded_by::Received;
use home_ui::tg;

/// As if the card were slow
#[cfg(test)]
pub(crate) static SLEEPS_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(test)]
pub(crate) fn sleeps() {
    thread::sleep(std::time::Duration::from_millis(SLEEPS_MS.load(std::sync::atomic::Ordering::Relaxed)));
}

/// The recording that was being made, further on. A smaller one is another one with its name
pub(crate) fn is_grown(was: &Clip, m: &Movie, now: &Clip) -> bool {
    m.state == State::Recording && was.name == now.name && now.bytes >= was.bytes
}

/// What it is by its file now. Its last time says nothing when the clock was set, but one that grows is being recorded
fn look_again(was: &Clip, now: &Clip, card: &Path) -> Movie {
    let movie = now.movie(card);
    if movie.state == State::Broken && was != now {
        return Movie { state: State::Recording, ..movie };
    }
    movie
}

/// What was read of `c` stays; not of one that is being recorded. `None`: it is new, or another one now
pub(crate) fn known(was: &[Clip], movies: &[Movie], c: &Clip, card: &Path) -> Option<Movie> {
    let (was, movie) = was.iter().zip(movies).find(|(was, m)| *was == c || is_grown(was, m, c))?;
    Some(if movie.state == State::Recording { look_again(was, c, card) } else { movie.clone() })
}

/// Those that are not in the list any more
pub(crate) fn missing(was: &[Clip], now: &[Clip]) -> Vec<Clip> {
    was.iter().filter(|c| !now.contains(c)).cloned().collect()
}

/// What to look at
pub(crate) struct Look {
    pub(crate) card: PathBuf,
    pub(crate) previews: PathBuf,
    pub(crate) was: Clips,
    pub(crate) movies: Vec<Movie>,
    /// These were being recorded, or cut off: as they are now
    pub(crate) again: Vec<usize>,
    /// Nobody has read these yet
    pub(crate) unknown: Vec<usize>,
    /// The whole card, for what has come or gone
    pub(crate) lists: bool,
    /// What is new on it is read, too
    pub(crate) reads: bool,
    /// Nothing needs the goggles: the whole card may be listed when one of them is gone
    pub(crate) may_list: bool,
    /// Were not in the list when somebody else looked: their small pictures go when they are gone
    pub(crate) gone: Vec<Clip>,
    /// What is known of them, and which are of our receivers. Only when they may be read: nothing flies
    pub(crate) positions: Option<(Positions, Received)>,
}

/// What it has found. The places are those in the list that it was given
#[derive(Default)]
pub(crate) struct Found {
    pub(crate) ones: Vec<(usize, Clip, Movie)>,
    /// Another list than before
    pub(crate) list: Option<(Clips, Vec<Movie>)>,
    pub(crate) positions: Option<Positions>,
}

pub(crate) struct Looking {
    thread: JoinHandle<Found>,
    /// The list it was given, see `Recordings::nth`
    pub(crate) nth: u32,
    /// The web page waits for it
    pub(crate) for_web: bool,
}

impl Looking {
    pub(crate) fn begin(look: Look, nth: u32, for_web: bool) -> io::Result<Self> {
        let thread = thread::Builder::new().name("card".into()).spawn(move || look.run())?;
        Ok(Self { thread, nth, for_web })
    }

    pub(crate) fn has_ended(&self) -> bool {
        self.thread.is_finished()
    }

    pub(crate) fn found(self) -> Found {
        self.thread.join().unwrap_or_else(|_| {
            tg::log('E', "the look at the card broke off");
            Found::default()
        })
    }
}

impl Look {
    fn run(mut self) -> Found {
        let (mut ones, mut is_gone) = (Vec::new(), false);
        for i in self.again.drain(..) {
            let was = &self.was.list[i];
            match was.now(&self.card) {
                // nobody writes to it
                Now::There(now) if now == *was && self.movies[i].state == State::Broken => {}
                Now::There(now) => {
                    let movie = look_again(was, &now, &self.card);
                    ones.push((i, now, movie));
                }
                _ => is_gone |= self.movies[i].state == State::Recording,
            }
        }
        for &i in &self.unknown {
            let clip = self.was.list[i].clone();
            let movie = clip.movie(&self.card);
            ones.push((i, clip, movie));
        }
        for (i, clip, movie) in &ones {
            (self.was.list[*i], self.movies[*i]) = (clip.clone(), movie.clone());
        }
        let list = if self.lists || self.may_list && is_gone { self.list() } else { None };
        let positions = self.positions.take().map(|(mut positions, received)| {
            positions.look(&self.card, list.as_ref().map_or(&self.was.list, |(now, _)| &now.list), &received);
            positions
        });
        #[cfg(test)]
        sleeps();
        Found { ones, list, positions }
    }

    fn list(&self) -> Option<(Clips, Vec<Movie>)> {
        let now = clips::load(&self.card);
        self.forget_pictures(&now.list);
        if self.is_as(&now) {
            return None;
        }
        let new = |c: &Clip| if self.reads { c.movie(&self.card) } else { Movie::default() };
        let movie = |c: &Clip| known(&self.was.list, &self.movies, c, &self.card).unwrap_or_else(|| new(c));
        let movies = now.list.iter().map(movie).collect();
        Some((now, movies))
    }

    /// Whether nothing has come, gone or changed, but for what is being recorded
    fn is_as(&self, now: &Clips) -> bool {
        let is_same = |((was, m), c): ((&Clip, &Movie), &Clip)| was == c || is_grown(was, m, c);
        let (was, n) = (&self.was, now.list.len());
        (was.total, was.list.len()) == (now.total, n) && was.list.iter().zip(&self.movies).zip(&now.list).all(is_same)
    }

    /// The small pictures of those that are gone. Not of those that cannot be read, and none when the card is another one, or is pulled
    /// this moment: one of the list has to be there after the others were not
    fn forget_pictures(&self, now: &[Clip]) {
        let is_gone = |c: &Clip| fs::symlink_metadata(c.file(&self.card, 1)).is_err_and(|why| why.kind() == io::ErrorKind::NotFound);
        let gone: Vec<_> = self.gone.iter().cloned().chain(missing(&self.was.list, now)).filter(is_gone).collect();
        if gone.is_empty() || !self.was.list.iter().any(|c| c.now(&self.card) == Now::There(c.clone())) {
            return;
        }
        for clip in &gone {
            if let Err(why) = previews::forget(&self.previews, clip) {
                tg::log('W', &format!("the small picture of a recording that is gone stays: {why}"));
            }
        }
    }
}
