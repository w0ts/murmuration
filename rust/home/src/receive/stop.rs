//! "Stop Analog?" after Back was held over its picture, or when something else is chosen on Home, only when its aircraft is armed: it protects
//! who flies. What is not known is not asked about, the receiver stops at once. The receiver is not touched: Back or Cancel
//! leads to the same picture at once. Around the question it stays free.

use home_ui::{Canvas, Key};

use super::{Doing, Receive, Turn};
use crate::armed::Is;
use crate::ask_bar;
use crate::auto_record::Backpack;
use crate::channels::Source;
use crate::fleet::Craft;
use crate::home::{Ground, Place, Wish};
use crate::kit::TEXT;

/// The question of a browser does not stay longer over the picture of who flies
const ASKS_MS: i64 = 10_000;

impl Receive {
    /// Its drone is surely armed, as far as it is known now: Back held asks first
    pub fn is_armed(&mut self, t: &mut Turn) -> bool {
        self.said_look(t);
        self.said_armed(t.a.now)
    }

    /// As it was looked at last
    pub fn said_armed(&self, now: i64) -> bool {
        self.says_of_drone(now).armed()
    }

    /// Of the drone on the receiver that runs or starts
    pub fn says_of_drone(&self, now: i64) -> Is {
        let about = if matches!(self.doing, Doing::Starting { .. }) { &self.wanted } else { &self.running };
        if self.receives() || matches!(self.doing, Doing::Starting { .. }) {
            self.armed.says(about.source, &about.channel, now)
        } else {
            Is::NotKnown
        }
    }

    /// Some drone is, also one that no receiver of ours has
    pub fn any_armed(&self, now: i64) -> bool {
        self.said_armed(now) || self.armed.backpack == Backpack::On(Some(true))
    }

    /// Another receiver, drone or DJI is chosen while one runs, or fpvOS is to pair: whether the pilot is asked first. What would be refused anyway is not asked about.
    /// `then`: what the Yes goes on with
    pub fn asks_to_leave(&mut self, t: &mut Turn, craft: &Craft, then: Wish) -> bool {
        let is_there = craft.source == Source::Dji || (t.a.engine)(craft.source).is_some();
        // pairing leaves the drone also where its channel stays
        let is_the_same = self.runs(craft) && then != Wish::Pair;
        if !self.receives() || is_the_same || !is_there || self.refused(t, craft).is_some() {
            return false;
        }
        if !self.is_armed(t) || self.in_flight(t) {
            return false;
        }
        (self.stop_then, self.stop_asked_at) = (Some(then), t.a.now);
        t.go(Place::Stop, 0);
        true
    }

    /// It has ended by itself, or a DJI aircraft is armed: then nothing is stopped any more. But by a browser that is logged in
    pub fn stop_ask_tick(&mut self, t: &mut Turn) {
        if !matches!(t.a.place, Place::Stop | Place::Hold) {
            (self.page_asks, self.stop_then) = (false, None);
            return;
        }
        if !self.receives() {
            t.go(Place::Home, 0);
            return;
        }
        let flies = self.in_flight(t);
        let is_over = self.page_asks && t.a.place == Place::Stop && t.a.now - self.stop_asked_at > ASKS_MS;
        if flies && !self.page_asks || is_over && (flies || self.said_armed(t.a.now)) {
            t.go(Place::Live, 0);
        }
    }

    /// What was chosen instead, with the Yes: that is to be started now, and ends the one that runs
    pub fn stop_ask_key(&mut self, t: &mut Turn, sel: &mut i32, key: Key) -> Option<Wish> {
        match key {
            Key::Left => *sel = 0,
            Key::Right => *sel = 1,
            // the wearer's Yes to a browser's question
            Key::Ok if self.in_flight(t) && !self.page_asks => t.go(Place::Live, 0),
            Key::Ok if *sel == 1 => {
                t.go(Place::Home, 0);
                let then = self.stop_then.take();
                if then.is_none() {
                    self.stop(t);
                }
                return then;
            }
            Key::Ok | Key::Back => t.go(Place::Live, 0),
            _ => {}
        }
        None
    }

    /// Why it asks, as things are now: it may have been disarmed since. `djis`: DJI's link says "armed"
    pub fn why_it_asks(&self, djis: bool, now: i64) -> &'static str {
        let is_unknown = self.dji.armed.is_none() && matches!(self.dji.ground(0), Ground::Unknown | Ground::Linked);
        if djis || self.dji.armed == Some(true) || self.said_armed(now) {
            "Drone armed"
        } else if self.page_asks && is_unknown {
            "DJI drone status unknown"
        } else {
            ""
        }
    }

    pub fn stop_ask_draw(&self, c: &mut impl Canvas, sel: i32, why: &str) {
        let title = format!("Stop {}?", self.stoppable().receiver());
        ask_bar::draw(c, &title, TEXT, why, ["Cancel", "Stop"], sel);
    }
}
