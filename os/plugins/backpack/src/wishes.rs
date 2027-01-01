//! What the radio says becomes a wish, once. It says each thing three times, half a second apart, and when it is asked it says
//! again what it said last.

use std::time::{Duration, Instant};

use tg_air::Radio;

use crate::facts::Message;

const REPEATS_WITHIN: Duration = Duration::from_millis(1500);
/// Of several channels in a row the last one counts.
const SETTLES: Duration = Duration::from_secs(1);
const DJI_ARMED: &str = "DJI drone is armed";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum OnChannel {
    #[default]
    Ask,
    Now,
    Never,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    /// `ask`: Home asks the user first.
    Channel {
        mhz: u16,
        name: String,
        /// The one that runs, by Home's name. "": none.
        receiver: &'static str,
        ask: bool,
    },
    Record(bool),
    /// Heard, and not done.
    Refused(String),
}

#[derive(Default)]
pub struct Wishes {
    last_channel: Option<Message>,
    last_record: Option<Message>,
    heard: Option<(Message, Instant)>,
    /// The radio started a recording: only then it may stop one. It says "stop" as it is switched on.
    recording: bool,
    later: Option<(bool, Instant)>,
    next: Option<Channel>,
}

/// How the user wants it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Allowed {
    pub channel: OnChannel,
    pub record: bool,
}

impl Wishes {
    /// `repeats`: it may be the radio's memory, not a press now.
    pub fn take(
        &mut self,
        m: Message,
        now: Instant,
        repeats: bool,
        allowed: Allowed,
    ) -> Option<Wish> {
        let last = match &m {
            Message::Channel { .. } => &mut self.last_channel,
            Message::Record { .. } => &mut self.last_record,
        };
        let known = last.replace(m.clone()).is_some_and(|l| l == m);
        // a recording is only started by a press now
        let is_old_start = matches!(m, Message::Record { on: true, .. });
        if repeats && (known || is_old_start) {
            return None;
        }
        let before = self.heard.replace((m.clone(), now));
        if before.is_some_and(|(b, at)| b == m && now.duration_since(at) < REPEATS_WITHIN) {
            return None;
        }
        match m {
            Message::Channel { mhz, name } => {
                self.next = Some(Channel {
                    mhz,
                    name,
                    since: now,
                    old: repeats,
                });
                None
            }
            Message::Record { on, after } => self.record(on, after, now, allowed.record),
        }
    }

    fn record(&mut self, on: bool, after: u16, now: Instant, allowed: bool) -> Option<Wish> {
        if !allowed || (!on && !self.recording) {
            return None;
        }
        self.recording = on;
        if after > 0 {
            self.later = Some((on, now + Duration::from_secs(after.into())));
            return None;
        }
        self.later = None;
        Some(Wish::Record(on))
    }

    /// What waited is due. Who has the radio counts now, not when it was said. `armed`: ELRS Backpack says it of the drone now.
    pub fn due(
        &mut self,
        now: Instant,
        allowed: Allowed,
        armed: bool,
        radio: impl FnOnce() -> Radio,
    ) -> Option<Wish> {
        if let Some((on, _)) = self.later.take_if(|(_, at)| now >= *at) {
            return Some(Wish::Record(on));
        }
        let next = self
            .next
            .take_if(|c| now.duration_since(c.since) >= SETTLES)?;
        channel(next, allowed.channel, armed, radio())
    }
}

/// A channel that the radio wants.
#[derive(Clone, Debug, PartialEq)]
struct Channel {
    mhz: u16,
    name: String,
    since: Instant,
    /// It may be what the radio said long ago, not a press now.
    old: bool,
}

/// DJI's radio is never taken, and nothing changes over an armed DJI drone, also when only the receiver has heard of it. The user is
/// asked when they want that, when another program would have to start, when ELRS Backpack says "armed", when DJI's link lost one before
/// (Home knows whether the user answered that), and when nobody pressed anything now. Without a word on it nobody knows, and the setting counts.
fn channel(c: Channel, how: OnChannel, armed: bool, radio: Radio) -> Option<Wish> {
    let Channel { mhz, name, old, .. } = c;
    let (receiver, must_ask) = match (how, radio) {
        (OnChannel::Never, _) => return None,
        (_, Radio::Dji(why)) => return Some(refused(name, mhz, &why)),
        (
            _,
            Radio::Receiver {
                dji_armed: true, ..
            },
        ) => return Some(refused(name, mhz, DJI_ARMED)),
        (_, Radio::Free) => ("", true),
        (_, Radio::Receiver { id, lost, .. }) => (id, armed || lost),
    };
    Some(Wish::Channel {
        mhz,
        name,
        receiver,
        ask: must_ask || old || how == OnChannel::Ask,
    })
}

