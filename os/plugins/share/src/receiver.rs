//! Whether the receiver suffers while the whole view is watched: the picture in the goggles comes first. The feed has the same look of its
//! own (not in this source), and more of them, for it takes far more from the receiver. The view has only two states: DJI makes
//! it or not, so there is nothing between all of it and none.
//!
//! First the receiver is measured without a viewer. Until then there is no view beside it: nobody could say what it loses. So it is on another
//! channel, too: with the view on, 45 pictures a second are a weak signal, or a good one that the view takes 15 of. Only without it that is
//! known, and it takes one window.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tg_panel::flight::Flight;
use tg_panel::video::{self, Shown};

pub const LOSES: &str = "Paused: receiver loses pictures";
/// As the feed says it.
pub const MEASURES: &str = "Starting: measures the receiver first";
/// Of its pictures it may lose so many, and the display may leave out so many more a second.
const LOST: f64 = 0.02;
const DROPS: f64 = 1.0;
/// Its pictures are counted from one look to the next, over so many. The worst of them does not count: that is a bad moment.
const WINDOW: usize = 10;
/// At the beginning of a view it is not waited for all of them.
const FIRST: usize = 5;
/// So many of these windows one after the other.
const TIMES: u32 = 3;
/// It is compared with so many windows without a viewer: a weak signal goes up and down by itself.
const ALONE: usize = 180;
/// One in so many of them was worse than what counts. Not the worst itself: one bad moment is in ten windows, and would hide for minutes
/// what the receiver loses.
const BAD_ONES: usize = 18;
/// Somebody watches who cannot be sent away ("PC, TV as before"): after so long it is measured with him.
const STAYS: Duration = Duration::from_secs(15);
/// Analog says every 10 s how many were late. It has 1 in two of these by itself: so many more, twice one after the other, are not by chance.
const LATE: u64 = 3;
const LATE_TIMES: u32 = 2;
/// More than this without a viewer is a bad moment, and no measure.
const LATE_ALONE: u64 = 2;
/// A word is about the 10 s before, and heard a second later.
const WORD: Duration = Duration::from_secs(11);
/// Fewer in a window: it draws into the picture that is on the panel.
const HANDS: u64 = 2;
/// Not there for longer: it has begun anew, and is measured again.
const GONE: Duration = Duration::from_secs(10);
/// Each rest is twice as long as the one before, but not more than so many times the first one.
const LONGEST: u32 = 16;
/// After so long without a stop the next rest is a short one again.
const CALM: Duration = Duration::from_secs(20 * 60);

/// What Home wants of the receiver, and of that the lines that say where it listens.
const WANT: &str = "data/tinkerglass/run/radio/want";
const WHERE: [&str; 2] = ["channel=", "mhz="];

/// Of the display, since it began.
#[derive(Clone, Copy)]
struct Counts {
    handed: u64,
    refreshes: u64,
    dropped: u64,
}

/// Pictures and drops a second.
type Rates = (f64, f64);

pub struct Receiver {
    root: PathBuf,
    /// After the first stop.
    rests: Duration,
    /// Until when, and how many times the first rest it was.
    stopped: Option<(Instant, u32)>,
    /// Home's name for it, and since when it is not there.
    id: Option<&'static str>,
    gone: Option<Instant>,
    /// Its channel. Empty: nobody says it. And when it went there.
    channel: String,
    tuned: Option<Instant>,
    /// It has handed pictures over, and did not only draw into the one on the panel.
    hands: bool,
    flight: Flight,
    last: Option<Shown>,
    /// When it last had a picture on the panel.
    shown: Option<Instant>,
    window: VecDeque<(Instant, Counts)>,
    /// While nobody watched. Empty: it is not measured yet.
    alone: VecDeque<Rates>,
    is_watched: bool,
    /// Since when this is so.
    since: Option<Instant>,
    bad: u32,
    /// The most late ones while nobody watched, and so many bad words one after the other.
    most: u64,
    late: u32,
}

impl Receiver {
    pub fn new(root: &Path, rests: Duration) -> Self {
        Receiver {
            root: root.into(),
            rests,
            stopped: None,
            id: None,
            gone: None,
            channel: channel(root),
            tuned: None,
            hands: false,
            flight: Flight::new(root),
            last: None,
            shown: None,
            window: VecDeque::new(),
            alone: VecDeque::new(),
            is_watched: false,
            since: None,
            bad: 0,
            most: 0,
            late: 0,
        }
    }

