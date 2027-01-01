//! The picture of a DJI aircraft comes first. Home lies over it, so the way back to it is never refused:
//!
//! Back on the first page, or DJI chosen, closes Home, whenever no receiver of ours runs. Only when it is sure that there is no DJI
//! aircraft, Back stays on the first page. Not known counts as "there is one". In flight no question about the radio stays on the
//! screen: it could only be answered with no.
//!
//! Nothing in here asks anything of the radio: it is DJI's already.

use home_radio::Phase;

use super::{About, Crash, Doing, Receive, Turn};
use crate::channels::Source;
use crate::fleet::Craft;
use crate::home::{Ground, Place, Wish};

/// As core.display's, quiet.h
const QUIET_MS: i64 = 1000;

/// `None`: Home was only just opened. Over an aircraft that was armed before, the user wants to see it
pub(super) type Was = Option<bool>;

impl Receive {
    /// A drone on DJI's link is armed
    pub fn in_flight(&self, t: &Turn) -> bool {
        t.radio.says_armed() || self.dji_now(t).armed == Some(true)
    }

    /// Why who has not logged in may only look: DJI's link says so, or the drone on the receiver is surely armed. Read this moment. The web
    /// server lets no guest's button through at all (os/plugins/airdrop/src/serve.rs)
    pub fn why_only_look(&mut self, t: &mut Turn) -> Option<&'static str> {
        // what the user has said of a loss was said in front of the goggles
        self.why_not(t, self.dji_now(t).screen_if_known()).or_else(|| self.is_armed(t).then_some("drone armed"))
    }

    /// Why it may not even change a plain setting, which touches neither the radio nor the picture of a receiver of ours: something is
    /// armed, or DJI's link has a drone, has lost an armed one, or says nothing any more beside one that was linked
    pub fn why_no_setting(&self, t: &Turn) -> Option<&'static str> {
        self.why_not(t, self.dji_now(t).screen_of_guest())
    }

    fn why_not(&self, t: &Turn, dji: Ground) -> Option<&'static str> {
        if self.in_flight(t) {
            return Some("drone armed");
        }
        match dji {
            Ground::Linked => Some("drone connected"),
            Ground::Lost => Some("drone lost while armed"),
            Ground::Unknown => Some("drone state unknown"),
            Ground::Free => None,
        }
    }

    /// The other channels beside the picture: no DJI drone is there, and that is known. The receiver's own drone: `says_of_drone`
    pub fn may_listen_beside(&self, t: &Turn) -> bool {
        !self.in_flight(t) && self.dji_now(t).screen_if_known() == Ground::Free
    }

    /// Linked, lost, armed, or nobody knows. A loss that the user has answered for counts, too: closing costs nothing
    fn may_be_there(&self, t: &Turn) -> bool {
        self.in_flight(t) || self.dji_now(t).ground(0) != Ground::Free
    }

    /// Out of the way. What was still to come by itself, a start or a question, does not. A scan or a look that has the radio is
    /// still to be ended
    pub(super) fn show_picture(&mut self, t: &mut Turn) {
        if self.doing != Doing::Running {
            self.running = Craft { source: Source::Dji, ..Craft::default() };
        }
        if !matches!(self.doing, Doing::Scanning | Doing::Looking) {
            self.doing = Doing::Running;
        }
        (self.resume, self.ask, self.crash, self.back) = (None, false, Crash::No, None);
        t.wishes.push(Wish::ShowPicture);
        t.go(Place::Live, 0);
    }

    /// A scan or a look has ended
    pub(crate) fn let_go(&mut self, t: &Turn) {
        let djis = t.a.place == Place::Live && self.running.source == Source::Dji;
        self.doing = if djis { Doing::Running } else { Doing::Idle };
    }

    /// Home was started again after it had hung: no page, and nothing starts by itself. A receiver goes on, or DJI's picture is there
    pub fn show_hidden(&mut self, t: &mut Turn) {
        // should the receiver be gone at once, Home opens, and is out of the way of an armed aircraft again
        self.was_armed = Some(false);
        if self.receives() || matches!(self.doing, Doing::Scanning | Doing::Looking) {
            self.resume = None;
            t.go(Place::Live, 0);
        } else {
            self.show_picture(t);
        }
    }

    /// Home opened by itself, not by the user. Whether an aircraft is armed already: then it must not come up over it. Armed later, it
    /// goes in the next round
    pub fn opened_by_itself(&mut self, t: &Turn) -> bool {
        self.was_armed = Some(false);
        self.in_flight(t)
    }

    /// The picture is free from now on. Somebody who wants it back presses Back more than once: the next ones must not open Home
    /// over it again
    pub fn flight_closed(&mut self, t: &Turn) {
        self.quiet_until = if self.in_flight(t) { t.a.now + QUIET_MS } else { 0 };
    }

    /// Back over the picture is not taken: Home was closed in flight less than a second ago
    pub fn flight_quiet(&self, t: &Turn) -> bool {
        t.a.now < self.quiet_until && self.in_flight(t)
    }

    /// Left over DJI's picture opens Settings, a whole page, only when no drone is there. core.display asks the same before it starts us;
    /// since then one can have come. Where nobody knows the user is asked: asks_for_settings()
    pub fn no_settings(&self, t: &Turn) -> bool {
        let stands = self.dji_now(t).screen(self.asking.answered, self.asking.unsure);
        !self.receives() && (self.in_flight(t) || !matches!(stands, Ground::Free | Ground::Unknown))
    }

    /// Back on the first page. Whether Home is out of the way
    pub fn flight_back(&mut self, t: &mut Turn) -> bool {
        let goes = !self.receives() && self.may_be_there(t);
        if goes {
            self.show_picture(t);
        }
        goes
    }

    /// DJI's link has the radio, and nothing is on its way that would take it: no request that is still to be taken back
    fn radio_is_djis(&self, t: &Turn) -> bool {
        let switch = t.radio.switch();
        let nobody_named = switch.phase() == Phase::Off || (switch.phase() == Phase::Failed && switch.target().is_none());
        nobody_named && t.radio.look(self.link(t), t.a.now).holder().is_none()
    }

    /// DJI chosen. Whether it had the radio, and Home is out of the way
    pub(super) fn flight_chosen(&mut self, t: &mut Turn) -> bool {
        let goes = !self.receives() && (self.radio_is_djis(t) || self.in_flight(t));
        if goes {
            self.show_picture(t);
        }
        goes
    }

    /// Questions about the radio, and a recording: not over an aircraft that is armed. The one before Settings: not over one that is there
    fn clear_the_way(&mut self, t: &mut Turn) {
        let place = t.a.place;
        let in_the_way = matches!(place, Place::Ground | Place::Failed | Place::PlayAsk | Place::Play | Place::Sure);
        let is_armed = self.in_flight(t);
        let is_settled = place == Place::Ground && matches!(self.asking.about, About::Settings(_)) && self.no_settings(t);
        if !in_the_way || self.receives() || !(is_armed || is_settled) {
            return;
        }
        match place {
            Place::Ground => self.answer(t, false),
            Place::Sure => t.wishes.push(Wish::Leave),
            Place::Failed => t.go(Place::Home, 0),
            _ => t.wishes.push(Wish::LeavePlayer),
        }
        if is_armed {
            t.say("Drone armed");
        }
    }

    /// `closes`: Home goes away by itself when the aircraft is armed. Whether it did
    pub fn flight_tick(&mut self, t: &mut Turn, closes: bool) -> bool {
        self.clear_the_way(t);
        if !closes {
            return false;
        }
        // also when a receiver that ran over it has ended
        let now = !self.receives() && self.in_flight(t);
        let goes = now && self.was_armed == Some(false) && t.a.place != Place::Live;
        if goes {
            self.show_picture(t);
        }
        self.was_armed = Some(now);
        goes
    }
}
