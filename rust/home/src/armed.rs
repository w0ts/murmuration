//! Whether the drone on a receiver is armed: the one place that answers it. Everybody asks here.
//!
//! Only what surely says it counts: ELRS Backpack, and a digital link's own word. Nothing is concluded from a word
//! that is missing, from a picture, or from a time without one. So a receiver's text over the picture can only say "disarmed", while
//! DISARMED stands in it; that it stands there no more says nothing. An analog receiver says nothing at all. fpvOS says both: it has the
//! flight controller's own answer (fpvos/reads.rs).
//!
//! Not known is neither armed nor disarmed, and whoever asks decides what it does then: no question and no lock towards the user, and
//! what could cost a running picture goes by the picture and its signal.
//!
//! What was surely said and then is not said any more counts until its age limit, and then nothing is known: `radio_wish.rs` has it for the
//! telemetry, `call_arm.rs` for the radio's call, which is said once and stands until its opposite comes.
//!
//! Not in here: DJI's own link. Whether another receiver may have the radio, or is refused it, goes by DJI's words alone
//! (`receive/flight.rs`): "armed" from in here refuses nothing. It only asks the pilot before the picture of an armed drone is ended, by Back
//! held over it or by another tile on Home (`receive/stop.rs`). After the Yes it is done.

use crate::auto_record::Backpack;
use crate::channels::Source;
use crate::link::Said;

/// "Disarmed" counts for so long after the last time it was said: one lost text over the picture is no news
const GAP_MS: i64 = 2_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Is {
    #[default]
    NotKnown,
    Armed(By),
    Disarmed(By),
}

/// Who says so
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Backpack,
    /// The text over the receiver's own picture, or the flight controller's answer on its link
    Receiver,
}

impl Is {
    pub fn armed(self) -> bool {
        matches!(self, Is::Armed(_))
    }

