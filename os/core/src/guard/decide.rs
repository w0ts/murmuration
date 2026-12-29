//! What to do, from what is seen and what was seen before. No clock and no files here.
//!
//! A receiver is dead when for [`DEAD`] nobody holds a lock, nobody is about to, and our firmware is surely on the radio. "Cannot
//! tell" always counts against acting: DJI's radio carries the control of an aircraft.

use std::time::Duration;

/// Longer than the receivers' own parts in DJI's interface take, and Analog's picture that comes back by itself.
pub const DEAD: Duration = Duration::from_secs(5);
/// The same for the receiver that Home still wants: its own part keeps the radio for Home's next request for 45 s
/// (`RADIO_KEEP_MS`), and gets its turn first.
pub const KEPT: Duration = Duration::from_secs(50);
/// The radio is at rest for the next receiver, and Home still names one: it asks for it within a second or two.
pub const NAMED: Duration = Duration::from_secs(20);
/// DJI has the radio, and only the note is left.
pub const LEFT_OVER: Duration = Duration::from_secs(30);
pub const AGAIN: Duration = Duration::from_secs(30);
pub const TRIES: u8 = 3;
/// How long Home waits for a receiver that it asked for.
pub const COMES: Duration = Duration::from_secs(40);
/// A look that comes later than this after the last one starts every wait anew.
const GAP: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Seen {
    Yes,
    No,
    #[default]
    CannotTell,
}

/// DJI's radio service.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Service {
    Running,
    Stopped,
    #[default]
    CannotTell,
}

/// The receiver's word that its firmware is on the radio: which file, and its time. Of this start of the goggles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    pub inode: u64,
    pub at: i128,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Noted {
    No,
    Yes(Note),
    CannotTell,
}

/// What else the note says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    /// The receiver's firmware is on the radio.
    Ours,
    /// The radio is at rest for the next receiver.
    Between,
    /// It was, and a guard has begun to give it back.
    Returns,
}

/// What differs between the receivers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kind {
    /// Its loader starts DJI's service again on top of its own firmware. While that runs nobody can tell whose firmware it is: the
    /// chip may have reset itself, and an aircraft be linked.
    pub service_on_top: bool,
    /// Wait while an aircraft is said to be armed.
    pub heeds_armed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receiver {
    pub kind: Kind,
    /// Its own lock, or that of its way back.
    pub held: Seen,
    pub note: Noted,
    pub word: Word,
}

/// One round.
#[derive(Clone, Copy, Debug)]
pub struct Look<const N: usize> {
    /// Since power-on, without the time asleep.
    pub now: Duration,
    pub receivers: [Receiver; N],
    pub service: Service,
    /// An aircraft is on DJI's link, says a program that lives.
    pub linked: bool,
    pub armed: Seen,
    /// DJI's radio is held off on purpose, or a version of ours is being installed.
    pub waits: Seen,
    /// Home asked for a receiver that has not come yet: the number of its request.
    pub asked: Option<u64>,
    /// The receiver that Home wants, also after it died, unless it has said why it gave up.
    pub kept: Option<usize>,
    /// Home names a receiver that takes the radio from its rest.
    pub named: bool,
    /// A way back that we started has not ended.
    pub at_work: bool,
}

/// What is known of one note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Case {
    pub note: Note,
    /// The receiver was seen alive while its firmware was on the radio, and DJI's service has not run since. So it was the receiver
    /// that stopped the service, and not an update of the goggles.
    pub took_it: bool,
    pub tries: u8,
    /// How long it has to be dead.
    wait: Duration,
    last_try: Option<Duration>,
    dead_since: Option<Duration>,
    left_since: Option<Duration>,
}

impl Case {
    fn new(note: Note) -> Self {
        Case {
            note,
            took_it: false,
            tries: 0,
            wait: DEAD,
            last_try: None,
            dead_since: None,
            left_since: None,
        }
    }

