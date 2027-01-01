//! When the joystick goes to a drone that came on: once, and never against the user. A radio's link comes and goes, and the tile's mark
//! with it; the joystick must not go along each time. No clock, no pages.

use home_pages::fleet::Mark;

/// One that was not offered for so long comes on anew: a battery was changed, or the drone was switched off. A flickering link is back
/// within seconds
pub(crate) const SILENT_MS: i64 = 30_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Is {
    /// The joystick is still to go there
    Waits,
    /// It was there, or the user was busy on the first page
    Done,
    /// The user went away from there: not again while Home runs
    Left,
}

#[derive(Debug)]
struct Lead {
    mark: Mark,
    /// Offered last
    at: i64,
    is: Is,
}

#[derive(Debug, Default)]
pub(crate) struct Leads(Vec<Lead>);

impl Leads {
    /// Every round. `on`: by what those are known that are offered; `known`: whether a drone in the list has it
    pub(crate) fn see(&mut self, on: &[Mark], known: impl Fn(&Mark) -> bool, now: i64) {
        self.0.retain(|l| known(&l.mark));
        for mark in on {
            match self.0.iter_mut().find(|l| l.mark == *mark) {
                Some(l) => {
                    if l.is == Is::Done && now - l.at >= SILENT_MS {
                        l.is = Is::Waits;
                    }
                    l.at = now;
                }
                None => self.0.push(Lead { mark: *mark, at: now, is: Is::Waits }),
            }
        }
    }

    /// Offered now, and the joystick has not been there
    pub(crate) fn next(&self, now: i64) -> Option<Mark> {
        self.0.iter().find(|l| l.is == Is::Waits && l.at == now).map(|l| l.mark)
    }

    /// The joystick went to one of those that are offered now, or the user uses it: all of them had their turn
    pub(crate) fn done(&mut self, now: i64) {
        self.0.iter_mut().filter(|l| l.is == Is::Waits && now - l.at < SILENT_MS).for_each(|l| l.is = Is::Done);
    }

    /// The user went away from this one. Also while it flickers, and is not offered just then
    pub(crate) fn left(&mut self, mark: &Mark, now: i64) {
        self.0.iter_mut().filter(|l| l.mark == *mark && now - l.at < SILENT_MS).for_each(|l| l.is = Is::Left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Mark = Mark::Radio(*b"whoop\0\0\0\0\0");
    const B: Mark = Mark::Radio(*b"Merlin\0\0\0\0");

    fn see(leads: &mut Leads, on: &[Mark], now: i64) -> Option<Mark> {
        leads.see(on, |_| true, now);
        leads.next(now)
    }

    #[test]
    fn once_until_it_was_silent() {
        let mut l = Leads::default();
        assert_eq!(see(&mut l, &[A], 0), Some(A));
        l.done(0);
        // it flickers: every 6 s, for minutes
        assert!((1..40).all(|n| see(&mut l, &[], n * 6000 - 1000).is_none() && see(&mut l, &[A], n * 6000).is_none()));
        let last = 39 * 6000;
        assert_eq!(see(&mut l, &[A], last + SILENT_MS - 1), None);
        assert_eq!(see(&mut l, &[A], last + 2 * SILENT_MS - 1), Some(A));
    }

    #[test]
    fn never_back_to_one_that_was_left() {
        let mut l = Leads::default();
        see(&mut l, &[A], 0);
        l.done(0);
        // left while the link is away for a moment
        see(&mut l, &[], 5000);
        l.left(&A, 5000);
        assert_eq!([6000, 100_000, 10_000_000].map(|now| see(&mut l, &[A], now)), [None; 3]);
        // another one still has its turn, and the one that was left does not take it
        assert_eq!(see(&mut l, &[A, B], 10_000_100), Some(B));
        // no longer in the list of drones: forgotten
        l.see(&[], |mark| *mark == B, 10_000_200);
        assert_eq!(l.0.len(), 1);
    }

    #[test]
    fn it_waits_while_the_link_flickers() {
        let mut l = Leads::default();
        assert_eq!(see(&mut l, &[A], 0), Some(A));
        assert_eq!((see(&mut l, &[], 100), see(&mut l, &[A], 200)), (None, Some(A)));
        // it went off long ago, and the user pressed something since: that was not about this one
        see(&mut l, &[], 40_000);
        l.done(40_000);
        l.left(&A, 40_000);
        assert_eq!(see(&mut l, &[A], 40_100), Some(A));
    }
}
