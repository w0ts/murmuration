//! The ring that turns round an icon of the top row while something starts. Only its place is drawn anew, and only while it is seen.

use home_pages::first;
use home_pages::home::Place;
use home_pages::icons::STEPS;

use crate::App;

/// 17 pictures a second, once round in 1.2 s
const STEP_MS: i64 = 60;
/// One that hangs does not keep Home busy, and the others have their own time
const LONGEST_MS: i64 = 60_000;

#[derive(Default)]
pub(crate) struct Ring {
    /// What starts, also when it is not seen, and since when
    since: Vec<(&'static str, i64)>,
    /// Those with a ring now
    pub(crate) of: Vec<&'static str>,
    pub(crate) at: i32,
}

impl App {
    /// Whether the top row is seen
    fn sees_tops(&self) -> bool {
        self.place == Place::Home
            && self.screen.is_some()
            && !self.is_covered_page()
            // core.display: Home was tapped away, and is still open
            && !self.places.root.join("run/display/popup.off").exists()
    }

    /// Every round, before the page is drawn
    pub(crate) fn ring_step(&mut self) {
        let since = |name| self.ring.since.iter().find(|(n, _)| *n == name).map_or(self.now, |(_, at)| *at);
        let all: Vec<_> = first::starting(&self.core.now, self.room.starts).into_iter().map(|name| (name, since(name))).collect();
        let mut of: Vec<_> = all.iter().filter(|(_, at)| self.now - at < LONGEST_MS).map(|(name, _)| *name).collect();
        if !of.is_empty() && !self.sees_tops() {
            of.clear();
        }
        let at = if of.is_empty() { 0 } else { (self.now / STEP_MS % i64::from(STEPS)) as i32 };
        self.dirty |= (&of, at) != (&self.ring.of, self.ring.at);
        self.ring = Ring { since: all, of, at };
    }

    /// Until its next picture, `wait` at most
    pub(crate) fn ring_wait(&self, wait: i32) -> i32 {
        if self.ring.of.is_empty() {
            return wait;
        }
        wait.min((STEP_MS - self.now.rem_euclid(STEP_MS)) as i32)
    }
}