fn refused(name: String, mhz: u16, why: &str) -> Wish {
    let shown = Some(name)
        .filter(|n| !n.is_empty())
        .unwrap_or(format!("{mhz} MHz"));
    Wish::Refused(format!("{shown} from radio: not changed. {why}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Allowed = Allowed {
        channel: OnChannel::Now,
        record: true,
    };

    fn r1() -> Message {
        Message::Channel {
            mhz: 5658,
            name: "R1".into(),
        }
    }
    fn record(on: bool, after: u16) -> Message {
        Message::Record { on, after }
    }
    fn is(id: &'static str, dji_armed: bool) -> Radio {
        Radio::Receiver {
            id,
            dji_armed,
            lost: false,
        }
    }
    fn wish(receiver: &'static str, ask: bool) -> Option<Wish> {
        Some(Wish::Channel {
            mhz: 5658,
            name: "R1".into(),
            receiver,
            ask,
        })
    }

    #[test]
    fn said_three_times_it_is_done_once() {
        let (mut w, start) = (Wishes::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        let due = |w: &mut Wishes, ms| w.due(at(ms), ALL, false, || is("analog", false));
        for ms in [0, 500, 1000] {
            assert_eq!(w.take(r1(), at(ms), false, ALL), None);
        }
        assert_eq!(due(&mut w, 1000), wish("analog", false));
        assert_eq!(due(&mut w, 9000), None);
        w.take(r1(), at(9000), true, ALL);
        assert_eq!(due(&mut w, 10_000), None, "its memory");
        w.take(r1(), at(19_000), false, ALL);
        assert_eq!(due(&mut w, 20_000), wish("analog", false), "sent again");
    }

    #[test]
    fn of_several_channels_the_last_one_counts() {
        let (mut w, start) = (Wishes::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        let other = |mhz| Message::Channel {
            mhz,
            name: String::new(),
        };
        for (ms, m) in [
            (0, other(5695)),
            (400, r1()),
            (900, other(5732)),
            (1300, r1()),
        ] {
            w.take(m, at(ms), false, ALL);
            assert_eq!(w.due(at(ms + 90), ALL, false, || is("raven", false)), None);
        }
        assert_eq!(w.due(at(2200), ALL, false, || is("raven", false)), None);
        assert_eq!(
            w.due(at(2300), ALL, false, || is("raven", false)),
            wish("raven", false)
        );
        assert_eq!(w.due(at(9000), ALL, false, || is("raven", false)), None);
    }

    #[test]
    fn what_the_radio_remembers_is_never_changed_at_once() {
        let (mut w, start) = (Wishes::default(), Instant::now());
        w.take(r1(), start, true, ALL);
        let said = w.due(start + SETTLES, ALL, false, || is("analog", false));
        assert_eq!(said, wish("analog", true));
    }

    #[test]
    fn the_setting_counts_for_the_receiver_that_runs() {
        let start = Instant::now();
        let hears = |channel, armed, radio| {
            let how = Allowed { channel, ..ALL };
            let mut w = Wishes::default();
            w.take(r1(), start, false, how);
            w.due(start + SETTLES, how, armed, || radio)
        };
        let said = |channel, radio| hears(channel, false, radio);
        use OnChannel::{Ask, Never, Now};
        for id in ["analog", "open_ofdm", "raven", "fpvos"] {
            assert_eq!(said(Now, is(id, false)), wish(id, false));
            assert_eq!(said(Ask, is(id, false)), wish(id, true));
            assert_eq!(hears(Now, true, is(id, false)), wish(id, true), "armed");
            // the receiver only passes on what DJI's own link says: nothing changes over a DJI drone
            for how in [Ask, Now] {
                let refused = "R1 from radio: not changed. DJI drone is armed";
                let refused = Some(Wish::Refused(refused.into()));
                assert_eq!(said(how, is(id, true)), refused, "{id}");
            }
            assert_eq!(said(Never, is(id, false)), None);
        }
        let lost = Radio::Receiver {
            id: "analog",
            dji_armed: false,
            lost: true,
        };
        assert_eq!(said(Now, lost), wish("analog", true), "only Home knows");
        assert_eq!(said(Now, Radio::Free), wish("", true), "one has to start");
        for how in [Ask, Now] {
            let dji = said(how, Radio::Dji("DJI drone connected".into()));
            assert!(matches!(dji, Some(Wish::Refused(_))));
        }
    }

    #[test]
    fn a_recording_that_the_radio_remembers_is_not_started() {
        let (mut w, start) = (Wishes::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(w.take(record(true, 0), at(0), true, ALL), None);
        assert_eq!(w.take(record(true, 5), at(100), true, ALL), None);
        assert_eq!(w.due(at(9000), ALL, false, || Radio::Free), None);
        // a press right after it counts
        let pressed = w.take(record(true, 0), at(200), false, ALL);
        assert_eq!(pressed, Some(Wish::Record(true)));
    }

    #[test]
    fn a_recording_also_in_flight_and_a_stop_only_of_its_own() {
        let (mut w, start) = (Wishes::default(), Instant::now());
        let at = |s| start + Duration::from_secs(s);
        assert_eq!(w.take(record(false, 0), at(0), false, ALL), None);
        assert_eq!(
            w.take(record(true, 0), at(2), false, ALL),
            Some(Wish::Record(true))
        );
        assert_eq!(w.take(record(false, 3), at(4), false, ALL), None);
        assert_eq!(w.due(at(6), ALL, false, || Radio::Free), None);
        assert_eq!(
            w.due(at(7), ALL, false, || Radio::Free),
            Some(Wish::Record(false))
        );
        assert_eq!(w.due(at(8), ALL, false, || Radio::Free), None);
        let off = Allowed {
            record: false,
            ..ALL
        };
        assert_eq!(w.take(record(true, 0), at(20), false, off), None);
    }
}
