//! What to do when hostapd, wpa_supplicant or the like ends by itself. DJI's `dji_network` ends each of them when the Wi-Fi chip has
//! crashed, whoever made it crash: it unloads the driver and starts again itself, about 2 s in all. So the link is made anew after
//! a pause, a few times. The Wi-Fi stays held meanwhile: ELRS Backpack does not take the chip in between.

use std::time::{Duration, Instant};

use crate::run::Fault;

/// In a row. A link that lasted has all of them again.
const TRIES: u32 = 3;
/// How much longer each pause is than the one before.
const LONGER: u32 = 3;
/// A link lasted when it was up for this many first pauses.
const LASTS: u32 = 60;

pub struct Again {
    /// The first pause.
    pause: Duration,
    used: u32,
    /// It was up once: from then on whatever fails may come of the crash, also a step that is cut off by it.
    was_up: bool,
    began: Instant,
    /// What the user was told first: what failed after it came of it, and is in the log.
    why: String,
}

impl Again {
    pub fn new(pause: Duration) -> Self {
        Again {
            pause,
            used: 0,
            was_up: false,
            began: Instant::now(),
            why: String::new(),
        }
    }

    pub fn begins(&mut self) {
        self.began = Instant::now();
    }

    pub fn is_up(&mut self) {
        self.was_up = true;
    }

    /// `None`: the first start.
    pub fn why(&self) -> Option<&str> {
        let is_later = self.was_up || self.used > 0;
        is_later.then_some(match &*self.why {
            "" => "Wi-Fi stopped",
            why => why,
        })
    }

    /// How long to wait before the next try, for the user and for the log. `Err`: there is none.
    pub fn after(&mut self, fault: Fault) -> Result<(Duration, String, String), Fault> {
        let is_first_start = self.why().is_none();
        if self.began.elapsed() >= self.pause * LASTS {
            self.used = 0;
            self.why.clear();
        }
        let (user, log) = match fault {
            Fault::Ended(user, log) => (user, log),
            // at the first start it is final. Later the driver may not be back yet
            Fault::Failed(user, log) if !is_first_start => (user, log),
            fault => return Err(fault),
        };
        if self.why.is_empty() {
            self.why = user;
        }
        if self.used >= TRIES {
            return Err(Fault::Failed(self.why.clone(), log));
        }
        let pause = self.pause * LONGER.pow(self.used);
        self.used += 1;
        let log = format!("{log}. Try {} of {TRIES} in {pause:?}", self.used);
        Ok((pause, self.why.clone(), log))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAUSE: Duration = Duration::from_millis(5);

    fn ended() -> Fault {
        Fault::Ended("Wi-Fi stopped".into(), "it ended".into())
    }

    #[test]
    fn three_tries_and_no_more() {
        let mut again = Again::new(PAUSE);
        for longer in [1, 3, 9] {
            again.begins();
            assert_eq!(again.after(ended()).unwrap().0, PAUSE * longer);
        }
        assert!(matches!(again.after(ended()), Err(Fault::Failed(..))));
    }

    #[test]
    fn a_link_that_lasted_has_all_of_them_again() {
        let mut again = Again::new(PAUSE);
        for _ in 0..3 {
            again.begins();
            again.after(ended()).unwrap();
        }
        again.begins();
        std::thread::sleep(PAUSE * LASTS);
        assert_eq!(again.after(ended()).unwrap().0, PAUSE);
    }

    /// A step may fail before anybody sees that the program has ended.
    #[test]
    fn once_it_was_up_a_failed_step_begins_it_too() {
        let mut again = Again::new(PAUSE);
        again.is_up();
        let (pause, user, _) = again.after(Fault::new("Wi-Fi error", "ip")).unwrap();
        assert!(pause == PAUSE && user == "Wi-Fi error");
        assert_eq!(again.after(ended()).unwrap().1, "Wi-Fi error");
        assert!(again.after(Fault::Stopped).is_err());
    }

    /// Whatever ends the link that lasted, the reason is a new one.
    #[test]
    fn after_a_link_that_lasted_a_failed_step_has_all_of_them_again() {
        let mut again = Again::new(PAUSE);
        for _ in 0..3 {
            again.begins();
            again.after(ended()).unwrap();
        }
        again.begins();
        std::thread::sleep(PAUSE * LASTS);
        let (pause, user, _) = again.after(Fault::new("Wi-Fi error", "ip")).unwrap();
        assert!(pause == PAUSE && user == "Wi-Fi error");
    }

    #[test]
    fn only_what_ended_by_itself_begins_it() {
        let mut again = Again::new(PAUSE);
        assert!(again.after(Fault::new("Hotspot error", "no")).is_err());
        assert!(again.after(Fault::Stopped).is_err());
        again.after(ended()).unwrap();
        let (_, user, log) = again.after(Fault::new("Wi-Fi error", "no driver")).unwrap();
        assert!(user == "Wi-Fi stopped" && log.starts_with("no driver. Try 2 of 3"));
        assert!(again.after(Fault::Stopped).is_err());
    }
}
