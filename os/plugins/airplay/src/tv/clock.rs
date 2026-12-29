//! When the TV has to show a picture. With a wrong time everything looks fine, but its picture stands still.
//!
//! Newer Apple TVs count in their own time, and say in each answer what time it is there. All others ask for ours.

use std::collections::VecDeque;
use std::io;
use std::net::{IpAddr, UdpSocket};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::client::Response;
use crate::stop::Stop;

/// From DJI's picture to the TV's. Less makes it stutter on Wi-Fi.
pub const LEAD: Duration = Duration::from_millis(100);
/// One comes every 2 s: a clock that runs slower than ours is followed.
const SAMPLES: usize = 16;
/// From 1900 to 1970, in seconds. Only in the answers about our time, never with a picture.
const EPOCH: u64 = 2_208_988_800;
const LOOK: Duration = Duration::from_millis(200);
const QUESTION: usize = 32;

#[derive(Clone)]
pub struct Clock {
    begun: Instant,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    theirs: Option<Theirs>,
    last: u64,
}

struct Theirs {
    id: u64,
    /// How far it was ahead of ours. Each is a little too low: the answer took its time to get here.
    ahead: VecDeque<i128>,
}

/// Seconds, and their parts, in 32 bits each.
fn fixed(time: Duration) -> u64 {
    (time.as_secs() << 32) + (u64::from(time.subsec_nanos()) << 32) / 1_000_000_000
}

/// The TV's time when it sent this, in milliseconds. `None`: it does not tell.
pub fn time_in(response: &Response) -> Option<u64> {
    let number = |name| response.head(name)?.parse::<u64>().ok();
    number("X-Apple-RequestReceivedTimestamp")?.checked_add(number("X-Apple-ProcessingTime")?)
}

impl Clock {
    pub fn new() -> Self {
        Clock {
            begun: Instant::now(),
            state: Arc::default(),
        }
    }

    /// From now on in the TV's time. `false`: this answer does not tell it.
    pub fn follow(&self, id: u64, response: &Response) -> bool {
        self.state().theirs = Some(Theirs {
            id,
            ahead: VecDeque::new(),
        });
        self.hear(response)
    }

    /// The TV has another clock now, with the same time.
    pub fn rename(&self, id: u64) {
        if let Some(theirs) = &mut self.state().theirs {
            theirs.id = id;
        }
    }

    pub fn hear(&self, response: &Response) -> bool {
        let ours = self.begun.elapsed().as_nanos() as i128;
        let Some(time) = time_in(response) else {
            return false;
        };
        if let Some(theirs) = &mut self.state().theirs {
            theirs.ahead.truncate(SAMPLES - 1);
            theirs.ahead.push_front(i128::from(time) * 1_000_000 - ours);
        }
        true
    }

    /// For a picture that came at `at`: when to show it, and the name of the clock. Never the same or less than before.
    pub fn stamp(&self, at: Instant) -> (u64, u64) {
        let ours = at.saturating_duration_since(self.begun) + LEAD;
        let mut state = self.state();
        let (time, id) = match &state.theirs {
            None => (ours, 0),
            Some(theirs) => {
                let ahead = theirs.ahead.iter().max().copied().unwrap_or_default();
                let time = u64::try_from(ours.as_nanos() as i128 + ahead).unwrap_or_default();
                (Duration::from_nanos(time), theirs.id)
            }
        };
        state.last = fixed(time).max(state.last + 1);
        (state.last, id)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `None`: not a question.
    fn answer(&self, question: &[u8]) -> Option<[u8; QUESTION]> {
        let mut all: [u8; QUESTION] = question.get(..QUESTION)?.try_into().ok()?;
        // an answer is not answered: two such clocks would never stop
        if all[..2] != [0x80, 0xd2] {
            return None;
        }
        all[1] = 0xd3;
        all.copy_within(24..32, 8);
        let now = (fixed(self.begun.elapsed()).wrapping_add(EPOCH << 32)).to_be_bytes();
        all[16..24].copy_from_slice(&now);
        all[24..].copy_from_slice(&now);
        Some(all)
    }

    /// Tells the TV our time whenever it asks.
    pub fn serve(&self, socket: &UdpSocket, tv: IpAddr, stop: &Stop) -> io::Result<()> {
        socket.set_read_timeout(Some(LOOK))?;
        let mut buffer = [0; 256];
        while !stop.is_over() {
            let (long, from) = match socket.recv_from(&mut buffer) {
                Ok(got) => got,
                Err(e) => match e.kind() {
                    io::ErrorKind::WouldBlock
                    | io::ErrorKind::TimedOut
                    | io::ErrorKind::Interrupted
                    | io::ErrorKind::ConnectionRefused => continue,
                    _ => return Err(e),
                },
            };
            if let Some(answer) = self.answer(&buffer[..long]).filter(|_| from.ip() == tv) {
                // one that is lost is asked for again
                let _ = socket.send_to(&answer, from);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tv::testing::response;

    #[test]
    fn a_picture_is_due_in_the_tvs_time() {
        // fixed values: what tvpipe measured with an Apple TV (Apache-2.0, docs/airplay-mirroring.md 7.2)
        assert_eq!(
            fixed(Duration::from_millis(1_201_707_448)),
            0x0012_562b_72b0_20c4
        );
        let clock = Clock::new();
        assert!(clock.follow(7, &response(&[("Timestamp", "5000000"), ("Time", "448")])));
        let (time, id) = clock.stamp(Instant::now());
        let seconds = (time >> 32, id);
        assert_eq!(seconds, (5000, 7));
        clock.rename(8);
        assert_eq!(clock.stamp(Instant::now()).1, 8);
        assert!(!clock.follow(7, &response(&[])));
    }

    #[test]
    fn the_answer_that_was_quickest_counts() {
        let clock = Clock::new();
        assert!(clock.follow(1, &response(&[("Timestamp", "9000000"), ("Time", "0")])));
        assert!(clock.hear(&response(&[("Timestamp", "8990000"), ("Time", "0")])));
        assert_eq!(clock.stamp(Instant::now()).0 >> 32, 9000);
        // but not for ever
        for _ in 0..SAMPLES {
            clock.hear(&response(&[("Timestamp", "9500000"), ("Time", "0")]));
        }
        assert_eq!(clock.stamp(Instant::now()).0 >> 32, 9500);
    }

    #[test]
    fn times_always_grow() {
        let clock = Clock::new();
        let now = Instant::now();
        let first = clock.stamp(now).0;
        assert_eq!(clock.stamp(now).0, first + 1);
        assert_eq!(clock.stamp(clock.begun).0, first + 2);
    }

    #[test]
    fn who_asks_for_our_time_gets_it() {
        let clock = Clock::new();
        let mut question = [0; QUESTION];
        question[..4].copy_from_slice(&[0x80, 0xd2, 0, 7]);
        question[24..].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let answer = clock.answer(&question).unwrap();
        assert_eq!(answer[..4], [0x80, 0xd3, 0, 7]);
        assert_eq!(answer[8..16], question[24..]);
        let seconds = u32::from_be_bytes(answer[24..28].try_into().unwrap());
        assert!(u64::from(seconds) - EPOCH < 5);
        assert!(clock.answer(&answer).is_none());
        assert!(clock.answer(&question[..31]).is_none());
    }
}
