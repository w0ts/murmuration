//! Armed or not, as our own part in a radio's module bay calls it (call.rs), for Auto-record. That is the radio's opinion, by its fifth
//! channel, and no word of the flight controller: that one comes in the telemetry (radio_wish.rs), and both are kept apart.
//!
//! The part calls five times a second while disarmed, three times on arming, and is then silent until it is disarmed. So silence after
//! "armed" is a flight, for as long as a battery lasts; silence after "disarmed" may be one whose three calls were lost. That goes for each radio: one that
//! lies on the table and says "disarmed" does not speak for another one that is silent.
//!
//! With EdgeTX's arming mode "Switch" the fifth channel may never say "armed". So "disarmed" counts only of a radio and model that has said
//! "armed" since Home started.

use crate::auto_record::{Word, DOUBT_MS};
use crate::call::{Call, Name};

/// Models of all radios in one session
const MOST: usize = 32;

#[derive(Clone, Copy, Debug)]
struct Last {
    radio: u8,
    name: Name,
    armed: bool,
    at: i64,
}

#[derive(Clone, Debug, Default)]
pub struct CallArm {
    last: Vec<Last>,
    /// Who has said "armed" so far
    able: Vec<(u8, Name)>,
}

impl CallArm {
    pub fn hear(&mut self, call: &Call, now: i64) {
        self.last.retain(|l| l.radio != call.radio);
        let who = (call.radio, call.name);
        if call.armed && !self.able.contains(&who) {
            self.able.truncate(MOST - 1);
            self.able.insert(0, who);
        }
        // a radio without a link says nothing of an aircraft that it does not reach
        if call.armed || call.linked {
            self.last.push(Last { radio: call.radio, name: call.name, armed: call.armed, at: now });
        }
    }

    /// Nobody listens: silence says nothing any more. Who was armed still is
    pub fn closed(&mut self) {
        self.last.retain(|l| l.armed);
    }

    /// The radio is deleted, or has another key
    pub fn without(&mut self, radio: u8) {
        self.last.retain(|l| l.radio != radio);
        self.able.retain(|(r, _)| *r != radio);
    }

