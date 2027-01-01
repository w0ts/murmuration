//! DJI's own menus want the radio while a receiver has it (radio/radio_ask.h). The receiver is stopped, and DJI's user interface
//! told to go on. As long as there is a picture or a signal the user is asked first, over the picture, unless its drone is surely disarmed: an
//! analog receiver without a Backpack never knows. No answer keeps it.
//!
//!   run/radio/dji_ask     DJI's user interface: boot= pid= seq= what=<aircraft|pair|button>
//!   run/radio/dji_answer  Home: the same, and go=<1|0>
//!
//! aircraft, pair: a press that is held back until the answer comes. button: a pairing that did not come from DJI's screen and
//! could not be held back; Home only asks.

use home_radio::{Phase, Rx, StopArmed};
use home_ui::{Canvas, Key};

use super::{Doing, Receive, Turn, NOT_SAVED};
use crate::ask_bar;
use crate::channels::Source;
use crate::fleet::Craft;
use crate::home::Place;
use crate::kit::{TEXT, WARN};
use crate::notes::{field, of_boot, read, store};

const LOOK_MS: i64 = 200;
const ANSWER_MS: i64 = 20_000;
/// A picture that has only just gone may come back: a drone can be out of range for a moment
const GONE_MS: i64 = 30_000;
/// A press in the first moment was meant for DJI's menu
const KEYS_MS: i64 = 800;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Aircraft,
    Pair,
    Button,
}

