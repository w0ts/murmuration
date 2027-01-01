//! Whether a computer gets on with the adapter. When it was added nobody may have been there; the first computer comes hours later, and
//! what goes wrong then goes wrong with `adb` too. The next one may be another computer, so each has to show it anew.

use std::time::{Duration, Instant};

use crate::gadget::Seen;

/// A Mac asks the user first whether the goggles may connect, and waits for the answer.
const PATIENCE: Duration = Duration::from_secs(60);
/// The network is in use by then.
const PROVEN: Duration = Duration::from_secs(20);
/// Who pulls the cable may switch the goggles off next: that is no fault of ours.
const CALM: Duration = Duration::from_secs(3);
/// A bad cable comes back sooner. After this it counts as another computer.
const ANOTHER: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Proof {
    /// This computer has shown what there is to show.
    is_done: bool,
    /// A try is written down: if the goggles go down now, it was this.
    is_tried: bool,
    /// It was just added, and no computer was there since.
    is_new: bool,
    /// Before it was added a computer talked with `adb`: it has to again.
    wants_adb: bool,
    /// Since when it is set up.
    ready: Option<Instant>,
    /// Since when nobody is there.
    alone: Option<Instant>,
    looked: Option<Instant>,
    /// How long this computer was there, all in all, and did not set it up.
    waited: Duration,
}

#[derive(Debug, PartialEq)]
pub enum Says {
    Nothing,
    /// If the goggles go down now, it was this.
    Begins,
    Survived,
    /// It has to go: without it the computer had `adb`.
    Fails,
}

impl Proof {
    /// It was added, and the try for that is still written down.
    pub fn added(wants_adb: bool) -> Self {
        Proof {
            wants_adb,
            is_tried: true,
            is_new: true,
            ..Proof::default()
        }
    }

    /// For [`Self::look`].
    pub fn wants_adb(&self) -> bool {
        self.wants_adb && !self.is_done
    }

    /// `has_adb`: a computer talks with it since.
    pub fn look(&mut self, seen: Seen, has_adb: bool, now: Instant) -> Says {
        let passed = self.looked.replace(now).map(|before| now - before);
        match seen {
            // it goes on where it was
            Seen::Asleep => Says::Nothing,
            Seen::Nobody => self.nobody(now),
            Seen::Asked | Seen::Ready => {
                self.alone = None;
                let is_ready = seen == Seen::Ready && (has_adb || !self.wants_adb);
                self.computer(is_ready, now, passed.unwrap_or_default())
            }
        }
    }

    /// From here on it may be another computer. Also when USB was let go and taken again: that waits for the computer, so nobody was looking.
    pub fn another(&mut self) {
        (self.is_done, self.waited) = (false, Duration::ZERO);
        // nobody knows whether that one will
        self.wants_adb = false;
        self.ready = None;
    }

    fn nobody(&mut self, now: Instant) -> Says {
        self.ready = None;
        let alone = now - *self.alone.get_or_insert(now);
        if alone >= ANOTHER {
            self.another();
        }
        let holds = if self.is_new { PROVEN } else { CALM };
        if self.is_tried && alone >= holds {
            return self.survived();
        }
        Says::Nothing
    }

    fn computer(&mut self, is_ready: bool, now: Instant, passed: Duration) -> Says {
        if self.is_done {
            return Says::Nothing;
        }
        self.is_new = false;
        if !self.is_tried {
            self.is_tried = true;
            return Says::Begins;
        }
        if !is_ready {
            self.ready = None;
            self.waited += passed;
            self.is_done = self.waited >= PATIENCE;
            return if self.is_done {
                Says::Fails
            } else {
                Says::Nothing
            };
        }
        let since = *self.ready.get_or_insert(now);
        self.is_done = now - since >= PROVEN;
        if self.is_done {
            self.survived()
        } else {
            Says::Nothing
        }
    }

