//! Every request has a reason, and each reason its own way to make one

use crate::look::{AllFree, Armed, Crashed, Gone, Holds, Lets, Link, Look, NotArmed, SameLink};
use crate::want::{Channel, Rx, Target, Want};

/// Why a receiver may be asked for
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Because {
    /// DJI's link had no aircraft, and had lost none that nobody answered for
    DjiFree,
    /// To the question whether the aircraft is on the ground
    UserSaid,
    /// The radio was not DJI's
    ReceiverHadIt,
    /// By itself: nobody is there who could be asked
    BackAfterCrash,
}

/// What the user has chosen, and what was known then
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Next {
    target: Target,
    because: Because,
    link: Link,
}

impl Next {
    /// `link`: DJI's in the round of the choice; after a question, what the question showed
    pub fn new(target: Target, because: Because, link: Link) -> Self {
        Self { target, because, link }
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    pub fn because(&self) -> Because {
        self.because
    }

    pub(crate) fn link(&self) -> Link {
        self.link
    }
}

/// The user's Yes to "It is not known whether an aircraft is armed. Stop it?"
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StopAnyway {
    pub rx: Rx,
}

/// The user's Yes to "An aircraft is armed. Stop it?": DJI's own menu needs the radio
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StopArmed {
    pub rx: Rx,
}

/// Our own request that stands is a scan or a look: nobody flies with it. Made only by the switch
#[derive(Debug)]
pub struct ScanOrLook<'a> {
    _asked: &'a Target,
}

impl<'a> ScanOrLook<'a> {
    pub(crate) fn of(asked: &'a Target) -> Option<Self> {
        (asked.channel.is_scan() || asked.channel.is_probe()).then_some(Self { _asked: asked })
    }
}

/// The user may end what runs
#[derive(Debug)]
pub struct Stop<'a> {
    _look: &'a Look,
}

impl<'a> Stop<'a> {
    pub fn of(look: &'a Look) -> Option<Self> {
        look.not_armed().map(|_| Self { _look: look })
    }

    /// Not when something says armed, nor when another one runs now than the question was about
    pub fn anyway(said: StopAnyway, look: &'a Look) -> Option<Self> {
        (look.armed().is_none() && look.holds(said.rx).is_some()).then_some(Self { _look: look })
    }

    /// Whatever is armed. Not when another one runs now than the question was about
    pub fn armed(said: StopArmed, look: &'a Look) -> Option<Self> {
        look.holder().is_none_or(|rx| rx == said.rx).then_some(Self { _look: look })
    }
}

/// Everything is free, and nothing was asked for within the last seconds
#[derive(Debug)]
pub struct Quiet<'a> {
    _free: AllFree<'a>,
}

impl<'a> Quiet<'a> {
    /// `calm`: one that was only just asked for has come until then, or never will
    pub(crate) fn since(calm: i64, now: i64, free: AllFree<'a>) -> Option<Self> {
        (now >= calm).then_some(Self { _free: free })
    }
}

/// What is to be written. Each of these gets the number of the last one
#[derive(Debug)]
pub struct Request {
    want: Want,
    /// `left` and `why` of an earlier start go before it is written
    first: bool,
    /// Only with "none": this one is to be asked for as soon as the radio is free
    next: Option<Rx>,
}

impl Request {
    pub fn want(&self) -> &Want {
        &self.want
    }

    pub fn forgets_the_end(&self) -> bool {
        self.first
    }

    pub fn next(&self) -> Option<Rx> {
        self.next
    }

    fn name(last: u32, target: Target) -> Self {
        Self { want: Want { seq: last.wrapping_add(1), to: Some(target), up: false }, first: true, next: None }
    }

    fn none(last: u32) -> Self {
        Self { want: Want { seq: last.wrapping_add(1), to: None, up: false }, first: false, next: None }
    }

    pub(crate) fn start(last: u32, next: &Next, _: Quiet<'_>, _: NotArmed<'_>, _: SameLink<'_>) -> Self {
        Self::name(last, next.target.clone())
    }

    /// The one that holds the radio, on another channel
    pub(crate) fn change(last: u32, holds: &Holds<'_>, to: Channel, _: NotArmed<'_>) -> Self {
        Self::name(last, Target { rx: holds.rx(), channel: to })
    }

    /// It has refused another one: the channel that its picture is on. It runs, so nobody starts it for this
    pub(crate) fn back(last: u32, holds: &Holds<'_>, on: Channel) -> Self {
        let asked = Self::name(last, Target { rx: holds.rx(), channel: on });
        Self { want: Want { up: true, ..asked.want }, ..asked }
    }

    /// The rest of a "none" that was not written to its end. The user's word for it was given then
    pub(crate) fn stop_again(last: u32, next: Option<Rx>) -> Self {
        Self { next, ..Self::none(last) }
    }

    /// Also while the scan is still starting: the same receiver, and nobody else is asked
    pub(crate) fn scan_to_channel(last: u32, scan: &Want, to: Channel, _: NotArmed<'_>) -> Option<Self> {
        let rx = scan.to.as_ref().filter(|t| t.channel.is_scan())?.rx;
        Some(Self::name(last, Target { rx, channel: to }))
    }

    /// By itself, with the radio that it has. No "none" in between, or DJI's link would come back, and be lost again
    pub(crate) fn again(last: u32, crashed: &Crashed<'_>, to: Channel, _: NotArmed<'_>) -> Self {
        Self::name(last, Target { rx: crashed.rx(), channel: to })
    }

    /// The same request, now served
    pub(crate) fn is_up(holds: &Holds<'_>, asked: &Want) -> Option<Self> {
        let mine = asked.to.as_ref().is_some_and(|t| t.rx == holds.rx());
        mine.then(|| Self { want: Want { up: true, ..asked.clone() }, first: false, next: None })
    }

    pub(crate) fn user_stops(last: u32, _: Stop<'_>, next: Option<Rx>) -> Self {
        Self { next, ..Self::none(last) }
    }

    /// Also while an aircraft is armed, or nobody can tell: every "armed" is about a DJI aircraft, and this gives the radio back to it
    pub(crate) fn listening_ends(last: u32, _: &ScanOrLook<'_>) -> Self {
        Self::none(last)
    }

    pub(crate) fn ended(last: u32, _: &Gone<'_>) -> Self {
        Self::none(last)
    }

    pub(crate) fn start_failed(last: u32, _: &Lets<'_>) -> Self {
        Self::none(last)
    }

    /// Only for one that is starting or being taken back
    pub(crate) fn armed(last: u32, _: &Armed<'_>) -> Self {
        Self::none(last)
    }

    /// Nobody was named before. As in C, every failure is a request of its own
    pub(crate) fn still_none(last: u32) -> Self {
        Self::none(last)
    }
}
