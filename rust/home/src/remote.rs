//! The goggles' buttons from the web page. Its presses are never made to look like those of the real buttons: they come in here, and
//! so Home knows whose each is.
//!
//! - they do on every page what the real ones do there: who may press is asked by the web server (os/plugins/airdrop/src/serve.rs)
//! - of a guest nothing while a drone is connected, armed, lost or not known (app/src/remote.rs asks before each press). Who is logged in,
//!   or on the cable, presses always
//! - the page says again and again what is held. When it does not, it is let go

use std::collections::VecDeque;

use home_ui::{Key, HEIGHT, WIDTH};

use crate::home::{Home, Place, Typed, Wish};
use crate::services::{BROWSER, FIREWALL, GOGGLES, NETWORK};
use crate::web;

/// The page says it every 200 ms
const LET_GO_MS: i64 = 700;
/// Home stood still, or the line did: nobody means this press any more
const LATE_MS: i64 = 1000;
/// So long after a press Home looks more often for the next one
const AWAKE_MS: i64 = 4000;
const LOOK_MS: i32 = 20;
/// What a press has begun, such as a tile that opens when it is let go, comes this much later
const AFTER_MS: i64 = 1500;
/// As the goggles' own Back
const EXIT_MS: i64 = 900;
/// So many words before the newest one
const EARLIER: usize = 8;
/// Each of them may let go of one button and press another: room for two full words
const WAITING: usize = 4 * (EARLIER + 1);
/// So many browsers are remembered
const OTHERS: usize = 8;
const KEYS: [(&str, Key); 6] = [("up", Key::Up), ("down", Key::Down), ("left", Key::Left), ("right", Key::Right), ("ok", Key::Ok), ("back", Key::Back)];

/// Where the mouse points, on the goggles' whole screen, and the page that was in the picture then ([`crate::spots`])
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
    pub page: i64,
}

impl Point {
    /// `<x>,<y>,<page>`
    fn parse(text: &str) -> Option<Self> {
        let mut all = text.split(',');
        let (x, y, page) = (all.next()?.parse().ok()?, all.next()?.parse().ok()?, all.next()?.parse().ok()?);
        let is_on_it = (0..WIDTH).contains(&x) && (0..HEIGHT).contains(&y);
        (is_on_it && all.next().is_none()).then_some(Self { x, y, page })
    }
}

/// What the page says: who it is, the number of this word, and what is held
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Said {
    pub who: u64,
    pub n: u64,
    pub held: Option<Key>,
    /// It is the mouse that presses, or scrolls
    pub point: Option<Point>,
    /// Of a button: the page that was in the picture then
    pub page: Option<i64>,
    /// When it was pressed there, by our clock: the page has it from our answers. `None`: it does not say
    pub at: Option<i64>,
    /// Its browser is logged in, or on the cable. The web server says so with each request, never the page
    pub known: bool,
}

impl Said {
    /// A row up or down, and where the mouse or the finger is. It is never held
    pub fn scroll(&self) -> Option<(Key, Point)> {
        self.held.filter(|key| *key != Key::Ok).zip(self.point)
    }

    /// It may have been on its way for long. Whatever the page says, it is a time that has been
    pub fn when(&self, now: i64) -> i64 {
        self.at.map_or(now, |at| at.clamp(0, now.max(0)))
    }
}

/// `<who>`, `<n>` and the button, empty for none. Then in a line each `<n> <button>`: the words before that no answer has come to, the
/// oldest first. `<n>,<at>` says when it was pressed. The page does not wait for one, and so a word may be overtaken by the next. All of them, the newest last
pub fn parse<'t>(mut next: impl FnMut() -> Option<&'t str>) -> Option<Vec<Said>> {
    let who = next()?.parse().ok()?;
    let newest = word(who, next()?, next()?)?;
    let mut all = Vec::new();
    while let Some(line) = next() {
        let (n, held) = line.split_once(' ')?;
        // a row is scrolled at once or not at all
        let earlier = word(who, n, held).filter(|s| s.scroll().is_none() && s.n < newest.n)?;
        if all.len() == EARLIER {
            return None;
        }
        all.push(earlier);
    }
    all.push(newest);
    Some(all)
}

/// The button: `right#<page>`, or `ok@<x>,<y>,<page>` of the mouse
fn word(who: u64, n: &str, held: &str) -> Option<Said> {
    let (n, at) = match n.split_once(',') {
        Some((n, at)) => (n, Some(at.parse().ok()?)),
        None => (n, None),
    };
    let n = n.parse().ok()?;
    let (name, point, page) = match (held.split_once('@'), held.split_once('#')) {
        (Some((name @ ("ok" | "up" | "down"), point)), _) => (name, Some(Point::parse(point)?), None),
        (None, Some((name, page))) if !name.is_empty() => (name, None, Some(page.parse().ok()?)),
        _ => (held, None, None),
    };
    let held = if name.is_empty() { None } else { Some(KEYS.iter().find(|(key, _)| *key == name)?.1) };
    Some(Said { who, n, held, point, page, at, known: false })
}