    fn survived(&mut self) -> Says {
        (self.is_tried, self.is_new) = (false, false);
        Says::Survived
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usb_that_was_taken_again_has_to_show_it_anew() {
        let (mut proof, begun) = (Proof::added(true), Instant::now());
        let look = |proof: &mut Proof, at: u64| {
            proof.look(Seen::Ready, true, begun + Duration::from_secs(at))
        };
        assert_eq!(look(&mut proof, 0), Says::Nothing);
        assert_eq!(look(&mut proof, 20), Says::Survived);
        assert_eq!(look(&mut proof, 30), Says::Nothing);
        proof.another();
        assert!(!proof.wants_adb());
        assert_eq!(look(&mut proof, 40), Says::Begins);
        assert_eq!(look(&mut proof, 41), Says::Nothing);
        assert_eq!(look(&mut proof, 61), Says::Survived);
    }

    /// One look a second.
    fn says(proof: Proof, all: &[(Seen, u64)]) -> Vec<(u64, Says)> {
        says_with(proof, all, u64::MAX)
    }

    /// `adb`: from this second on it is connected.
    fn says_with(mut proof: Proof, all: &[(Seen, u64)], adb: u64) -> Vec<(u64, Says)> {
        let (begun, mut at) = (Instant::now(), 0);
        let mut said = vec![];
        for (seen, seconds) in all {
            for _ in 0..*seconds {
                let what = proof.look(*seen, at >= adb, begun + Duration::from_secs(at));
                if what != Says::Nothing {
                    said.push((at, what));
                }
                at += 1;
            }
        }
        said
    }

    /// The try of the adding is held until the link was up for a while, or until it is clear that no computer is there.
    #[test]
    fn the_first_try_is_held_until_the_link_was_up() {
        let said = says(Proof::added(false), &[(Seen::Asked, 3), (Seen::Ready, 100)]);
        assert_eq!(said, [(23, Says::Survived)]);
        let said = says(
            Proof::added(false),
            &[(Seen::Nobody, 5000), (Seen::Ready, 100)],
        );
        let is = [
            (20, Says::Survived),
            (5000, Says::Begins),
            (5021, Says::Survived),
        ];
        assert_eq!(said, is);
    }

    #[test]
    fn a_computer_that_does_not_take_it() {
        let said = says(Proof::added(false), &[(Seen::Asked, 100)]);
        assert_eq!(said, [(60, Says::Fails)]);
    }

    /// Set up is not enough: the other parts have to work beside it.
    #[test]
    fn adb_has_to_come_back() {
        let all = [(Seen::Ready, 100)];
        let said = says_with(Proof::added(true), &all, 5);
        assert_eq!(said, [(25, Says::Survived)]);
        assert_eq!(says(Proof::added(true), &all), [(60, Says::Fails)]);
        // the cable was changed to a computer that may have none
        let all = [(Seen::Ready, 3), (Seen::Nobody, 6), (Seen::Ready, 90)];
        let last = says(Proof::added(true), &all).pop();
        assert_eq!(last.unwrap().1, Says::Survived);
    }

    #[test]
    fn a_cable_that_comes_and_goes_is_no_failure() {
        let all = [(Seen::Asked, 2), (Seen::Nobody, 500), (Seen::Asked, 2)];
        let is = [(0, Says::Begins), (5, Says::Survived), (502, Says::Begins)];
        assert_eq!(says(Proof::default(), &all), is);
        // but one with a bad cable does not get more time
        let bad = [(Seen::Asked, 25), (Seen::Nobody, 2)].repeat(4);
        let said = says(Proof::added(false), &bad);
        assert_eq!(said.last().unwrap().1, Says::Fails);
        assert!(said.last().unwrap().0 < 80, "{said:?}");
    }

    #[test]
    fn each_computer_shows_it_anew() {
        let all = [(Seen::Ready, 30), (Seen::Nobody, 10), (Seen::Asked, 70)];
        let is = [(20, Says::Survived), (40, Says::Begins), (100, Says::Fails)];
        assert_eq!(says(Proof::added(false), &all), is);
        // the same one after its sleep is the same one
        let all = [(Seen::Ready, 30), (Seen::Asleep, 900), (Seen::Ready, 30)];
        assert_eq!(says(Proof::added(false), &all), [(20, Says::Survived)]);
    }
}
