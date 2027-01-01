//! What lies where on the page that is on the screen, for the mouse in a browser: written down while it is drawn, so it is never another
//! page than the one that is seen.

use std::hash::{DefaultHasher, Hash, Hasher};

use crate::home::Place;
use crate::kit::Area;

/// The line of the list of sections. A page's rows are line 0
pub const SECTIONS: u8 = 1;
/// The setting above the recordings
pub const SETTING: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub area: Area,
    pub line: u8,
    pub at: usize,
    what: u64,
}

impl Spot {
    pub fn new(area: Area, line: u8, at: usize, what: &str) -> Self {
        let mut hash = DefaultHasher::new();
        what.hash(&mut hash);
        Self { area, line, at, what: hash.finish() }
    }
}

/// Which page it is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub place: Place,
    pub at: usize,
    /// Home is on the screen, and nothing lies over the page
    pub is_open: bool,
    /// A service has a question on its page: another page than before, also while that is not drawn yet
    pub asks: bool,
}

#[derive(Debug, Default)]
pub struct Spots {
    all: Vec<Spot>,
    seen: Option<Seen>,
    page: i64,
    /// The first number of this place: its rows have moved since
    first: i64,
}

impl Spots {
    /// Its number: another one for each page, also after Home has started again
    pub fn page(&self) -> i64 {
        self.page
    }

    /// Whether that was this place, whatever its rows were
    pub fn has(&self, page: i64) -> bool {
        (self.first..=self.page).contains(&page)
    }

    /// What was drawn. `None`: nothing was, and it is as before
    pub fn say(&mut self, seen: Seen, drawn: Option<Vec<Spot>>, now: i64) {
        let new = drawn.filter(|all| *all != self.all);
        if new.is_none() && self.seen == Some(seen) {
            return;
        }
        if let Some(all) = new {
            self.all = all;
        }
        self.page = now.max(self.page + 1);
        if self.seen.replace(seen) != Some(seen) {
            self.first = self.page;
        }
    }

    /// The last one that was drawn is on top
    pub fn under(&self, x: i32, y: i32) -> Option<Spot> {
        let is_in = |a: &Area| (a.x..a.x + a.w).contains(&x) && (a.y..a.y + a.h).contains(&y);
        self.all.iter().rev().find(|s| is_in(&s.area)).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::area;

    /// Rows that move are the same page for scrolling, another page is not, nor is it when it comes back
    #[test]
    fn how_long_it_is_the_same_place() {
        let mut s = Spots::default();
        let seen = |place| Seen { place, at: 0, is_open: true, asks: false };
        let rows = |i| Some(vec![Spot::new(area(0, 0, 9, 9), 0, i, "a")]);
        s.say(seen(Place::Receivers), rows(0), 100);
        s.say(seen(Place::Receivers), rows(1), 200);
        assert_eq!([99, 100, 150, 200, 201].map(|page| s.has(page)), [false, true, true, true, false]);
        s.say(seen(Place::Home), None, 300);
        assert_eq!([200, 300].map(|page| s.has(page)), [false, true]);
        s.say(seen(Place::Receivers), rows(1), 400);
        assert_eq!([200, 300, 400].map(|page| s.has(page)), [false, false, true]);
    }

    #[test]
    fn another_page_has_another_number() {
        let mut s = Spots::default();
        let row = |what: &str| Some(vec![Spot::new(area(10, 10, 20, 20), 0, 3, what)]);
        let seen = Seen { place: Place::Service, at: 0, is_open: true, asks: false };
        let mut say = |seen, drawn, now| {
            s.say(seen, drawn, now);
            s.page()
        };
        assert_eq!(say(seen, row("a"), 500), 500);
        assert_eq!((say(seen, row("a"), 600), say(seen, None, 700)), (500, 500), "only the focus moved");
        assert_eq!(say(seen, row("b"), 700), 700, "another one at the same place");
        assert_eq!(say(Seen { at: 1, ..seen }, None, 700), 701);
        assert_eq!(say(Seen { at: 1, is_open: false, ..seen }, None, 700), 702);
        assert_eq!(say(Seen { at: 1, is_open: false, asks: true, ..seen }, None, 700), 703);
    }

    #[test]
    fn what_lies_there() {
        let mut s = Spots::default();
        let (one, over) = (Spot::new(area(10, 10, 20, 20), 0, 3, "a"), Spot::new(area(20, 10, 20, 20), 1, 0, "b"));
        s.say(Seen { place: Place::Home, at: 0, is_open: true, asks: false }, Some(vec![one, over]), 1);
        assert_eq!((s.under(10, 10), s.under(29, 29), s.under(9, 10), s.under(40, 10)), (Some(one), Some(over), None, None));
    }
}