#[derive(Debug, Default)]
pub struct Remote {
    who: u64,
    n: u64,
    /// Whether that one is logged in, or on the cable
    asks_known: bool,
    /// Whether the one was whose press is down here, or was last: with that right it goes on, whoever has spoken since
    acts_known: bool,
    /// The last words of the browsers before this one: two may press in turn, and none is done twice
    others: VecDeque<(u64, u64)>,
    /// The page's last word
    heard: i64,
    /// What it holds
    held: Option<Key>,
    /// Let go here while the page held it: no new press until the page lets go, too
    dropped: Option<Key>,
    /// The words that were refused last, from the first press on
    refused: Option<(u64, u64)>,
    /// Pressed, and when; or let go
    due: VecDeque<(Said, i64)>,
    /// What is down here
    down: Option<Key>,
    /// The word that it came with
    last_said: Option<Said>,
    since: i64,
    exits: bool,
    /// The last press, or the end of it
    last: Option<i64>,
    /// How many there were
    presses: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    Press(Key),
    /// The page is gone, or did not say in time what it holds: a button that was down did nothing
    Lost,
}

impl Remote {
    pub fn is_new(&self, said: &Said) -> bool {
        let last = if said.who == self.who { Some(self.n) } else { self.others.iter().find(|(who, _)| *who == said.who).map(|(_, n)| *n) };
        last.is_none_or(|n| said.n > n)
    }

    /// It comes from another browser than the last press, and presses nothing, or nothing new
    pub fn is_an_onlooker(&self, all: &[Said]) -> bool {
        (self.last.is_some() || self.is_due()) && all.iter().all(|s| s.who != self.who && (s.held.is_none() || !self.is_new(s)))
    }

    /// Whether the browser that has pressed last is logged in, or on the cable
    pub fn asks_known(&self) -> bool {
        self.asks_known
    }

    /// The same of the press that is down, or was last
    pub fn acts_known(&self) -> bool {
        self.acts_known
    }

    /// The same of the press that comes next, or goes on
    pub fn next_known(&self) -> bool {
        self.due.front().map_or(self.acts_known, |(said, _)| said.known)
    }

    /// Another browser, or the same one with another right
    fn is_another(&self, said: &Said) -> bool {
        said.who != self.who || said.known != self.asks_known
    }

    fn turns_to(&mut self, said: &Said) {
        if said.who != self.who {
            self.others.retain(|(who, _)| *who != said.who);
            self.others.push_front((self.who, self.n));
            self.others.truncate(OTHERS);
        }
        (self.who, self.n, self.asks_known) = (said.who, said.n, said.known);
    }

    /// Whether a press among them was meant for another page than this one. Not one that is only said again
    pub fn misses(&self, all: &[Said], is_there: impl Fn(&Said) -> bool) -> bool {
        let mut held = self.held;
        all.iter().filter(|s| self.is_new(s)).any(|s| {
            let is_change = std::mem::replace(&mut held, s.held) != s.held;
            is_change && s.held.is_some() && !is_there(s)
        })
    }

    /// Whether nothing among them may count, though something is pressed: the later ones were meant for what the earlier lead to, and one of
    /// these was pressed or let go too long ago, or was refused and the page did not know it yet. A button that is held on may be old: that
    /// is no change
    pub fn is_late(&self, all: &[Said], now: i64) -> bool {
        let ours = |s: &&Said| s.who == self.who;
        let mut held = all.last().filter(ours).and(self.held.or(self.dropped));
        let is_change = |s: &&Said| std::mem::replace(&mut held, s.held) != s.held;
        let changes: Vec<_> = all.iter().filter(|s| self.is_new(s)).filter(is_change).collect();
        let is_old = changes.iter().any(|s| now - s.when(now) > LATE_MS);
        changes.iter().any(|s| s.held.is_some()) && (is_old || self.is_refused(all).is_some())
    }

    /// Since which word, if they still have one that was refused: no answer to it has come there
    fn is_refused(&self, all: &[Said]) -> Option<u64> {
        let (first, last) = self.refused?;
        all.iter().any(|s| s.who == self.who && s.held.is_some() && (first..=last).contains(&s.n)).then_some(first)
    }

    /// Now they do not count, nor when another request brings the same words later
    pub fn refuse(&mut self, all: &[Said]) {
        if let Some(said) = all.last().filter(|s| self.is_new(s)) {
            let first = self.is_refused(all).or_else(|| all.iter().find(|s| self.is_new(s) && s.held.is_some()).map(|s| s.n));
            self.refused = first.map(|first| (first, said.n));
            self.turns_to(said);
            (self.held, self.dropped) = (said.held, None);
        }
        self.let_go();
    }

