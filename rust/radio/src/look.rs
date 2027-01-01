//! What there is in one round, and the proofs that can be had of it

use crate::want::Rx;

/// "Cannot tell" counts as taken, and as not known to be disarmed
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sure {
    Yes,
    No,
    Unknown,
}

/// What a receiver's folder says
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    /// It runs, and has the radio or is about to take it
    pub lock: Sure,
    /// Its firmware is loaded still, also when it was killed
    pub note: Sure,
    /// The note says that the radio rests in its ROM, at another receiver's disposal. Its lock is free
    pub between: bool,
    /// It can take the radio from that state, and that is switched on
    pub quick: bool,
    /// The file `flying`: it knows of a DJI aircraft that is armed. Never its own
    pub flying: Sure,
}

/// DJI's own link
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Link {
    pub connected: Sure,
    /// How often an aircraft was lost since power-on; None: not known
    pub losses: Option<u32>,
}

/// A receiver's own words why it cannot start or go on
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reason {
    /// Of the request that it is about
    pub seq: u32,
    pub rx: Rx,
    /// Only another channel is refused: the picture that was on goes on
    pub stays: bool,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Look {
    /// One for each receiver: [`Rx`] is the place in here
    pub places: Vec<Place>,
    /// Home's own file `flying`. DJI's "armed: not known" is a No here: nobody says so
    pub flying: Sure,
    pub reason: Option<Reason>,
    /// The one that the user has ended outside of Home
    pub left: Option<Rx>,
    pub link: Link,
    /// ms, of a clock that only goes on
    pub now: i64,
}

/// No receiver has the radio, nor has left its firmware on it
#[derive(Debug)]
pub struct AllFree<'a> {
    _look: &'a Look,
}

/// This receiver holds its lock
#[derive(Debug)]
pub struct Holds<'a> {
    rx: Rx,
    _look: &'a Look,
}

/// The lock was looked at, and this receiver does not hold it
#[derive(Debug)]
pub struct Lets<'a> {
    rx: Rx,
    _look: &'a Look,
}

/// Nothing says armed, and every file that could was read
#[derive(Debug)]
pub struct NotArmed<'a> {
    _look: &'a Look,
}

/// A DJI aircraft is armed: it needs the radio
#[derive(Debug)]
pub struct Armed<'a> {
    _look: &'a Look,
}

/// This receiver has said why it gives up, or it ran and has let go
#[derive(Debug)]
pub struct Gone<'a> {
    rx: Rx,
    reason: Option<&'a str>,
}

/// It ran and was killed: its lock is free, and its firmware is on the radio still. DJI's link cannot have come back
#[derive(Debug)]
pub struct Crashed<'a> {
    rx: Rx,
    _look: &'a Look,
}

/// No aircraft has come to DJI's link since the choice, nor come and gone
#[derive(Debug)]
pub struct SameLink<'a> {
    _look: &'a Look,
}

impl Holds<'_> {
    pub fn rx(&self) -> Rx {
        self.rx
    }
}

impl Crashed<'_> {
    pub fn rx(&self) -> Rx {
        self.rx
    }
}

impl<'a> Gone<'a> {
    pub fn rx(&self) -> Rx {
        self.rx
    }

    pub fn reason(&self) -> Option<&'a str> {
        self.reason
    }

    /// For one that ran
    pub(crate) fn let_go(lets: Lets<'a>) -> Self {
        Self { rx: lets.rx, reason: None }
    }
}

impl Look {
    fn lock(&self, rx: Rx) -> Sure {
        self.places.get(rx.0).map_or(Sure::Unknown, |p| p.lock)
    }

    /// Who has it, or has left its firmware on it. Cannot tell: that one
    pub fn holder(&self) -> Option<Rx> {
        let first = |of: fn(&Place) -> Sure| self.places.iter().position(|p| of(p) != Sure::No).map(Rx);
        first(|p| p.lock).or_else(|| first(|p| p.note))
    }

    pub fn all_free(&self) -> Option<AllFree<'_>> {
        self.holder().is_none().then_some(AllFree { _look: self })
    }

    /// The same for this receiver: when it can go straight on, a radio at rest is free too
    pub fn free_for(&self, rx: Rx) -> Option<AllFree<'_>> {
        let free = |p: &Place| p.lock == Sure::No && (p.note == Sure::No || p.between);
        let straight_on = self.places.get(rx.0).is_some_and(|p| p.quick) && self.places.iter().all(free);
        straight_on.then_some(AllFree { _look: self }).or_else(|| self.all_free())
    }

    pub fn holds(&self, rx: Rx) -> Option<Holds<'_>> {
        (self.lock(rx) == Sure::Yes).then_some(Holds { rx, _look: self })
    }

    pub fn lets(&self, rx: Rx) -> Option<Lets<'_>> {
        (self.lock(rx) == Sure::No).then_some(Lets { rx, _look: self })
    }

    /// Not when the user ended it, and not when it cannot be told whether DJI's firmware is back
    pub fn crashed(&self, rx: Rx) -> Option<Crashed<'_>> {
        let marked = self.places.get(rx.0).is_some_and(|p| p.lock == Sure::No && p.note == Sure::Yes);
        (marked && self.left != Some(rx)).then_some(Crashed { rx, _look: self })
    }

    fn flying(&self) -> impl Iterator<Item = Sure> + '_ {
        self.places.iter().map(|p| p.flying).chain([self.flying])
    }

    pub fn not_armed(&self) -> Option<NotArmed<'_>> {
        self.flying().all(|a| a == Sure::No).then_some(NotArmed { _look: self })
    }

    pub fn armed(&self) -> Option<Armed<'_>> {
        self.flying().any(|a| a == Sure::Yes).then_some(Armed { _look: self })
    }

    /// It has given up this very request
    pub fn gave_up(&self, rx: Rx, seq: u32) -> Option<Gone<'_>> {
        self.reason.as_ref().filter(|r| r.rx == rx && r.seq == seq && !r.stays).map(|r| Gone { rx, reason: Some(&r.text) })
    }

    /// It cannot change to the channel of this very request, and goes on with the one before
    pub fn stays(&self, rx: Rx, seq: u32) -> Option<&str> {
        self.reason.as_ref().filter(|r| r.rx == rx && r.seq == seq && r.stays).map(|r| r.text.as_str())
    }

    /// `then`: DJI's link when the user chose, or was asked
    pub fn same_link(&self, then: Link) -> Option<SameLink<'_>> {
        let came = self.link.connected == Sure::Yes && then.connected != Sure::Yes;
        let lost = self.link.losses.is_some_and(|n| n > then.losses.unwrap_or(0));
        (!came && !lost).then_some(SameLink { _look: self })
    }
}