    /// From an earlier guard. Its last try may have been just now.
    pub fn known(note: Note, took_it: bool, tries: u8, now: Duration) -> Self {
        Case {
            took_it,
            tries,
            last_try: (tries > 0).then_some(now),
            ..Case::new(note)
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Memory<const N: usize> {
    pub cases: [Option<Case>; N],
    asked: Option<(u64, Duration)>,
    last: Option<Duration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Nothing,
    /// Start this receiver's way back.
    GiveBack(usize),
    /// DJI has the radio: only its note goes.
    RemoveNote(usize),
}

impl<const N: usize> Memory<N> {
    pub fn new(cases: [Option<Case>; N]) -> Self {
        Memory {
            cases,
            asked: None,
            last: None,
        }
    }

    /// The way back of receiver `i` could not be started just now: that was no try.
    pub fn not_started(&self, i: usize) -> Self {
        let mut cases = self.cases;
        cases[i] = cases[i].map(|c| Case {
            tries: c.tries.saturating_sub(1),
            last_try: None,
            ..c
        });
        Memory { cases, ..*self }
    }

    /// The guard has written the note anew: the same case.
    pub fn renamed(&self, i: usize, note: Note) -> Self {
        let mut cases = self.cases;
        cases[i] = cases[i].map(|c| Case { note, ..c });
        Memory { cases, ..*self }
    }

    /// All tries of a receiver are over, and it still has the radio.
    pub fn has_given_up(&self) -> bool {
        let rested = |c: &Case| {
            let both = self.last.zip(c.last_try);
            both.is_some_and(|(now, last)| now.saturating_sub(last) >= AGAIN)
        };
        let over = |c: &Case| c.tries >= TRIES && c.dead_since.is_some() && rested(c);
        self.cases.iter().flatten().any(over)
    }

    pub fn next(&self, look: &Look<N>) -> (Self, Act) {
        let slept = self.last.is_none_or(|t| look.now.saturating_sub(t) > GAP);
        let asked = look.asked.map(|n| match self.asked {
            Some((known, since)) if known == n => (n, since),
            _ => (n, look.now),
        });
        let coming = asked.is_some_and(|(_, since)| look.now.saturating_sub(since) < COMES);
        let free = nobody_has_it(look);
        let mut act = Act::Nothing;
        let mut cases = [None; N];
        // one at rest first: where another one has the radio, only its note has to go
        let mut order: [usize; N] = std::array::from_fn(|i| i);
        order.sort_by_key(|i| look.receivers[*i].word != Word::Between);
        for i in order {
            let slot = &mut cases[i];
            let rests = look.receivers[i].word == Word::Between;
            let old = self.cases[i].filter(|_| !matches!(look.receivers[i].note, Noted::No));
            let Noted::Yes(note) = look.receivers[i].note else {
                *slot = old.map(waits_anew);
                continue;
            };
            let old = old.filter(|c| c.note == note).unwrap_or(Case::new(note));
            let case = step(
                if slept { waits_anew(old) } else { old },
                look,
                i,
                free && (rests || !coming),
            );
            let (case, wish) = wish(case, look.now, i);
            // one at a time: after the first the others look different
            *slot = Some(if act == Act::Nothing {
                case
            } else {
                Case {
                    tries: old.tries,
                    last_try: old.last_try,
                    ..case
                }
            });
            if act == Act::Nothing {
                act = wish;
            }
        }
        let next = Memory {
            cases,
            asked,
            last: Some(look.now),
        };
        (next, act)
    }
}

fn waits_anew(case: Case) -> Case {
    Case {
        dead_since: None,
        left_since: None,
        ..case
    }
}

fn nobody_has_it<const N: usize>(look: &Look<N>) -> bool {
    let all = look.receivers.iter();
    !look.at_work
        && !look.linked
        && look.waits == Seen::No
        && all.clone().all(|r| r.held == Seen::No)
        && all.clone().all(|r| r.note != Noted::CannotTell)
}

fn step<const N: usize>(case: Case, look: &Look<N>, i: usize, free: bool) -> Case {
    let r = &look.receivers[i];
    // without DJI's service no aircraft is linked: our firmware is on the radio, or nobody's
    let ours = look.service == Service::Stopped;
    let took_it = match look.service {
        Service::CannotTell => case.took_it,
        // or it says so itself
        _ => ours && (case.took_it || r.held == Seen::Yes || r.word != Word::Ours),
    };
    let armed = r.kind.heeds_armed && look.armed != Seen::No;
    let dead = free && ours && took_it && !armed;
    let wait = match r.word {
        Word::Between if look.named => NAMED,
        Word::Ours if look.kept == Some(i) => KEPT,
        _ => DEAD,
    };
    // not wanted any more: its own part acts now, and has its 5 s again
    let dead_since = case.dead_since.filter(|_| wait == case.wait);
    let left = free && look.service == Service::Running && !r.kind.service_on_top;
    Case {
        took_it,
        wait,
        dead_since: dead.then(|| dead_since.unwrap_or(look.now)),
        left_since: left.then(|| case.left_since.unwrap_or(look.now)),
        ..case
    }
}

fn wish(case: Case, now: Duration, i: usize) -> (Case, Act) {
    let since = |t: Option<Duration>, wait| t.is_some_and(|t| now.saturating_sub(t) >= wait);
    if since(case.left_since, LEFT_OVER) {
        return (case, Act::RemoveNote(i));
    }
    let rested = case.last_try.is_none() || since(case.last_try, AGAIN);
    if case.tries >= TRIES || !rested || !since(case.dead_since, case.wait) {
        return (case, Act::Nothing);
    }
    let tried = Case {
        tries: case.tries + 1,
        last_try: Some(now),
        dead_since: None,
        ..case
    };
    (tried, Act::GiveBack(i))
}