    /// `down`: a "disarmed" of that age is a doubt
    pub fn word(&self, now: i64, down: i64) -> Word {
        // a radio that was switched off while armed never says "disarmed": it is forgotten, as each silent one
        let recent = || self.last.iter().filter(|l| now - l.at < DOUBT_MS);
        if recent().any(|l| l.armed) {
            return Word::Armed;
        }
        let is_able = |l: &Last| self.able.contains(&(l.radio, l.name));
        if recent().any(|l| now - l.at >= down) {
            Word::Doubt
        } else if !recent().any(is_able) {
            Word::Nothing
        } else if recent().all(is_able) {
            Word::Disarmed
        } else {
            Word::Doubt
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auto_record::{DOWN_MS, SURE_MS};
    use crate::call::tests::linked;

    fn says(a: &mut CallArm, radio: u8, name: &str, armed: bool, now: i64) {
        a.hear(&Call { armed, ..linked(radio, 1, name) }, now);
    }

    #[test]
    fn silence_after_armed_is_never_disarmed() {
        let mut a = CallArm::default();
        (0..3).for_each(|i| says(&mut a, 1, "whoop", true, i * 200));
        a.closed();
        assert_eq!([400, 5_400, 60_000, DOUBT_MS].map(|now| a.word(now, DOWN_MS)), [Word::Armed; 4]);
        says(&mut a, 1, "whoop", false, DOUBT_MS);
        assert_eq!(a.word(DOUBT_MS, DOWN_MS), Word::Disarmed, "only when it is told");
    }

    #[test]
    fn a_radio_switched_off_while_armed_is_forgotten() {
        let mut a = CallArm::default();
        says(&mut a, 1, "whoop", true, 0);
        assert_eq!([DOUBT_MS - 1, DOUBT_MS, 2 * DOUBT_MS].map(|now| a.word(now, DOWN_MS)), [Word::Armed, Word::Nothing, Word::Nothing]);
        // and does not speak for another one
        says(&mut a, 2, "whoop", true, 2 * DOUBT_MS);
        says(&mut a, 2, "whoop", false, 2 * DOUBT_MS + 1000);
        assert_eq!(a.word(2 * DOUBT_MS + 1000, DOWN_MS), Word::Disarmed);
    }

    #[test]
    fn silence_after_disarmed_is_a_doubt() {
        let mut a = CallArm::default();
        says(&mut a, 1, "whoop", true, 0);
        says(&mut a, 1, "whoop", false, 1000);
        assert_eq!([4999, 5000, 1000 + DOUBT_MS].map(|now| a.word(now, DOWN_MS)), [Word::Disarmed, Word::Doubt, Word::Nothing]);
        assert_eq!([1999, 2000].map(|now| a.word(now, SURE_MS)), [Word::Disarmed, Word::Doubt]);
        a.closed();
        assert_eq!(a.word(5000, DOWN_MS), Word::Nothing, "nobody listened");
    }

    /// The three calls of the one that flies were lost, and the other one lies on the table
    #[test]
    fn a_radio_on_the_table_does_not_speak_for_a_silent_one() {
        let mut a = CallArm::default();
        for radio in [1, 2] {
            says(&mut a, radio, "whoop", true, 0);
            says(&mut a, radio, "whoop", false, 1000);
        }
        assert_eq!(a.word(1000, DOWN_MS), Word::Disarmed);
        (1..60).for_each(|i| says(&mut a, 2, "whoop", false, i * 1000));
        assert_eq!(a.word(59_000, DOWN_MS), Word::Doubt);
        says(&mut a, 1, "whoop", false, 59_100);
        assert_eq!(a.word(59_200, DOWN_MS), Word::Disarmed);
    }

    /// EdgeTX's arming mode "Switch"
    #[test]
    fn who_never_said_armed_is_not_believed() {
        let mut a = CallArm::default();
        says(&mut a, 1, "whoop", false, 0);
        assert_eq!(a.word(0, DOWN_MS), Word::Nothing);
        says(&mut a, 1, "whoop", true, 200);
        says(&mut a, 1, "whoop", false, 400);
        assert_eq!(a.word(400, DOWN_MS), Word::Disarmed);
        says(&mut a, 1, "Merlin", false, 600);
        assert_eq!(a.word(600, DOWN_MS), Word::Nothing, "another model may arm in another way");
        says(&mut a, 1, "whoop", false, 800);
        says(&mut a, 2, "whoop", false, 800);
        assert_eq!(a.word(800, DOWN_MS), Word::Doubt, "one of two is not known");
    }

    #[test]
    fn a_deleted_radio_says_nothing() {
        let mut a = CallArm::default();
        says(&mut a, 1, "whoop", true, 0);
        a.without(2);
        assert_eq!(a.word(0, DOWN_MS), Word::Armed);
        a.without(1);
        assert_eq!(a.word(0, DOWN_MS), Word::Nothing);
        says(&mut a, 1, "whoop", false, 200);
        assert_eq!(a.word(200, DOWN_MS), Word::Nothing, "another radio may have its number now");
    }

    #[test]
    fn without_a_link_and_two_radios() {
        let mut a = CallArm::default();
        says(&mut a, 1, "whoop", true, 0);
        a.hear(&Call { linked: false, ..linked(1, 2, "whoop") }, 200);
        assert_eq!(a.word(200, DOWN_MS), Word::Nothing, "it does not reach its aircraft");
        a.hear(&Call { linked: false, armed: true, ..linked(1, 3, "whoop") }, 400);
        assert_eq!(a.word(400, DOWN_MS), Word::Armed, "no telemetry");
        says(&mut a, 2, "Merlin", true, 500);
        says(&mut a, 2, "Merlin", false, 600);
        assert_eq!(a.word(600, DOWN_MS), Word::Armed);
    }
}
