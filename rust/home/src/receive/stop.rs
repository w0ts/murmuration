//! "Stop Analog?" after Back was held over its picture, when nobody can say for sure that its aircraft is on the ground. The
//! receiver is not touched: Back or Cancel leads to the same picture at once. Around the question it stays free.

use home_ui::{Canvas, Key};

use super::{Receive, Turn};
use crate::ask_bar;
use crate::home::Place;
use crate::kit::TEXT;

/// It says it every 2 s
const FRESH_MS: i64 = 5_000;
/// The clock is the same for all; more than this is a dead program's
const AHEAD_MS: i64 = 1_000;
/// A picture that has only just gone may come back
const GONE_MS: i64 = 30_000;
/// And one for which nobody asks: a drone may be out of range, or on its way home
const LANDED_MS: i64 = 600_000;

fn within(at: Option<i64>, now: i64, ms: i64) -> bool {
    at.is_some_and(|at| now - at < ms)
}

impl Receive {
    /// The receiver itself has just said that there is nothing in the air, or nothing at all
    pub fn is_safe_to_stop(&mut self, t: &mut Turn) -> bool {
        self.said_look(t);
        self.is_fresh(t.a.now) && self.said.armed.map_or_else(|| self.has_nothing() && !within(self.picture_at, t.a.now, GONE_MS), |armed| !armed)
    }

    /// No picture that a scan could take away, nor one that may come back. Nobody is asked
    pub fn may_scan_by_itself(&mut self, t: &mut Turn) -> bool {
        self.said_look(t);
        self.is_fresh(t.a.now) && self.said.armed != Some(true) && self.has_nothing() && !self.may_come_back(t.a.now) && !self.in_flight(t)
    }

    /// Not without a word, with an old one, or a dead program's
    fn is_fresh(&self, now: i64) -> bool {
        self.said.at.is_some_and(|at| (now - FRESH_MS..=now + AHEAD_MS).contains(&at))
    }

    fn has_nothing(&self) -> bool {
        self.said.picture == Some(false) && self.said.signal.unwrap_or(0) == 0
    }

    /// There was a picture on this channel not long ago, also before the receiver was started again
    pub fn was_lost(&self, now: i64) -> bool {
        let gone = if self.said.armed == Some(false) { GONE_MS } else { LANDED_MS };
        let there = self.picture_of.as_ref().filter(|(source, channel, _)| (source, channel) == (&self.running.source, &self.running.channel));
        within(self.picture_at.max(there.map(|(_, _, at)| *at)), now, gone)
    }

    /// Or nobody knows whether there was one
    pub fn may_come_back(&self, now: i64) -> bool {
        self.was_lost(now) || within(self.unknown_at, now, LANDED_MS)
    }

    /// For the web page's buttons. A drone that has lost its video looks as if there were none: the last picture counts, on whatever
    /// channel and receiver, also when that one was stopped or started again
    pub(super) fn may_fly(&mut self, t: &mut Turn) -> bool {
        self.said_look(t);
        let now = t.a.now;
        if self.receives() || self.still_ends() {
            if !self.is_fresh(now) || self.said.armed == Some(true) {
                return true;
            }
            if !self.has_nothing() {
                return self.said.armed != Some(false);
            }
        }
        let gone = if self.last_armed == Some(false) { GONE_MS } else { LANDED_MS };
        within(self.picture_at.max(self.picture_of.as_ref().map(|(_, _, at)| *at)), now, gone) || within(self.unknown_at, now, LANDED_MS)
    }

    /// It has ended by itself, or a DJI aircraft is armed: then nothing is stopped any more
    pub fn stop_ask_tick(&self, t: &mut Turn) {
        if !matches!(t.a.place, Place::Stop | Place::Hold) {
            return;
        }
        if !self.receives() {
            t.go(Place::Home, 0);
        } else if self.in_flight(t) {
            t.go(Place::Live, 0);
        }
    }

    pub fn stop_ask_key(&mut self, t: &mut Turn, sel: &mut i32, key: Key) {
        match key {
            Key::Left => *sel = 0,
            Key::Right => *sel = 1,
            Key::Ok if *sel == 1 => {
                t.go(Place::Home, 0);
                self.stop(t);
            }
            Key::Ok | Key::Back => t.go(Place::Live, 0),
            _ => {}
        }
    }

    pub fn stop_ask_draw(&self, c: &mut impl Canvas, sel: i32) {
        let title = format!("Stop {}?", self.stoppable().source.about().name);
        ask_bar::draw(c, &title, TEXT, "Drone may be flying", ["Cancel", "Stop"], sel);
    }
}
