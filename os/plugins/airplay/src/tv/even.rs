//! The TV shows each picture at the time that is written on it. DJI's come at an even pace, and reach us through its encoder and the sharing
//! process a few milliseconds sooner or later, each another. Taken as it is, that is seen on the TV when something glides. So the time on a
//! picture goes on evenly, and follows slowly when the pace changes.

use std::time::{Duration, Instant};

/// Longer than this from one to the next is a pause: it begins anew. DJI's slowest pace is 30 a second.
const PAUSE: Duration = Duration::from_millis(80);
/// So far a time may be from that of its arrival. Before it: the TV has so much less until it has to show it.
const EARLIER: Duration = Duration::from_millis(10);
const LATER: Duration = Duration::from_millis(20);
/// One picture changes the pace, and the place in it, by one part of so many.
const PACE: f64 = 24.0;
const PLACE: f64 = 10.0;

#[derive(Default)]
pub struct Even {
    /// When the last one came, and the time it got.
    last: Option<(Instant, Instant)>,
    /// Seconds from one to the next.
    pace: Option<f64>,
}

impl Even {
    /// For a picture that came at `came`: as if it had come evenly.
    pub fn time(&mut self, came: Instant) -> Instant {
        let gap = self
            .last
            .map(|(last, _)| came.saturating_duration_since(last));
        let time = match (self.last, gap) {
            (Some((_, time)), Some(gap)) if gap <= PAUSE => self.next(came, time, gap),
            _ => came,
        };
        self.last = Some((came, time));
        time
    }

    fn next(&mut self, came: Instant, last: Instant, gap: Duration) -> Instant {
        let gap = gap.as_secs_f64();
        let pace = self.pace.map_or(gap, |pace| pace + (gap - pace) / PACE);
        self.pace = Some(pace);
        let even = last + Duration::from_secs_f64(pace);
        let (late, early) = (
            came.saturating_duration_since(even).as_secs_f64(),
            even.saturating_duration_since(came).as_secs_f64(),
        );
        let time =
            even + Duration::from_secs_f64(late / PLACE) - Duration::from_secs_f64(early / PLACE);
        let first = came.checked_sub(EARLIER).unwrap_or(came);
        time.clamp(first, came + LATER)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: f64) -> Duration {
        Duration::from_secs_f64(n / 1000.0)
    }

    /// The largest difference of two neighbours' distance from the pace, behind the first `skip`: as they came, and as they are shown.
    fn uneven(pace: f64, jitter: impl Fn(u32) -> f64, skip: usize) -> (f64, f64) {
        let (begun, mut even) = (Instant::now(), Even::default());
        let came: Vec<Instant> = (0..400)
            .map(|i| begun + ms(f64::from(i) * pace + jitter(i)))
            .collect();
        let shown: Vec<Instant> = came.iter().map(|at| even.time(*at)).collect();
        let worst = |all: &[Instant]| {
            let gaps = all.windows(2).skip(skip);
            gaps.map(|two| ((two[1] - two[0]).as_secs_f64() * 1000.0 - pace).abs())
                .fold(0.0, f64::max)
        };
        (worst(&came), worst(&shown))
    }

    #[test]
    fn what_comes_sooner_and_later_is_shown_evenly() {
        // 48 and 30 a second, up to 14 ms late, in an order that does not repeat with them
        for pace in [20.8, 33.3] {
            let (came, shown) = uneven(pace, |i| f64::from(i * 7 % 15), 60);
            assert!(came >= 7.0 && shown <= came / 3.0, "{pace}: {came} {shown}");
        }
        let (_, shown) = uneven(33.3, |_| 0.0, 0);
        assert!(shown < 0.1, "{shown}");
    }

    #[test]
    fn it_is_never_far_from_when_it_came() {
        let (mut came, mut even) = (Instant::now(), Even::default());
        // Home at 48, a receiver at 30, a pause, and one after the other at once
        let gaps = [
            vec![20.8; 100],
            vec![33.3; 100],
            vec![900.0, 0.0, 0.0, 0.0],
            vec![20.8; 30],
        ]
        .concat();
        for gap in gaps {
            came += ms(gap);
            let time = even.time(came);
            assert!(time + EARLIER >= came && time <= came + LATER);
        }
    }

    #[test]
    fn after_a_pause_it_begins_with_the_time_it_came() {
        let (begun, mut even) = (Instant::now(), Even::default());
        assert_eq!(even.time(begun), begun);
        even.time(begun + ms(30.0));
        let later = begun + ms(500.0);
        assert_eq!(even.time(later), later);
    }
}