    /// `id`: the receiver that runs. `None`: there is none, or nobody knows. `is_watched`: DJI makes the view for somebody. Why there is
    /// none now, for the user.
    pub fn look(
        &mut self,
        now: Instant,
        id: Option<&'static str>,
        is_watched: bool,
    ) -> Option<&'static str> {
        let Some(id) = id else {
            // for a moment that happens, and is no reason to end a rest
            let gone = *self.gone.get_or_insert(now);
            self.window.clear();
            return self.rest(now).filter(|_| now - gone < GONE);
        };
        self.meet(now, id);
        if self.since.is_none() || self.is_watched != is_watched {
            (self.is_watched, self.since) = (is_watched, Some(now));
            (self.bad, self.late) = (0, 0);
            self.window.clear();
        }
        let loses = self.loses(now);
        self.bad = if loses { self.bad + 1 } else { 0 };
        self.hear(now);
        let is_due = self.bad >= TIMES || self.late >= LATE_TIMES;
        // who cannot be sent away still watches: that makes no rest longer
        if is_due && self.rest(now).is_none() {
            self.stop(now);
        }
        self.rest(now).or(self.measures(now))
    }

    fn meet(&mut self, now: Instant, id: &'static str) {
        if self.id.is_some_and(|was| was != id) {
            *self = Receiver::new(&self.root, self.rests);
        }
        self.id = Some(id);
        if self.gone.take().is_some_and(|gone| now - gone >= GONE) {
            self.anew();
        }
        let channel = channel(&self.root);
        if !channel.is_empty() && channel != self.channel {
            // another signal: what the one before had says nothing of it, and the display may count on
            self.channel = channel;
            (self.since, self.tuned) = (None, Some(now));
            self.anew();
        }
    }

    /// Between two channels it has no pictures. The view opens after the first window: with that moment in it, it would be the measure for
    /// as long as somebody watches, and hide what the receiver loses. Not for longer: a bad signal has such moments, too. The panel goes on
    /// with the last picture, and counts its refreshes: they say something only of one that hands nothing over.
    fn is_dark(&self, now: Instant) -> bool {
        let is_new = self.tuned.is_some_and(|at| now - at < GONE);
        let mut last = self.window.iter().rev().map(|(_, counts)| counts);
        let has_none = last.next().zip(last.next()).is_some_and(|(b, a)| {
            b.handed == a.handed && (self.hands || b.refreshes == a.refreshes)
        });
        is_new && self.alone.is_empty() && has_none
    }

    fn anew(&mut self) {
        self.window.clear();
        self.alone.clear();
        self.most = 0;
    }

    fn stop(&mut self, now: Instant) {
        let before = self.stopped.filter(|(until, _)| now < *until + CALM);
        let times = before.map_or(1, |(_, times)| (times * 2).min(LONGEST));
        self.stopped = Some((now + self.rests * times, times));
        (self.bad, self.late) = (0, 0);
    }

    fn rest(&self, now: Instant) -> Option<&'static str> {
        self.stopped
            .filter(|(until, _)| now < *until)
            .map(|_| LOSES)
    }

    /// Without a picture on the panel there is nothing to lose, and nothing to measure.
    fn measures(&self, now: Instant) -> Option<&'static str> {
        let has_picture = self.shown.is_some_and(|at| now - at < GONE);
        (has_picture && self.alone.is_empty()).then_some(MEASURES)
    }

    /// What Analog says of its late pictures. The others say nothing.
    fn hear(&mut self, now: Instant) {
        let Some(word) = self.flight.look() else {
            return;
        };
        if self.since.is_none_or(|since| now - since < WORD) {
            return;
        }
        if !self.is_watched {
            self.most = self.most.max(word.late.min(LATE_ALONE));
        } else if word.late >= self.most + LATE {
            self.late += 1;
        } else {
            self.late = 0;
        }
    }

    /// Whether it has fewer pictures on the panel than while nobody watched.
    fn loses(&mut self, now: Instant) -> bool {
        let shown = video::shown_after(&self.root, self.last.as_ref());
        self.last = shown.ok().flatten();
        let Some(counts) = self.last.as_ref().and_then(counts) else {
            self.window.clear();
            return false;
        };
        self.shown = Some(now);
        let is_on = |(_, last): &(Instant, Counts)| {
            counts.handed >= last.handed
                && counts.refreshes >= last.refreshes
                && counts.dropped >= last.dropped
        };
        if !self.window.back().is_none_or(is_on) {
            // the display counts from the beginning: another program's picture, or the same one's after a change
            self.anew();
        }
        let first = self.window.front().map_or(counts.handed, |(_, c)| c.handed);
        self.hands |= counts.handed - first > HANDS;
        self.window.push_back((now, counts));
        if self.is_dark(now) {
            self.window.clear();
            return false;
        }
        let is_full = self.window.len() > WINDOW;
        if self.window.len() <= FIRST {
            return false;
        }
        let (rates, time) = rates(self.window.make_contiguous());
        if is_full {
            self.window.pop_front();
        }
        let has_stayed = self.since.is_some_and(|since| now - since >= STAYS);
        if !self.is_watched || self.alone.is_empty() && has_stayed {
            if !is_full {
                return false;
            }
            self.alone.push_back(rates);
            if self.alone.len() > ALONE {
                self.alone.pop_front();
            }
            return false;
        }
        let Some(alone) = usual(&self.alone) else {
            return false;
        };
        // one more or less is only where the window begins
        let few = alone.0 * (1.0 - LOST) - 1.0 / time;
        rates.0 < few || rates.1 > alone.1 + DROPS
    }
}

