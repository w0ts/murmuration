//! How much is said. What goes to all is the slowest on the air, and everybody has to listen: so there is at most one in a second,
//! however many ask. Quiet, while a receiver runs or an aircraft is there or may be: only what somebody asks for, to that one alone,
//! and little of it.

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

/// Between two that go to all (RFC 6762, 6).
const APART: Duration = Duration::from_secs(1);
const APART_QUIET: Duration = Duration::from_secs(10);
/// To one device each, in a second, all devices together.
const ALONE: u32 = 10;
const ALONE_QUIET: u32 = 3;
const SECOND: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Pace {
    to_all: Option<Instant>,
    alone: Count,
    /// Against those who want our names. Apart: nobody keeps us from it with other questions.
    defence: Count,
    /// Who got the last answer alone.
    last: Option<(Ipv4Addr, Vec<u8>, Instant)>,
}

/// Since when, and how many.
#[derive(Default)]
struct Count(Option<(Instant, u32)>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    All,
    One,
    Not,
}

impl Count {
    fn one_more(&mut self, now: Instant, is_quiet: bool) -> bool {
        let most = if is_quiet { ALONE_QUIET } else { ALONE };
        let open = self.0.filter(|(since, _)| now < *since + SECOND);
        let (since, count) = open.unwrap_or((now, 0));
        self.0 = Some((since, count + u32::from(count < most)));
        count < most
    }
}

impl Pace {
    /// Whether something may go to all now. Then it counts as said.
    pub fn may_all(&mut self, now: Instant, is_quiet: bool) -> bool {
        let apart = if is_quiet { APART_QUIET } else { APART };
        if self.to_all.is_some_and(|at| now < at + apart) {
            return false;
        }
        self.said(now);
        true
    }

    /// Something went to all that could not wait.
    pub fn said(&mut self, now: Instant) {
        self.to_all = Some(now);
    }

    /// Whether something may go to one device now. Then it counts as said.
    pub fn alone(&mut self, now: Instant, is_quiet: bool) -> bool {
        self.alone.one_more(now, is_quiet)
    }

    /// The same for an answer that keeps a name.
    pub fn defends(&mut self, now: Instant, is_quiet: bool) -> bool {
        self.defence.one_more(now, is_quiet)
    }

    /// An answer that is meant for all. `is_sure`: one device alone hears it as if it went to all.
    pub fn answer(
        &mut self,
        (who, message): (Ipv4Addr, &[u8]),
        is_sure: bool,
        defends: bool,
        now: Instant,
        is_quiet: bool,
    ) -> Way {
        let is_last =
            |(w, m, at): &(_, Vec<u8>, _)| *w == who && m == message && now < *at + APART_QUIET;
        // who asks once more did not hear it
        let needs_all = !is_quiet || !is_sure || self.last.as_ref().is_some_and(is_last);
        if needs_all && self.may_all(now, is_quiet) {
            return Way::All;
        }
        let may = if defends {
            self.defends(now, is_quiet)
        } else {
            self.alone(now, is_quiet)
        };
        if !may {
            return Way::Not;
        }
        self.last = Some((who, message.into(), now));
        Way::One
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 30);

    #[test]
    fn a_flood_of_questions_makes_no_flood_of_answers() {
        let start = Instant::now();
        // a question each 10 ms, for a minute
        let said = |is_quiet| {
            let mut pace = Pace::default();
            let mut said = (0, 0);
            for step in 0..6000 {
                let now = start + Duration::from_millis(10) * step;
                match pace.answer((PHONE, b"here"), true, false, now, is_quiet) {
                    Way::All => said.0 += 1,
                    Way::One => said.1 += 1,
                    Way::Not => {}
                }
            }
            said
        };
        assert_eq!(said(false), (60, 600));
        assert_eq!(said(true), (6, 180));
    }

    #[test]
    fn quiet_means_one_answer_to_who_asked() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut pace = Pace::default();
        let mut ask =
            |who, message: &[u8], sure, at| pace.answer((who, message), sure, false, at, true);
        assert_eq!(ask(PHONE, b"here", true, at(0)), Way::One);
        assert_eq!(ask(PHONE, b"other", true, at(1)), Way::One);
        assert_eq!(ask(PHONE, b"other", true, at(2)), Way::All, "not heard");
        assert_eq!(ask(PHONE, b"other", true, at(3)), Way::One);
        assert_eq!(ask(PHONE, b"other", true, at(20)), Way::One, "asked anew");
        // nothing but to all is sure to arrive
        assert_eq!(ask(PHONE, b"here", false, at(40)), Way::All);
        assert_eq!(ask(PHONE, b"here", false, at(41)), Way::One);
    }

    #[test]
    fn a_name_is_kept_during_a_flood() {
        let now = Instant::now();
        let mut pace = Pace::default();
        while pace.answer((PHONE, b"here"), true, false, now, true) != Way::Not {}
        assert_eq!(
            pace.answer((PHONE, b"mine"), true, true, now, true),
            Way::One
        );
    }
}
