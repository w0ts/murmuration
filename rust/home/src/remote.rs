//! The goggles' buttons from the web page. Its presses are never made to look like those of the real buttons: they come in here, and
//! so Home knows whose each is.
//!
//! - only what is listed here may be done by one, whatever page is open. Not: Restart, Power off, updates, rescue, formatting,
//!   deleting, anything about a DJI drone's link, and saying that a drone is disarmed or on the ground
//! - nothing while a drone is connected, armed, lost or not known (app/src/remote.rs asks before each press)
//! - the page says again and again what is held. When it does not, it is let go

use std::collections::VecDeque;

use home_ui::{Key, HEIGHT, WIDTH};

use crate::channels::Source;
use crate::home::{Home, Place, Typed, Wish};
use crate::{recordings, web};

/// The page says it every 200 ms
const LET_GO_MS: i64 = 700;
/// Home stood still: nobody means this press any more
const LATE_MS: i64 = 1000;
/// So long after a press Home looks more often for the next one
const AWAKE_MS: i64 = 4000;
const LOOK_MS: i32 = 20;
/// What a press has begun, such as a tile that opens when it is let go, comes this much later
const AFTER_MS: i64 = 1500;
/// As the goggles' own Back
const EXIT_MS: i64 = 900;
const WAITING: usize = 8;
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
}

impl Said {
    /// A row up or down, and where the mouse or the finger is. It is never held
    pub fn scroll(&self) -> Option<(Key, Point)> {
        self.held.filter(|key| *key != Key::Ok).zip(self.point)
    }
}

/// `<who>`, `<n>` and the button, empty for none
pub fn parse<'t>(mut next: impl FnMut() -> Option<&'t str>) -> Option<Said> {
    let (who, n, held) = (next()?.parse().ok()?, next()?.parse().ok()?, next()?);
    let (name, point) = match held.split_once('@') {
        Some((name @ ("ok" | "up" | "down"), point)) => (name, Some(Point::parse(point)?)),
        _ => (held, None),
    };
    let held = if name.is_empty() { None } else { Some(KEYS.iter().find(|(key, _)| *key == name)?.1) };
    Some(Said { who, n, held, point })
}

#[derive(Debug, Default)]
pub struct Remote {
    who: u64,
    n: u64,
    /// The page's last word
    heard: i64,
    /// What it holds
    held: Option<Key>,
    /// Let go here while the page held it: no new press until the page lets go, too
    dropped: Option<Key>,
    /// Pressed, and when; or let go
    due: VecDeque<(Option<Key>, Option<Point>, i64)>,
    /// What is down here
    down: Option<Key>,
    point: Option<Point>,
    since: i64,
    exits: bool,
    /// The last press, or the end of it
    last: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    Press(Key),
    /// The page is gone, or did not say in time what it holds: a button that was down did nothing
    Lost,
}

impl Remote {
    pub fn hear(&mut self, said: Said, now: i64) {
        if said.who == self.who && said.n <= self.n {
            return; // overtaken
        }
        if said.who != self.who {
            self.let_go();
            self.dropped = None;
        }
        (self.who, self.n, self.heard) = (said.who, said.n, now);
        if said.held.is_some() && said.held == self.dropped {
            return;
        }
        self.dropped = None;
        if said.held == self.held || self.due.len() >= WAITING {
            return;
        }
        if self.held.is_some() {
            self.due.push_back((None, None, now));
        }
        if said.held.is_some() {
            self.due.push_back((said.held, said.point, now));
        }
        self.held = said.held;
    }

    /// Whether the page may scroll by a row now: at once or not at all. Not when the word is overtaken, or a button is down
    pub fn scrolls(&mut self, said: Said, now: i64) -> bool {
        let is_new = said.who != self.who || said.n > self.n;
        self.hear(Said { held: None, point: None, ..said }, now);
        is_new && self.due.is_empty() && self.down.is_none()
    }