/// Of the pictures and of the drops, each for itself, without the bad moments. `None`: nothing is measured.
fn usual(alone: &VecDeque<Rates>) -> Option<Rates> {
    let sorted = |of: fn(&Rates) -> f64| {
        let mut all: Vec<f64> = alone.iter().map(of).collect();
        all.sort_by(f64::total_cmp);
        all
    };
    let bad = alone.len() / BAD_ONES;
    let pictures = *sorted(|r| r.0).get(bad)?;
    let drops = *sorted(|r| -r.1).get(bad)?;
    Some((pictures, -drops))
}

fn channel(root: &Path) -> String {
    let want = fs::read_to_string(root.join(WANT)).unwrap_or_default();
    let says = |line: &&str| WHERE.iter().any(|key| line.starts_with(key));
    let all: Vec<_> = want.lines().filter(says).collect();
    // not a file that is cut short
    if all.len() == WHERE.len() {
        all.join(" ")
    } else {
        String::new()
    }
}

fn counts(shown: &Shown) -> Option<Counts> {
    Some(Counts {
        handed: shown.count?,
        refreshes: shown.count? + shown.repeats?,
        dropped: shown.dropped?,
    })
}

/// Without the worst step, and of how many seconds that is. Handed over, or drawn into the one on the panel: then each refresh has one.
fn rates(looks: &[(Instant, Counts)]) -> (Rates, f64) {
    let hands: u64 = looks
        .windows(2)
        .map(|two| two[1].1.handed - two[0].1.handed)
        .sum();
    let steps: Vec<[f64; 3]> = looks
        .windows(2)
        .map(|two| {
            let ((before, a), (at, b)) = (two[0], two[1]);
            let pictures = if hands <= HANDS {
                b.refreshes - a.refreshes
            } else {
                b.handed - a.handed
            };
            let time = (at - before).as_secs_f64().max(0.001);
            [time, pictures as f64, (b.dropped - a.dropped) as f64]
        })
        .collect();
    let all = |of: usize| steps.iter().map(|step| step[of]).sum::<f64>();
    let time = all(0);
    // what is left of the sum and of the time without the step that is the worst by this
    let without = |of: usize, is_worse: fn(f64, f64) -> bool| {
        let speed = |step: &[f64; 3]| step[of] / step[0];
        let worst = steps
            .iter()
            .reduce(|a, b| if is_worse(speed(b), speed(a)) { b } else { a });
        let worst = worst.map_or([0.0; 3], |step| *step);
        (all(of) - worst[of]) / (time - worst[0]).max(0.001)
    };
    ((without(1, |a, b| a < b), without(2, |a, b| a > b)), time)
}

#[cfg(test)]
#[path = "receiver_tests.rs"]
mod tests;
