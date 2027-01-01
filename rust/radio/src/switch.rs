//! The switch is a value: a round takes the old one, and the new one is there when the answer of the disk is

use crate::look::{Gone, Look};
use crate::request::{Next, Quiet, Request, ScanOrLook, Stop};
use crate::want::{Channel, Disk, Target, Want};

/// fpvOS that hangs: ended after 45 s, then up to 25 s for DJI's firmware
pub const STOP_MS: i64 = 80_000;
pub const START_MS: i64 = 40_000;
/// One that was only just asked for may still come up: seen before the next is asked
pub const CALM_MS: i64 = 4_000;
/// Home does not look more often
const ROUND_MS: i64 = 100;

/// Why nothing runs that was asked for
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Failure {
    NotStopped,
    NotStarted,
    Armed,
    /// Nobody can tell whether an aircraft is armed
    ArmedUnknown,
    /// An aircraft came to DJI's link after the choice: the question is to be asked again
    AircraftCame,
    Storage,
    /// The receiver's own words
    Said(String),
}

impl Failure {
    pub fn text(&self) -> &str {
        match self {
            Self::NotStopped => "Receiver not stopped. Restart the goggles",
            Self::NotStarted => "Receiver not started",
            Self::Armed => "Drone armed",
            Self::ArmedUnknown => "Arm state unknown",
            Self::AircraftCame => "DJI drone powered on",
            Self::Storage => "Storage error",
            Self::Said(text) => text,
        }
    }
}