    pub fn hear(&mut self, said: Said, now: i64) {
        if !self.is_new(&said) {
            return; // overtaken
        }
        if self.is_another(&said) {
            self.let_go();
            self.dropped = None;
        }
        self.turns_to(&said);
        self.heard = now;
        if said.held.is_some() && said.held == self.dropped {
            return;
        }
        self.dropped = None;
        if said.held == self.held || self.due.len() >= WAITING {
            return;
        }
        if self.held.is_some() {
            self.due.push_back((Said { held: None, point: None, page: None, ..said }, now));
        }
        if said.held.is_some() {
            self.due.push_back((said, said.when(now)));
        }
        self.held = said.held;
    }

    /// Whether the page may scroll by a row now: at once or not at all. Not when the word is overtaken, or a button is down
    pub fn scrolls(&mut self, said: Said, now: i64) -> bool {
        let is_new = self.is_new(&said);
        self.hear(Said { held: None, point: None, page: None, ..said }, now);
        is_new && now - said.when(now) <= LATE_MS && self.due.is_empty() && self.down.is_none()
    }

    /// It has scrolled: what comes of it is the page's
    pub fn scrolled(&mut self, now: i64) {
        (self.last, self.acts_known) = (Some(now), self.asks_known);
    }

    /// Nothing is held, and nothing is still to come
    pub fn let_go(&mut self) {
        self.due.clear();
        self.dropped = self.held.or(self.dropped);
        (self.held, self.down) = (None, None);
    }

    /// A real button was pressed: that one counts
    pub fn yields(&mut self) {
        self.let_go();
        self.last = None;
    }

    /// The next press, once a round. What is down is in `down`
    pub fn step(&mut self, now: i64) -> Step {
        if now - self.heard > LET_GO_MS && (self.held.is_some() || self.down.is_some()) {
            self.let_go();
            return Step::Lost;
        }
        let Some((said, at)) = self.due.pop_front() else {
            if self.down == Some(Key::Back) && !self.exits && now - self.since >= EXIT_MS {
                self.exits = true;
                return Step::Press(Key::Exit);
            }
            return Step::Nothing;
        };
        if said.held.is_some() && now - at > LATE_MS {
            // what was pressed after it was meant for where it leads
            self.let_go();
            return Step::Nothing;
        }
        self.down = said.held;
        self.last_said = Some(said);
        (self.last, self.acts_known) = (Some(now), said.known);
        self.presses += u64::from(self.down.is_some());
        (self.since, self.exits) = (now, false);
        self.down.map_or(Step::Nothing, Step::Press)
    }

    /// Where the mouse was for the last press. `None`: it was a button
    pub fn point(&self) -> Option<Point> {
        self.last_said?.point
    }

    /// The page that it was meant for. `None`: the browser had none in its picture, or it was the mouse
    pub fn page(&self) -> Option<i64> {
        self.last_said?.page
    }

    /// The number of the press that is down, or was last. While a button is held it is the same one
    pub fn press(&self) -> u64 {
        self.presses
    }

    pub fn is_due(&self) -> bool {
        !self.due.is_empty()
    }

    /// What is pressed there, for the page that is open
    pub fn down(&self) -> Option<Key> {
        self.down
    }

    /// Whether the page itself has let go of the last one: not when it is gone, or a real button has ended it
    pub fn was_let_go(&self) -> bool {
        self.down.is_none() && self.last_said.is_some_and(|said| said.held.is_none())
    }

    /// Whether what happens now comes from a press of the page
    pub fn acts(&self, now: i64) -> bool {
        self.down.is_some() || self.last.is_some_and(|at| now - at <= AFTER_MS)
    }

    /// The buttons may be waited for so long, `most` at most
    pub fn wait(&self, now: i64, most: i32) -> i32 {
        let is_awake = self.down.is_some() || self.last.is_some_and(|at| now - at <= AWAKE_MS);
        match (self.due.is_empty(), is_awake) {
            (false, _) => 1,
            (true, true) => most.min(LOOK_MS),
            (true, false) => most,
        }
    }
}

fn is_way(id: &str) -> bool {
    [NETWORK, BROWSER, FIREWALL].contains(&id)
}

/// As [`cuts`], of a text that was typed
pub fn cuts_typed(h: &Home, at: usize, typed: Typed, key: &str) -> Option<String> {
    let id = match typed {
        Typed::Service => &h.services.list.get(at).filter(|s| is_way(&s.id))?.id,
        Typed::Goggles => NETWORK,
        // the browser has to log in again with it, and it is the hotspot's password, too
        Typed::User | Typed::Password => GOGGLES,
        Typed::Name | Typed::RadioName | Typed::Part(_) => return None,
    };
    Some(format!("{id} typed {key}"))
}

/// What of the connection to the page this ends, or may end. `None`: nothing
pub fn cuts(h: &Home, place: Place, at: usize, wish: &Wish) -> Option<String> {
    let Wish::Ask { what, a, .. } = wish else { return None };
    let id = &h.services.list.get(at).filter(|_| place == Place::Service)?.id;
    let joins = *what == "press" && a.starts_with(web::JOINS);
    (is_way(id) && (matches!(*what, "off" | "set") || joins)).then(|| format!("{id} {what} {a}"))
}

#[cfg(test)]
#[path = "remote/tests.rs"]
mod tests;