    pub fn known(self) -> Option<bool> {
        match self {
            Is::NotKnown => None,
            Is::Armed(_) => Some(true),
            Is::Disarmed(_) => Some(false),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Armed {
    /// As it was heard last, some times a second
    pub backpack: Backpack,
    /// What a receiver surely said last, armed or not, of which drone, and when
    own: Option<(bool, Source, String, i64)>,
}

impl Armed {
    /// At each look at what the receiver says
    pub fn hears(&mut self, source: Source, channel: &str, said: &Said, now: i64) {
        let answers = source == Source::Fpvos;
        match said.armed.filter(|armed| said.is_fresh(now) && (answers || !armed)) {
            Some(armed) => self.own = Some((armed, source, channel.into(), now)),
            // it has waited three seconds for an answer already
            None if answers => self.own = None,
            None => {}
        }
    }

    /// Of the drone on that receiver and channel. A digital link speaks of this very drone, and the radio may have another one: that one's
    /// "disarmed" does not stand for a drone whose own link does not say it
    pub fn says(&self, source: Source, channel: &str, now: i64) -> Is {
        let own = self.own.as_ref().filter(|(_, s, c, at)| (*s, &**c) == (source, channel) && (0..GAP_MS).contains(&(now - at)));
        match (own.map(|own| own.0), self.backpack) {
            _ if source == Source::Dji => Is::NotKnown,
            (Some(true), _) => Is::Armed(By::Receiver),
            (Some(false), _) => Is::Disarmed(By::Receiver),
            (None, Backpack::On(Some(true))) => Is::Armed(By::Backpack),
            (None, Backpack::On(Some(false))) if source == Source::Analog => Is::Disarmed(By::Backpack),
            (None, Backpack::On(_) | Backpack::Off) => Is::NotKnown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: Backpack = Backpack::On(Some(true));
    const DOWN: Backpack = Backpack::On(Some(false));

    fn after(text: &str, backpack: Backpack) -> Armed {
        let mut a = Armed { backpack, ..Armed::default() };
        a.hears(Source::Hdzero, "R1", &Said::parse(text), 10_000);
        a
    }

    #[test]
    fn only_what_is_surely_said() {
        let says = |text: &str, backpack| after(text, backpack).says(Source::Hdzero, "R1", 10_000);
        for (text, backpack, is) in [
            ("at=9000\n", Backpack::Off, Is::NotKnown),
            ("armed=0\nat=9000\n", Backpack::Off, Is::Disarmed(By::Receiver)),
            // a word that is missing in the text
            ("armed=1\nat=9000\n", Backpack::Off, Is::NotKnown),
            // read out of pixels
            ("osd_disarmed=0\nat=9000\n", Backpack::Off, Is::NotKnown),
            ("osd_disarmed=1\nat=9000\n", Backpack::Off, Is::NotKnown),
            // a receiver that hangs, one without a time, a clock that is wrong
            ("armed=0\nat=4000\n", Backpack::Off, Is::NotKnown),
            ("armed=0\n", Backpack::Off, Is::NotKnown),
            ("armed=0\nat=12000\n", Backpack::Off, Is::NotKnown),
            ("at=9000\n", UP, Is::Armed(By::Backpack)),
            // the radio has another drone, on the table
            ("at=9000\n", DOWN, Is::NotKnown),
            ("at=9000\n", Backpack::On(None), Is::NotKnown),
            ("armed=1\nat=9000\n", DOWN, Is::NotKnown),
            // or in the air
            ("armed=0\nat=9000\n", UP, Is::Disarmed(By::Receiver)),
        ] {
            assert_eq!(says(text, backpack), is, "{text:?} {backpack:?}");
        }
    }

    #[test]
    fn fpvos_has_the_flight_controllers_answer() {
        let mut a = Armed::default();
        let mut says = |text: &str, now| {
            a.hears(Source::Fpvos, "CH 15", &Said::parse(text), now);
            a.says(Source::Fpvos, "CH 15", now)
        };
        assert_eq!(says("armed=1\nat=9000\n", 10_000), Is::Armed(By::Receiver));
        assert_eq!(says("armed=0\nat=10000\n", 10_100), Is::Disarmed(By::Receiver));
        assert_eq!(says("armed=1\nat=10000\n", 10_200), Is::Armed(By::Receiver));
        assert_eq!(says("at=10300\n", 10_300), Is::NotKnown, "no answer any more");
        assert_eq!(says("armed=1\nat=4000\n", 10_400), Is::NotKnown, "it hangs");
        a.backpack = UP;
        assert_eq!(a.says(Source::Fpvos, "CH 15", 10_400), Is::Armed(By::Backpack));
    }

    #[test]
    fn analog_has_only_the_radio() {
        let says = |backpack| Armed { backpack, ..Armed::default() }.says(Source::Analog, "R1", 1);
        assert_eq!((says(UP), says(DOWN)), (Is::Armed(By::Backpack), Is::Disarmed(By::Backpack)));
        assert_eq!((says(Backpack::On(None)), says(Backpack::Off)), (Is::NotKnown, Is::NotKnown));
    }

    #[test]
    fn not_said_any_more_is_not_known() {
        let mut a = after("armed=0\nat=10000\n", Backpack::Off);
        a.hears(Source::Hdzero, "R1", &Said::parse("at=11000\n"), 11_000);
        assert_eq!(a.says(Source::Hdzero, "R1", 11_999), Is::Disarmed(By::Receiver), "one text was lost");
        assert_eq!(a.says(Source::Hdzero, "R1", 12_000), Is::NotKnown, "never armed for that");
        a.backpack = UP;
        assert!(a.says(Source::Hdzero, "R1", 12_000).armed());
        a.backpack = Backpack::On(None);
        assert_eq!(a.says(Source::Hdzero, "R1", 12_000), Is::NotKnown, "the radio's word got old");
    }

    #[test]
    fn another_drone_is_another_question() {
        let a = after("armed=0\nat=10000\n", Backpack::Off);
        let of = |source, channel| a.says(source, channel, 10_000).known();
        assert_eq!((of(Source::Hdzero, "R1"), of(Source::Hdzero, "R2"), of(Source::Fpvos, "R1")), (Some(false), None, None));
        assert_eq!(Armed { backpack: UP, ..Armed::default() }.says(Source::Dji, "", 1), Is::NotKnown, "DJI's link has its own words");
    }
}