    /// It has scrolled: what comes of it is the page's
    pub fn scrolled(&mut self, now: i64) {
        self.last = Some(now);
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
        let Some((what, point, at)) = self.due.pop_front() else {
            if self.down == Some(Key::Back) && !self.exits && now - self.since >= EXIT_MS {
                self.exits = true;
                return Step::Press(Key::Exit);
            }
            return Step::Nothing;
        };
        self.down = what.filter(|_| now - at <= LATE_MS);
        self.point = point;
        self.last = Some(now);
        (self.since, self.exits) = (now, false);
        self.down.map_or(Step::Nothing, Step::Press)
    }

    /// Where the mouse was for the last press. `None`: it was a button
    pub fn point(&self) -> Option<Point> {
        self.point
    }

    pub fn is_due(&self) -> bool {
        !self.due.is_empty()
    }

    /// What is pressed there, for the page that is open
    pub fn down(&self) -> Option<Key> {
        self.down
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

/// Whether this button may be pressed on this page at all. A question that must not be answered from afar is only left. `secret`: the
/// keyboard is open for a password or a name of the goggles
pub fn fits(place: Place, key: Key, secret: bool) -> bool {
    let is_question = matches!(
        place,
        Place::ClipDelete
            | Place::Delete
            | Place::Sure
            | Place::Power
            | Place::PlayAsk
            | Place::Stop
            | Place::Ground
            | Place::DjiAsk
            | Place::VtxAsk
            | Place::Dji
            | Place::DjiPair
            | Place::DjiSettings
            | Place::RadioDelete
            | Place::RadioKey
    );
    match key {
        Key::Back | Key::Exit => true,
        // not even to another answer: the wearer may be about to press OK
        _ => !secret && !is_question,
    }
}

/// Whether a press may do this. What is not here may not
pub fn may(h: &Home, place: Place, at: usize, wish: &Wish) -> bool {
    match wish {
        // where to, and what it looks like
        Wish::Go(..)
        | Wish::Enter(..)
        | Wish::Leave
        | Wish::Section(..)
        | Wish::Settings
        | Wish::About(_)
        | Wish::First
        | Wish::HomeAt(_)
        | Wish::Say(_)
        | Wish::Quiet
        | Wish::Redraw
        | Wish::Warn(_)
        | Wish::Edit(_)
        | Wish::Draft(_)
        | Wish::Called(_)
        | Wish::Lift(_)
        | Wish::OpenPart(_)
        | Wish::Service(_)
        | Wish::ShowLog(_)
        | Wish::OpenLog { .. }
        | Wish::Receiver(_)
        | Wish::PressTile
        | Wish::ShowPicture
        | Wish::Heard
        | Wish::LookAtCard
        | Wish::BarSay(_)
        | Wish::More
        | Wish::LeavePlayer
        | Wish::Replay
        | Wish::Remember(_)
        // also of a drone: its page is open on the goggles, and in the picture
        | Wish::Keep(_) => true,
        // receivers
        Wish::Start(craft) | Wish::Tune(craft) => craft.source != Source::Dji,
        Wish::Channels(source) | Wish::Scan(source) => *source != Source::Dji,
        Wish::StartAgain | Wish::ScanPicture | Wish::Adjust(..) => true,
        Wish::Card(wish) => matches!(
            wish,
            recordings::Wish::Play(_) | recordings::Wish::Open(_) | recordings::Wish::AskDelete(_) | recordings::Wish::Favourite(_) | recordings::Wish::Leave
        ),
        // the settings that the web page may change without the password
        Wish::Set(..) | Wish::KeepOsd(_) | Wish::Tones(_) | Wish::OwnLook(_) | Wish::Type { .. } | Wish::Ask { .. } => {
            let is_name = matches!(wish, Wish::Type { typed: Typed::Name | Typed::RadioName, .. });
            is_name || web::is_free(h, place, at, wish)
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "remote/tests.rs"]
mod tests;