/// How the last one ended
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Ended {
    /// The user ended it, outside of Home. Without that and without a reason: it crashed
    pub by_user: bool,
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Phase {
    Off,
    Stopping,
    Starting,
    Up,
    /// Also while a request could not be taken back yet
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Asked {
    want: Want,
    target: Target,
    since: i64,
    /// It began with the radio that the receiver had already
    kept: bool,
    /// The channel that its picture was on when another one was asked for
    before: Option<Channel>,
    /// Why it stayed on `target`
    refused: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum State {
    Off(Ended),
    Stopping {
        then: Option<Next>,
        since: i64,
    },
    Starting(Asked),
    Up(Asked),
    Failed(Failure),
    /// The file still names a receiver that was given up: it would start whenever DJI's user interface starts again
    TakingBack(Asked, Failure),
}

#[derive(Debug)]
pub struct Switch {
    /// Of the last request
    seq: u32,
    calm: i64,
    /// "None" is not in the file yet, and the old request is not any more. Written again in each round, whatever the state is
    owed: bool,
    state: State,
}

#[must_use]
#[derive(Debug)]
pub enum Step {
    Stay(Switch),
    Write(Box<Pending>),
}

/// A request that is to be written now, and what follows from it
#[must_use]
#[derive(Debug)]
pub struct Pending {
    request: Request,
    written: Switch,
    not_written: Switch,
}

/// What becomes of a choice
#[must_use]
#[derive(Debug)]
pub enum Choice {
    Ask(Box<Pending>),
    /// Something says armed, or nobody can tell
    Refused(Switch),
}

impl Asked {
    /// On the channel from before the change
    fn stays(mut self, why: &str) -> Self {
        if let Some(channel) = self.before.take() {
            (self.target.channel, self.refused) = (channel, Some(why.to_owned()));
        }
        self
    }
}

impl Pending {
    fn from(mut self, channel: Option<Channel>) -> Self {
        if let State::Starting(a) = &mut self.written.state {
            a.before = channel;
        }
        self
    }

    pub fn request(&self) -> &Request {
        &self.request
    }

    pub fn answered(self, written: bool) -> Switch {
        if written {
            Switch { seq: self.request.want().seq, owed: false, ..self.written }
        } else {
            self.not_written
        }
    }

    /// Not to its end, and the old request is gone. No receiver takes that for a stop, so "none" is still to come
    pub fn begun(self) -> Switch {
        Switch { seq: self.request.want().seq, owed: true, ..self.written }
    }
}

impl Switch {
    /// A Home that starts: what ran before it goes on
    pub fn begin(disk: Disk, look: &Look) -> Step {
        let now = look.now;
        // The file may have been lost: this one grows faster than the requests, one in a round at most, so no number comes twice
        let clock = u32::try_from(now / ROUND_MS).unwrap_or(0);
        let off = State::Off(Ended::default());
        let want = match disk {
            Disk::Nothing => return Step::Stay(Self { seq: clock, calm: 0, owed: false, state: off }),
            Disk::Damaged => return Step::Stay(Self { seq: clock, calm: now + CALM_MS, owed: false, state: off }),
            // a Home before this one was told to stop: this one does it
            Disk::Half { seq } => {
                let state = State::Stopping { then: None, since: now };
                return Step::Stay(Self { seq: seq.max(clock), calm: now + CALM_MS, owed: true, state });
            }
            Disk::Whole(want) => want,
        };
        let Some(target) = want.to.clone() else {
            return Step::Stay(Self { seq: want.seq.max(clock), calm: now + CALM_MS, owed: false, state: off });
        };
        let of = |state| Self { seq: want.seq, calm: 0, owed: false, state };
        let asked = Asked { want: want.clone(), target, since: now, kept: false, before: None, refused: None };
        if !want.up {
            return Step::Stay(of(State::Starting(asked)));
        }
        // ended while there was no Home: the next round sees it
        Step::Stay(of(State::Up(asked)))
    }

    pub fn phase(&self) -> Phase {
        match self.state {
            State::Off(_) => Phase::Off,
            State::Stopping { .. } => Phase::Stopping,
            State::Starting(_) => Phase::Starting,
            State::Up(_) => Phase::Up,
            State::Failed(_) | State::TakingBack(..) => Phase::Failed,
        }
    }

    pub fn failure(&self) -> Option<&Failure> {
        match &self.state {
            State::Failed(why) | State::TakingBack(_, why) => Some(why),
            _ => None,
        }
    }

    pub fn ended(&self) -> Option<&Ended> {
        match &self.state {
            State::Off(ended) => Some(ended),
            _ => None,
        }
    }

    /// What runs, is on its way, or is still to be taken back
    pub fn target(&self) -> Option<&Target> {
        match &self.state {
            State::Stopping { then, .. } => then.as_ref().map(Next::target),
            State::Starting(a) | State::Up(a) | State::TakingBack(a, _) => Some(&a.target),
            State::Off(_) | State::Failed(_) => None,
        }
    }

    /// Since when it is so, for what has a limit
    pub fn since(&self) -> Option<i64> {
        match &self.state {
            State::Stopping { since, .. } => Some(*since),
            State::Starting(a) | State::Up(a) => Some(a.since),
            State::Off(_) | State::Failed(_) | State::TakingBack(..) => None,
        }
    }

    pub fn seq(&self) -> u32 {
        self.seq
    }

    /// What is asked for began without DJI's link in between
    pub fn kept(&self) -> bool {
        matches!(&self.state, State::Starting(a) | State::Up(a) if a.kept)
    }

    /// "None" could not be written to its end yet
    pub fn owes_none(&self) -> bool {
        self.owed
    }

    /// Why the channel that was asked for last is not the one that is on
    pub fn refused(&self) -> Option<&str> {
        match &self.state {
            State::Up(a) => a.refused.as_deref(),
            _ => None,
        }
    }

    /// It is still on the channel from before the last change, and could not say why. A Home that started since then does not know
    /// that channel: it is the one that the picture is on
    pub fn stayed(self, on: &Channel) -> Self {
        let state = match self.state {
            State::Up(a) if a.before.as_ref().unwrap_or(on) == on && a.target.channel != *on => {
                State::Up(Asked { before: Some(on.clone()), ..a }.stays("No answer"))
            }
            other => other,
        };
        Self { state, ..self }
    }

    /// The user has changed the channel in the receiver's own menu: after a crash it is asked for this one
    pub fn moved(self, to: Channel) -> Self {
        let state = match self.state {
            State::Up(a) => State::Up(Asked { target: Target { channel: to, ..a.target }, ..a }),
            other => other,
        };
        Self { state, ..self }
    }

    fn to(&self, state: State) -> Self {
        Self { seq: self.seq, calm: self.calm, owed: self.owed, state }
    }

    /// As `to`, once "none" is written: as long as the file does not say that it was seen running, it may come up all the same
    fn leaves(&self, state: State, now: i64) -> Self {
        let may_come = matches!(&self.state, State::Starting(a) | State::Up(a) | State::TakingBack(a, _) if !a.want.up);
        Self { calm: if may_come { now + CALM_MS } else { self.calm }, ..self.to(state) }
    }

    fn asks(self, request: Request, target: Target, now: i64, kept: bool) -> Pending {
        let asked = Asked { want: request.want().clone(), target, since: now, kept, before: None, refused: None };
        Pending { written: self.to(State::Starting(asked)), not_written: self, request }
    }

    /// The user wants DJI's own link
    pub fn stop(self, stop: Stop<'_>, now: i64) -> Pending {
        self.stops(None, stop, now)
    }

    fn stops(self, then: Option<Next>, stop: Stop<'_>, now: i64) -> Pending {
        let next = then.as_ref().map(|n| n.target().rx);
        let written = self.leaves(State::Stopping { then, since: now }, now);
        Pending { request: Request::user_stops(self.seq, stop, next), written, not_written: self }
    }

    /// A scan or a look ends, whatever is armed. Refused: another request stands, or none
    pub fn stop_listening(self, now: i64) -> Choice {
        let asked = match &self.state {
            State::Starting(a) | State::Up(a) | State::TakingBack(a, _) => Some(&a.target),
            State::Off(_) | State::Failed(_) | State::Stopping { .. } => None,
        };
        let Some(request) = asked.and_then(ScanOrLook::of).map(|what| Request::listening_ends(self.seq, &what)) else { return Choice::Refused(self) };
        let written = self.leaves(State::Stopping { then: None, since: now }, now);
        Choice::Ask(Box::new(Pending { request, written, not_written: self }))
    }

    /// The user wants this one. When it has the radio already it keeps it, else everybody lets go first
    pub fn choose(self, next: Next, look: &Look) -> Choice {
        let (Some(armed), Some(stop)) = (look.not_armed(), Stop::of(look)) else { return Choice::Refused(self) };
        let Target { rx, channel } = next.target().clone();
        let request = match &self.state {
            State::Starting(a) | State::Up(a) if a.target.rx == rx && a.target.channel.is_scan() => Request::scan_to_channel(self.seq, &a.want, channel, armed),
            // a look for an aircraft ends by itself
            State::Up(a) if a.target.rx == rx && !a.target.channel.is_probe() => look.holds(rx).map(|holds| Request::change(self.seq, &holds, channel, armed)),
            _ => None,
        };
        let before = match &self.state {
            State::Up(a) if !a.target.channel.is_scan() => Some(a.target.channel.clone()),
            _ => None,
        };
        Choice::Ask(Box::new(match request {
            Some(request) => self.asks(request, next.target().clone(), look.now, true).from(before),
            None => self.stops(Some(next), stop, look.now),
        }))
    }

    /// Some ten times a second. `again`: a receiver that has crashed is asked for once more, with the radio it has
    pub fn step(self, look: &Look, again: bool) -> Step {
        if self.owed {
            return self.stops_again(look.now);
        }
        match self.state.clone() {
            State::Off(_) | State::Failed(_) => Step::Stay(self),
            State::Stopping { then, since } => self.stopping(then, since, look),
            State::Starting(asked) => self.starting(asked, look),
            State::Up(asked) => self.up(asked, look, again),
            State::TakingBack(asked, why) => self.taking_back(asked, why, look),
        }
    }

    fn stops_again(self, now: i64) -> Step {
        let (next, state) = match self.state.clone() {
            State::Stopping { then, .. } => (then.as_ref().map(|n| n.target().rx), State::Stopping { then, since: now }),
            other => (None, other),
        };
        Step::Write(Box::new(Pending { request: Request::stop_again(self.seq, next), written: self.to(state), not_written: self }))
    }

    fn stopping(self, then: Option<Next>, since: i64, look: &Look) -> Step {
        let free = then.as_ref().map_or_else(|| look.all_free(), |next| look.free_for(next.target().rx));
        let Some(free) = free else {
            return if look.now - since < STOP_MS { Step::Stay(self) } else { self.nothing_started(Failure::NotStopped) };
        };
        let Some(quiet) = Quiet::since(self.calm, look.now, free) else { return Step::Stay(self) };
        let Some(next) = then else {
            // it hung, and its part in DJI's user interface has ended it (radio_unhang.h)
            let reason = look.reason.as_ref().filter(|r| r.seq == self.seq).map(|r| r.text.clone());
            return Step::Stay(self.to(State::Off(Ended { by_user: false, reason })));
        };
        let Some(armed) = look.not_armed() else {
            return self.nothing_started(if look.armed().is_some() { Failure::Armed } else { Failure::ArmedUnknown });
        };
        let Some(link) = look.same_link(next.link()) else { return self.nothing_started(Failure::AircraftCame) };
        let request = Request::start(self.seq, &next, quiet, armed, link);
        Step::Write(Box::new(self.to(State::Failed(Failure::Storage)).asks(request, next.target().clone(), look.now, false)))
    }

    /// The file says none all the time
    fn nothing_started(self, why: Failure) -> Step {
        let (written, not_written) = (self.to(State::Failed(why)), self.to(State::Failed(Failure::Storage)));
        Step::Write(Box::new(Pending { request: Request::still_none(self.seq), written, not_written }))
    }

    fn starting(self, asked: Asked, look: &Look) -> Step {
        let rx = asked.target.rx;
        if look.holds(rx).is_some() {
            return self.runs(asked, look);
        }
        if let Some(armed) = look.armed() {
            let request = Request::armed(self.seq, &armed);
            return self.gives_up(request, asked, Failure::Armed, look.now);
        }
        if let Some(gone) = look.gave_up(rx, asked.want.seq) {
            let why = Failure::Said(gone.reason().unwrap_or_default().into());
            return self.gives_up(Request::ended(self.seq, &gone), asked, why, look.now);
        }
        if look.now - asked.since < START_MS {
            return Step::Stay(self);
        }
        match look.lets(rx) {
            Some(lets) => self.gives_up(Request::start_failed(self.seq, &lets), asked, Failure::NotStarted, look.now),
            // nobody can tell whether it runs: not taken back before that is known
            None => Step::Stay(self.to(State::TakingBack(asked, Failure::NotStarted))),
        }
    }

    fn gives_up(&self, request: Request, asked: Asked, why: Failure, now: i64) -> Step {
        let written = self.leaves(State::Failed(why), now);
        let not_written = self.to(State::TakingBack(asked, Failure::Storage));
        Step::Write(Box::new(Pending { request, written, not_written }))
    }

    /// It has the radio. That is written, so that nobody starts it again for this request
    fn runs(self, asked: Asked, look: &Look) -> Step {
        let of = |want| self.to(State::Up(Asked { want, since: look.now, ..asked.clone() }));
        match look.holds(asked.target.rx).and_then(|holds| Request::is_up(&holds, &asked.want)) {
            Some(request) => Step::Write(Box::new(Pending { written: of(request.want().clone()), not_written: of(asked.want.clone()), request })),
            None => Step::Stay(self),
        }
    }

    fn up(self, asked: Asked, look: &Look, again: bool) -> Step {
        let rx = asked.target.rx;
        let asked = match look.stays(rx, asked.want.seq) {
            Some(why) if asked.before.is_some() => asked.stays(why),
            _ => asked,
        };
        if let (Some(holds), Some(_), true) = (look.holds(rx), &asked.refused, asked.want.to.as_ref() != Some(&asked.target)) {
            let request = Request::back(self.seq, &holds, asked.target.channel.clone());
            let written = self.to(State::Up(Asked { want: request.want().clone(), ..asked.clone() }));
            return Step::Write(Box::new(Pending { request, written, not_written: self.to(State::Up(asked)) }));
        }
        // With a reason it has given up, and only puts DJI's firmware back before it lets go of its lock
        let gone = look.gave_up(rx, asked.want.seq).or_else(|| look.lets(rx).map(Gone::let_go));
        let Some(gone) = gone else {
            return if asked.want.up { Step::Stay(self) } else { self.runs(asked, look) };
        };
        if let (None, Some(crashed), Some(armed), true) = (gone.reason(), look.crashed(rx), look.not_armed(), again) {
            let request = Request::again(self.seq, &crashed, asked.target.channel.clone(), armed);
            let not_written = self.to(State::TakingBack(asked.clone(), Failure::Storage));
            return Step::Write(Box::new(Pending { not_written, ..self.asks(request, asked.target, look.now, asked.kept) }));
        }
        let ended = Ended { by_user: look.left == Some(rx), reason: gone.reason().map(str::to_owned) };
        self.ends(&gone, asked, ended, look.now)
    }

    fn ends(self, gone: &Gone<'_>, asked: Asked, ended: Ended, now: i64) -> Step {
        let (written, not_written) = (self.leaves(State::Off(ended), now), self.to(State::TakingBack(asked, Failure::Storage)));
        Step::Write(Box::new(Pending { request: Request::ended(self.seq, gone), written, not_written }))
    }

    /// When it runs by now somebody may fly with it: it stays, unless a DJI aircraft needs the radio
    fn taking_back(self, asked: Asked, why: Failure, look: &Look) -> Step {
        let rx = asked.target.rx;
        let request = if let Some(gone) = look.gave_up(rx, asked.want.seq) {
            Request::ended(self.seq, &gone)
        } else if let Some(armed) = look.armed() {
            Request::armed(self.seq, &armed)
        } else if look.holds(rx).is_some() {
            return Step::Stay(self.to(State::Up(Asked { since: look.now, ..asked })));
        } else if let Some(lets) = look.lets(rx) {
            Request::start_failed(self.seq, &lets)
        } else {
            return Step::Stay(self);
        };
        Step::Write(Box::new(Pending { request, written: self.leaves(State::Failed(why), look.now), not_written: self }))
    }

    #[cfg(test)]
    pub(crate) fn copy(&self) -> Self {
        self.to(self.state.clone())
    }

    /// The same for all that behave the same: times only as over or not, numbers only as how far back
    #[cfg(test)]
    pub(crate) fn key(&self, now: i64) -> String {
        let back = |seq: u32| self.seq.wrapping_sub(seq).min(2);
        let asked = |a: &Asked| format!("{:?} {} {} {:?} {:?}", a.target, back(a.want.seq), a.want.up, a.before, a.refused);
        let more = match &self.state {
            State::Off(_) | State::Failed(_) => String::new(),
            State::Stopping { then, since } => format!("{then:?} {}", now - since >= STOP_MS),
            State::Starting(a) => format!("{} {}", asked(a), now - a.since >= START_MS),
            State::Up(a) | State::TakingBack(a, _) => asked(a),
        };
        format!("{:?} {} {} {more} {}", self.phase(), self.owed, self.owes(), now >= self.calm)
    }

    #[cfg(test)]
    pub(crate) fn owes(&self) -> bool {
        self.owed || matches!(self.state, State::TakingBack(..))
    }
}
