//! "Ignore" ends DJI's link (dji_off.rs has the rule): when the user is asked, and what the answer counts for.

use super::{About, Receive, Turn};
use crate::home::{Ground, Wish};
use crate::link::Stands;

/// After the end the loss is told within so long, or never
const TOLD_MS: i64 = 10_000;
const STAYS: &str = "Connected in background";
const ARMED: &str = "Drone armed: link stays";

/// What the app knows of the program that does it
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkEnd {
    /// The switch is on
    pub may: bool,
    /// DJI's radio is off because of us, or on its way back
    pub is_off: bool,
    /// The loss that follows was answered for, up to this number, and until when it may come
    good_for: Option<(i32, i64)>,
}

impl Receive {
    /// "Ignore" to a DJI drone that is linked
    pub(crate) fn ignore_dji(&mut self, t: &mut Turn) {
        let stands = self.stands(t);
        if !self.link_end.may || !t.is_djis() || self.link_end.is_off || stands.why != Ground::Linked || stands.losses.is_none() {
            t.say(STAYS);
        } else if self.in_flight(t) {
            t.say(ARMED);
        } else {
            // dji_tick may not have been there yet: its name is in the question
            self.dji = self.dji_now(t);
            self.ask_user(t, stands, About::EndLink);
        }
    }

    /// Whether the answer still has something to be about
    pub(super) fn may_go_on_ending(&self, t: &mut Turn, yes: bool) -> bool {
        let why = match self.stands(t).why {
            _ if !yes => STAYS,
            _ if self.in_flight(t) => ARMED,
            Ground::Linked => return true,
            Ground::Lost => "DJI drone connection lost",
            Ground::Unknown => "DJI drone status unknown",
            Ground::Free => "DJI drone disconnected",
        };
        t.say(why);
        false
    }

    pub(super) fn end_link(&mut self, t: &mut Turn, now: Stands) {
        let Some(losses) = now.losses else { return };
        self.link_end.good_for = Some((now.good_for(), t.a.now + TOLD_MS));
        t.wishes.push(Wish::EndLink(losses));
    }

    /// Nothing was ended: the next loss is one that nobody has answered for
    pub fn link_end_failed(&mut self) {
        self.link_end.good_for = None;
    }

    pub(super) fn link_end_tick(&mut self, t: &mut Turn) {
        let Some((good_for, until)) = self.link_end.good_for else { return };
        let lost = self.dji_now(t).lost.unwrap_or(0);
        if (1..=good_for).contains(&lost) {
            self.keep_answer(t, lost);
            self.link_end.good_for = None;
        } else if self.link_end.is_off {
            self.link_end.good_for = Some((good_for, t.a.now + TOLD_MS));
        } else if t.a.now >= until {
            self.link_end.good_for = None;
        }
    }
}