const NAMES: [(What, &str); 3] = [(What::Aircraft, "aircraft"), (What::Pair, "pair"), (What::Button, "button")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Press {
    what: What,
    pid: i32,
    seq: u32,
}

impl Press {
    fn parse(text: &str, boot: &str) -> Option<Self> {
        let of = |key| field(of_boot(text, boot)?, key);
        let pid = of("pid")?.parse().ok().filter(|pid| *pid > 0)?;
        let what = NAMES.iter().find(|(_, name)| of("what") == Some(name))?.0;
        Some(Self { what, pid, seq: of("seq")?.parse().ok()? })
    }

    fn answer(&self, boot: &str, go: bool) -> String {
        let name = NAMES.iter().find(|n| n.0 == self.what).map_or("", |n| n.1);
        format!("boot={boot}\npid={}\nseq={}\ngo={}\nwhat={name}\n", self.pid, self.seq, i32::from(go))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Question {
    since: i64,
    /// The page before
    from: Place,
    armed: bool,
    /// The receiver that it is about
    rx: Option<Rx>,
}

#[derive(Debug, Default)]
pub(super) struct DjiAsks {
    now: Option<Press>,
    /// The last one that was answered
    done: Option<Press>,
    /// The receiver is being stopped for it
    stops: bool,
    question: Option<Question>,
    next: i64,
}

impl Receive {
    fn dji_file(&self, t: &Turn, name: &str) -> Option<Press> {
        Press::parse(&read(&self.file(name), 255)?, t.radio.boot()).filter(|press| (t.a.lives)(press.pid))
    }

    /// Home stays until DJI's user interface has its answer
    pub fn stops_for_dji(&self) -> bool {
        self.dji_asks.stops
    }

    fn dji_answer(&mut self, t: &mut Turn, go: bool) {
        let Some(press) = self.dji_asks.now else { return };
        self.dji_asks.done = Some(press);
        self.dji_asks.stops = false;
        // not written: DJI's user interface gives up by itself
        if store(&self.file("dji_answer"), &press.answer(t.radio.boot(), go)).is_err() {
            t.say(NOT_SAVED);
        }
    }

    /// Back to the page before
    fn dji_ask_closes(&mut self, t: &mut Turn) -> Option<Question> {
        let question = self.dji_asks.question.take()?;
        if t.a.place == Place::DjiAsk {
            t.go(question.from, 0);
        }
        Some(question)
    }

    fn dji_ask_opens(&mut self, t: &mut Turn) {
        let from = match t.a.place {
            Place::Starting | Place::Failed | Place::Ground | Place::Bar | Place::Stop | Place::Hold if self.doing == Doing::Running => Place::Live,
            Place::Starting | Place::Failed | Place::Ground | Place::Bar | Place::Stop | Place::Hold => Place::Home,
            // its question ends with this one
            Place::VtxAsk if self.doing == Doing::Running => Place::Live,
            Place::VtxAsk => Place::Home,
            other => other,
        };
        self.dji_asks.question = Some(Question { since: t.a.now, from, armed: t.radio.says_armed(), rx: self.holds(t) });
        t.go(Place::DjiAsk, 0);
    }

    fn keep_it(&mut self, t: &mut Turn) {
        self.dji_ask_closes(t);
        self.dji_answer(t, false);
    }

    pub(super) fn holds(&self, t: &Turn) -> Option<Rx> {
        let look = t.radio.look(self.link(t), t.a.now);
        look.holder().or_else(|| t.radio.switch().target().map(|target| target.rx))
    }

    /// `told`: the user was asked, and wants it although an aircraft is armed
    fn give_to_dji(&mut self, t: &mut Turn, told: bool) {
        let rx = self.dji_ask_closes(t).and_then(|question| question.rx);
        self.dji_asks.stops = true;
        self.told = rx.filter(|_| told).map(|rx| StopArmed { rx });
        self.start(t, Craft { source: Source::Dji, ..Craft::default() });
        self.told = None;
    }

    fn radio_is_free(&self, t: &Turn) -> bool {
        t.is_djis() && t.radio.look(self.link(t), t.a.now).holder().is_none()
    }

    /// What was to come by itself does not: DJI's menu is at it
    fn go_on_dji(&mut self, t: &mut Turn) {
        self.resume = None;
        self.dji_answer(t, true);
    }

    /// It goes by the picture, and guesses nothing about "armed" (armed.rs). Of a receiver that hangs, or says nothing of a picture, it is not
    /// known whether there is one
    fn may_cost_a_picture(&mut self, t: &mut Turn) -> bool {
        self.said_look(t);
        let now = t.a.now;
        let just_had = self.picture_at.is_some_and(|at| now - at < GONE_MS);
        let has_none = self.said.is_fresh(now) && self.said.has_nothing() && !just_had;
        match self.says_of_drone(now).known() {
            Some(is_armed) => is_armed,
            None => self.receives() && !has_none,
        }
    }

    pub fn dji_ask_tick(&mut self, t: &mut Turn) {
        if t.a.now < self.dji_asks.next {
            return;
        }
        self.dji_asks.next = t.a.now + LOOK_MS;
        let (now, said) = (self.dji_file(t, "dji_ask"), self.dji_file(t, "dji_answer"));
        if now != self.dji_asks.now {
            // another press, or it was taken back
            self.dji_ask_closes(t);
            (self.dji_asks.stops, self.dji_asks.now) = (false, now);
        }
        let Some(press) = now.filter(|_| now != self.dji_asks.done && now != said) else { return };
        if self.dji_asks.stops {
            // over an armed aircraft the page has gone before the receiver has
            let on_its_way = t.phase() == Phase::Stopping || (t.a.place == Place::Starting && self.wanted.source == Source::Dji);
            if !on_its_way {
                let djis = self.doing == Doing::Running && self.running.source == Source::Dji && t.phase() == Phase::Off;
                self.dji_answer(t, djis);
            }
        } else if let Some(question) = self.dji_asks.question {
            self.dji_question(t, question);
        } else if self.radio_is_free(t) {
            self.go_on_dji(t);
        } else if press.what == What::Button || t.radio.look(self.link(t), t.a.now).not_armed().is_none() || self.may_cost_a_picture(t) {
            self.dji_ask_opens(t);
        } else {
            self.give_to_dji(t, false);
        }
    }

    fn dji_question(&mut self, t: &mut Turn, question: Question) {
        let armed = t.radio.says_armed();
        if self.radio_is_free(t) {
            // it has ended by itself
            self.dji_ask_closes(t);
            if t.a.place == Place::Live {
                self.show_picture(t);
            }
            self.go_on_dji(t);
        } else if t.a.place != Place::DjiAsk || t.a.now - question.since >= ANSWER_MS {
            self.keep_it(t);
        } else if question.armed != armed {
            self.dji_asks.question = Some(Question { armed, ..question });
            t.dirty();
        }
    }

    pub fn dji_ask_key(&mut self, t: &mut Turn, sel: &mut i32, key: Key) {
        if self.dji_asks.question.is_some_and(|q| t.a.now - q.since < KEYS_MS) {
            return;
        }
        match key {
            Key::Left => *sel = 0,
            Key::Right => *sel = 1,
            Key::Ok if *sel == 1 => self.give_to_dji(t, true),
            Key::Ok | Key::Back => self.keep_it(t),
            _ => {}
        }
    }

    pub fn dji_ask_draw(&self, c: &mut impl Canvas, sel: i32) {
        let name = self.stoppable().receiver();
        let (title, color) = match self.dji_asks.question {
            Some(Question { armed: true, .. }) => (format!("Drone armed. Stop {name}?"), WARN),
            _ => (format!("Stop {name}?"), TEXT),
        };
        let sub = match self.dji_asks.now {
            Some(Press { what: What::Button, .. }) => "DJI pairing requested. Pair again after stop",
            _ => "DJI menu needs the radio. Video stops",
        };
        ask_bar::draw(c, &title, color, sub, ["Keep", "Stop"], sel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files() {
        let press = Press { what: What::Pair, pid: 7, seq: 3 };
        let text = press.answer("b1", true);
        assert_eq!(text, "boot=b1\npid=7\nseq=3\ngo=1\nwhat=pair\n");
        assert_eq!((Press::parse(&text, "b1"), Press::parse(&text, "b2"), Press::parse(&text, "")), (Some(press), None, None));
        for bad in ["boot=b1\npid=7\nseq=3\ngo=0\n", "boot=b1\npid=0\nseq=3\nwhat=pair\n", "boot=b1\npid=7\nwhat=pair\n", "boot=b1\npid=7\nseq=3\nwhat=pai\n"] {
            assert_eq!(Press::parse(bad, "b1"), None, "{bad}");
        }
    }
}
