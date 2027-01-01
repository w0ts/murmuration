//! Every order of events: two receivers, a disk that fails, a Home that dies, and what the aircraft do meanwhile. All states that
//! can be reached are gone through, and the rules of STAGE-D.md (section 8) are looked at in each step.

use std::collections::{HashSet, VecDeque};

use crate::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Runs {
    No,
    /// Started for this number. It takes its lock, or never will; also when it is not wanted any more
    Coming(u32),
    Yes,
    /// It has the radio, and does not listen
    Hangs,
    /// Killed: its firmware is still loaded
    Killed,
    /// It has let go, and left the radio at rest for the other one (radio_between.h)
    Between,
}

impl Runs {
    fn has_radio(self) -> bool {
        matches!(self, Self::Yes | Self::Hangs | Self::Killed)
    }
}

#[derive(Clone, Copy, Debug)]
struct Receiver {
    runs: Runs,
    /// What the part in DJI's user interface has served; 0 after that has started again (radio_obey.h)
    served: u32,
}

/// What cannot be read at the moment
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Hidden {
    Nothing,
    Lock(usize),
    Note(usize),
    ReceiversFlying,
    Flying,
}

#[derive(Debug)]
struct World {
    now: i64,
    disk: Disk,
    disk_fails: bool,
    /// It breaks off in the middle of a "none"
    disk_halves: bool,
    rx: [Receiver; 2],
    armed: bool,
    hidden: Hidden,
    link: Link,
    /// As it was at the last choice
    then: Link,
    /// true: only another channel is refused
    reason: Option<(u32, usize, bool)>,
    home: Option<Switch>,
    /// From one to the other without DJI's firmware: switched on, and what the file says of it
    quick: bool,
    next: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Round,
    /// Home lets a receiver that crashed go on
    RoundAgain,
    /// Until what was only just asked for has come or never will
    Calm,
    /// Until the limit of this state is over
    Late,
    Choose(usize, &'static str, Because),
    Stop,
    StopAnyway,
    StopArmed,
    StopListening,
    /// The receiver looks at the file
    Obeys(usize),
    Comes(usize),
    NeverComes(usize),
    Ends(usize),
    Hangs(usize),
    Dies(usize),
    Restored(usize),
    SaysWhy(usize),
    Refuses(usize),
    DiskFails,
    DiskHalves,
    DiskWorks,
    WantDamaged,
    HomeDies,
    HomeStarts,
    DjiUiStarts,
    Arms,
    Disarms,
    Hides(Hidden),
    LinkIs(Link),
}
use Event::*;

const FREE: Link = Link { connected: Sure::No, losses: Some(0) };
const LINKED: Link = Link { connected: Sure::Yes, losses: Some(0) };
const LOST: Link = Link { connected: Sure::No, losses: Some(1) };
const SILENT: Link = Link { connected: Sure::Unknown, losses: None };

impl World {
    fn new(quick: bool) -> Self {
        let rx = Receiver { runs: Runs::No, served: 0 };
        let mut w = Self {
            now: 1_000_000,
            disk: Disk::Nothing,
            disk_fails: false,
            disk_halves: false,
            rx: [rx; 2],
            armed: false,
            hidden: Hidden::Nothing,
            link: FREE,
            then: FREE,
            reason: None,
            home: None,
            quick,
            next: None,
        };
        w.apply(HomeStarts);
        w
    }

    fn copy(&self) -> Self {
        Self { disk: self.disk.clone(), home: self.home.as_ref().map(Switch::copy), ..*self }
    }

    fn look(&self) -> Look {
        let of = |yes: bool, hidden: bool| {
            if hidden {
                Sure::Unknown
            } else if yes {
                Sure::Yes
            } else {
                Sure::No
            }
        };
        let place = |i: usize| Place {
            lock: of(matches!(self.rx[i].runs, Runs::Yes | Runs::Hangs), self.hidden == Hidden::Lock(i)),
            note: of(self.rx[i].runs.has_radio() || self.rx[i].runs == Runs::Between, self.hidden == Hidden::Note(i)),
            between: self.rx[i].runs == Runs::Between && self.hidden != Hidden::Note(i),
            quick: self.quick,
            flying: of(false, i == 0 && self.hidden == Hidden::ReceiversFlying),
        };
        Look {
            places: vec![place(0), place(1)],
            flying: of(self.armed, self.hidden == Hidden::Flying),
            reason: self.reason.map(|(seq, i, stays)| Reason { seq, rx: Rx(i), stays, text: "why".into() }),
            left: None,
            link: self.link,
            now: self.now,
        }
    }

    fn named(&self) -> Option<(u32, usize, bool)> {
        let Disk::Whole(w) = &self.disk else { return None };
        w.to.as_ref().map(|t| (w.seq, t.rx.0, w.up))
    }

    /// Home's writer, with the rules for what it is given
    fn write(&mut self, pending: Pending, because: Event) {
        let (want, before) = (pending.request().want().clone(), self.named());
        let user = matches!(because, Choose(..) | Stop | StopAnyway | StopArmed | StopListening);
        if let Some(t) = &want.to {
            let others_free = (0..2).all(|i| i == t.rx.0 || !self.rx[i].runs.has_radio());
            let same = before.is_some_and(|(_, i, _)| i == t.rx.0) || self.rx[t.rx.0].runs != Runs::Killed || because == RoundAgain;
            if because == RoundAgain && !want.up && before.is_some_and(|b| b.2) {
                assert!(self.rx[t.rx.0].runs == Runs::Killed && before.is_some_and(|b| b.1 == t.rx.0), "9: asked again, and it has not crashed");
            }
            if !want.up {
                assert!(!self.armed && !matches!(self.hidden, Hidden::Flying | Hidden::ReceiversFlying), "2: named while armed or not known");
                let came = [LINKED, LOST].contains(&self.link) && self.link != self.then;
                assert!(before.is_some() || !came, "6: started although an aircraft came");
                assert!(self.rx.iter().all(|r| r.served != want.seq), "7: a number twice");
                assert!(others_free && same, "3: named while another one has the radio");
            }
        } else if let Some((seq, i, _)) = before {
            let holds = matches!(self.rx[i].runs, Runs::Yes | Runs::Hangs);
            assert!(!holds || user || self.armed || self.reason == Some((seq, i, false)), "4: taken from one that runs");
        }
        if self.disk_halves && want.to.is_none() {
            (self.disk, self.next) = (Disk::Half { seq: want.seq }, None);
            self.home = Some(pending.begun());
            return;
        }
        let fails = self.disk_fails || self.disk_halves;
        if !fails {
            if pending.request().forgets_the_end() {
                self.reason = None;
            }
            self.next = pending.request().next().map(|rx| rx.0).filter(|_| self.quick);
            self.disk = Disk::Whole(want);
        }
        self.home = Some(pending.answered(!fails));
    }

    fn step(&mut self, step: Step, because: Event) {
        match step {
            Step::Stay(s) => self.home = Some(s),
            Step::Write(p) => self.write(*p, because),
        }
    }

    /// radio_obey_step() in the receivers
    fn obeys(&mut self, i: usize) {
        // not whole: the last one stands (radio_wanted_now), and one that has read none yet does nothing
        if !matches!(self.disk, Disk::Whole(_)) {
            return;
        }
        let wanted = self.named().filter(|w| w.1 == i);
        // radio_between_step(): nobody comes any more, or the next one has said why it cannot
        let (straight_on, comes) = (self.next.is_some_and(|n| n != i), self.next.or(self.named().map(|n| n.1)).is_some());
        let gave_up = self.named().is_some_and(|n| self.reason == Some((n.0, n.1, false)));
        if self.rx[i].runs == Runs::Between && (!comes || gave_up) {
            self.rx[i].runs = Runs::No;
        }
        let r = &mut self.rx[i];
        match (wanted, r.runs) {
            (None, Runs::Yes) => r.runs = if straight_on { Runs::Between } else { Runs::No },
            (Some((seq, _, up)), runs) if seq != r.served => {
                let running = ![Runs::No, Runs::Killed, Runs::Between].contains(&runs);
                let goes_on = up && (!running || r.served == 0);
                r.served = seq;
                if !goes_on && !running {
                    r.runs = Runs::Coming(seq);
                }
            }
            _ => {}
        }
    }

    /// Whether it can happen now; then it has
    fn apply(&mut self, e: Event) -> bool {
        let runs = |w: &Self, i: usize| w.rx[i].runs;
        match e {
            Round | RoundAgain | Calm | Late => {
                if e == Calm {
                    // none of them needs longer from the word to its lock
                    let named = self.named().map(|n| n.0);
                    if self.rx.iter().any(|r| matches!(r.runs, Runs::Coming(seq) if Some(seq) != named)) {
                        return false;
                    }
                }
                self.now += match e {
                    Round | RoundAgain => 0,
                    Calm => CALM_MS,
                    _ => STOP_MS,
                };
                if e == Late && self.rx.iter().any(|r| matches!(r.runs, Runs::Coming(_))) && self.named().is_none() {
                    return false;
                }
                if e == Late && !self.rx.iter().any(|r| matches!(r.runs, Runs::Coming(_))) {
                    // RADIO_KEEP_MS is over
                    self.rx.iter_mut().filter(|r| r.runs == Runs::Between).for_each(|r| r.runs = Runs::No);
                }
                let Some(home) = self.home.take() else { return !matches!(e, Round | RoundAgain) };
                let step = home.step(&self.look(), e == RoundAgain);
                self.step(step, e);
            }
            Choose(i, name, because) => {
                let Some(home) = self.home.take() else { return false };
                let target = Target { rx: Rx(i), channel: Channel::new(name, 5806).unwrap() };
                let look = self.look();
                match home.choose(Next::new(target, because, look.link), &look) {
                    Choice::Ask(p) => {
                        self.then = self.link; // a choice that is refused leaves the one before it
                        self.write(*p, e);
                    }
                    Choice::Refused(home) => self.home = Some(home),
                }
            }
            Stop | StopAnyway | StopArmed => {
                let look = self.look();
                let Some(target) = self.home.as_ref().and_then(|h| h.target()).map(|t| t.rx) else { return false };
                let stop = match e {
                    Stop => crate::Stop::of(&look),
                    StopAnyway => crate::Stop::anyway(crate::StopAnyway { rx: target }, &look),
                    _ => crate::Stop::armed(crate::StopArmed { rx: target }, &look),
                };
                let (Some(stop), Some(home)) = (stop, self.home.take()) else { return false };
                let p = home.stop(stop, self.now);
                self.write(p, e);
            }
            StopListening => {
                let listens = matches!(&self.disk, Disk::Whole(w) if w.to.as_ref().is_some_and(|t| ["scan", "probe"].contains(&t.channel.name())));
                let Some(home) = self.home.take() else { return false };
                match home.stop_listening(self.now) {
                    Choice::Ask(p) => {
                        assert!(listens || !matches!(self.disk, Disk::Whole(_)), "8: a channel was ended as a scan");
                        self.write(*p, e);
                    }
                    Choice::Refused(home) => {
                        self.home = Some(home);
                        return false;
                    }
                }
            }
            Obeys(i) => self.obeys(i),
            Comes(i) => {
                let Runs::Coming(_) = runs(self, i) else { return false };
                self.rx[i].runs = Runs::Yes;
                // radio_between_over()
                self.rx.iter_mut().filter(|r| r.runs == Runs::Between).for_each(|r| r.runs = Runs::No);
            }
            NeverComes(i) => {
                let Runs::Coming(_) = runs(self, i) else { return false };
                self.rx[i].runs = Runs::No;
            }
            Ends(i) if runs(self, i) == Runs::Yes || runs(self, i) == Runs::Hangs => self.rx[i].runs = Runs::No,
            Hangs(i) if runs(self, i) == Runs::Yes => self.rx[i].runs = Runs::Hangs,
            Dies(i) if runs(self, i) == Runs::Yes || runs(self, i) == Runs::Hangs => self.rx[i].runs = Runs::Killed,
            Restored(i) if runs(self, i) == Runs::Killed => self.rx[i].runs = Runs::No,
            SaysWhy(i) => {
                let Some((seq, named, _)) = self.named() else { return false };
                if named != i || !matches!(runs(self, i), Runs::Coming(_) | Runs::Yes) || self.reason.is_some() {
                    return false;
                }
                self.reason = Some((seq, i, false));
            }
            Refuses(i) => {
                let Some((seq, named, _)) = self.named() else { return false };
                if named != i || runs(self, i) != Runs::Yes || self.rx[i].served != seq || self.reason.is_some() {
                    return false;
                }
                self.reason = Some((seq, i, true));
            }
            DiskFails => self.disk_fails = true,
            DiskHalves => self.disk_halves = true,
            DiskWorks => (self.disk_fails, self.disk_halves) = (false, false),
            WantDamaged => (self.disk, self.next) = (Disk::Damaged, None),
            HomeDies => self.home = None,
            HomeStarts if self.home.is_none() => {
                self.now += 1000; // no program is there sooner
                let step = Switch::begin(self.disk.clone(), &self.look());
                self.step(step, e);
            }
            DjiUiStarts => self.rx.iter_mut().for_each(|r| r.served = 0),
            Arms => self.armed = true,
            Disarms => self.armed = false,
            Hides(what) => self.hidden = what,
            LinkIs(link) => self.link = link,
            _ => return false,
        }
        assert!(self.rx.iter().filter(|r| r.runs.has_radio()).count() < 2, "1: two have the radio");
        true
    }

    fn key(&self) -> String {
        let last = self.home.as_ref().map(Switch::seq).or(self.named().map(|n| n.0)).unwrap_or(0);
        let named = self.named().map(|n| n.0);
        // only this counts: none, the number that is there now, one that is still to come, or an old one
        let number = |seq: u32| match seq {
            0 => '0',
            _ if Some(seq) == named => 'n',
            _ if seq > last => 'c',
            _ => 'o',
        };
        let rx = self.rx.map(|r| match r.runs {
            Runs::Coming(seq) => format!("coming {} {}", number(seq), number(r.served)),
            runs => format!("{runs:?} {}", number(r.served)),
        });
        let disk = match &self.disk {
            Disk::Whole(w) => format!("{:?} {} {}", w.to, w.up, last == w.seq),
            Disk::Half { seq } => format!("half {}", last == *seq),
            other => format!("{other:?}"),
        };
        let home = self.home.as_ref().map(|h| h.key(self.now));
        let reason = self.reason.map(|(seq, i, stays)| (number(seq), i, stays));
        format!(
            "{disk} {} {} {:?} {rx:?} {} {:?} {:?} {reason:?} {home:?} {:?}",
            self.disk_fails, self.disk_halves, self.then, self.armed, self.hidden, self.link, self.next
        )
    }

    /// 5: once disk and receivers behave, a few rounds later something runs or nothing does, and nothing is owed
    fn settles(&self) {
        let mut w = self.copy();
        w.apply(DiskWorks);
        w.apply(Hides(Hidden::Nothing));
        w.apply(Disarms);
        w.apply(HomeStarts);
        for _ in 0..6 {
            for i in 0..2 {
                let named = w.named().is_some_and(|n| n.1 == i);
                w.apply(if named { Comes(i) } else { NeverComes(i) });
                w.apply(Restored(i));
                if w.rx[i].runs == Runs::Hangs && !named {
                    w.apply(Ends(i));
                }
                w.apply(Obeys(i));
            }
            w.apply(Round);
            w.apply(Calm);
        }
        w.apply(Late);
        w.apply(Obeys(0));
        w.apply(Obeys(1));
        w.apply(Round);
        let home = w.home.as_ref().unwrap();
        assert!(matches!(home.phase(), Phase::Off | Phase::Up | Phase::Failed) && !home.owes(), "5: does not settle: {w:?}");
        // a file that others have damaged, before the receiver has read the last request: the user's next word ends what runs
        let unknown = w.disk == Disk::Damaged;
        assert!(unknown || home.phase() != Phase::Up || w.named().is_some_and(|n| n.2), "5: it does not say that it runs: {w:?}");
        assert!(w.rx.iter().all(|r| r.runs != Runs::Between), "10: the radio stays without DJI's firmware: {w:?}");
        let running = w.rx.iter().filter(|r| r.runs.has_radio()).count();
        assert!(unknown || (running == 1) == (home.phase() == Phase::Up), "5: Home does not know what runs: {w:?}");
    }
}

/// All that can be reached with these events. Returns how many states there are
fn all_orders(events: &[Event], quick: bool) -> usize {
    let first = World::new(quick);
    let mut seen = HashSet::from([first.key()]);
    let mut open = VecDeque::from([(first, Vec::new())]);
    while let Some((world, path)) = open.pop_front() {
        for &e in events {
            let path: Vec<Event> = path.iter().copied().chain([e]).collect();
            let mut next = world.copy();
            let told = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let done = next.apply(e);
                let new = done && seen.insert(next.key());
                if new {
                    next.settles();
                }
                new
            }));
            match told {
                Ok(true) => open.push_back((next, path)),
                Ok(false) => {}
                Err(_) => panic!("after {path:?} from {world:?}"),
            }
        }
    }
    seen.len()
}

const USUAL: [Event; 22] = [
    Round,
    RoundAgain,
    Calm,
    Late,
    Choose(0, "R1", Because::UserSaid),
    Choose(1, "R1", Because::UserSaid),
    Stop,
    Obeys(0),
    Obeys(1),
    Comes(0),
    Comes(1),
    NeverComes(0),
    NeverComes(1),
    Ends(0),
    Ends(1),
    Hangs(0),
    Dies(0),
    Dies(1),
    Restored(0),
    Restored(1),
    HomeDies,
    HomeStarts,
];

fn with(more: &[Event]) -> usize {
    all_orders(&[&USUAL, more].concat(), false)
}

#[test]
fn a_disk_that_fails() {
    let n = with(&[DiskFails, DiskWorks, DjiUiStarts, SaysWhy(0), SaysWhy(1)]);
    println!("a disk that fails: {n} states");
}

#[test]
fn armed_and_what_cannot_be_read() {
    let hidden = [Hidden::Nothing, Hidden::Lock(0), Hidden::Note(1), Hidden::ReceiversFlying, Hidden::Flying].map(Hides);
    let n = with(&[&hidden[..], &[Arms, Disarms, DiskFails, DiskWorks, StopAnyway, StopArmed]].concat());
    println!("armed, and what cannot be read: {n} states");
}

#[test]
fn scans_and_looks() {
    let n = with(&[Choose(0, "scan", Because::UserSaid), Choose(0, "probe", Because::DjiFree), Choose(0, "R2", Because::ReceiverHadIt), DiskFails, DiskWorks]);
    println!("scans and looks: {n} states");
}

#[test]
fn a_scan_in_flight() {
    let n = with(&[
        Choose(0, "scan", Because::UserSaid),
        Choose(0, "probe", Because::DjiFree),
        StopListening,
        Arms,
        Disarms,
        Hides(Hidden::Flying),
        Hides(Hidden::Nothing),
    ]);
    println!("a scan in flight: {n} states");
}

#[test]
fn aircraft_come_and_go() {
    let n = with(&[LinkIs(FREE), LinkIs(LINKED), LinkIs(LOST), LinkIs(SILENT)]);
    println!("aircraft come and go: {n} states");
}

/// Straight from one to the other: it breaks off anywhere, and a DJI aircraft comes or is armed meanwhile
#[test]
fn straight_on() {
    let usual = |more: &[Event]| all_orders(&[&USUAL, more].concat(), true);
    let n = usual(&[LinkIs(FREE), LinkIs(LINKED), LinkIs(LOST), Arms, Disarms]);
    println!("straight on, aircraft: {n} states");
    let n = usual(&[DiskFails, DiskWorks, DjiUiStarts, SaysWhy(0), SaysWhy(1), WantDamaged]);
    println!("straight on, a disk that fails: {n} states");
    let n = usual(&[Hides(Hidden::Nothing), Hides(Hidden::Lock(0)), Hides(Hidden::Note(1)), Choose(0, "scan", Because::UserSaid), StopListening]);
    println!("straight on, what cannot be read: {n} states");
}

/// It is used at all: the next one is named while the first one's note still says that the radio rests
#[test]
fn straight_on_is_quick() {
    for quick in [false, true] {
        let mut w = World::new(quick);
        for e in [Choose(0, "R1", Because::UserSaid), Round, Calm, Round, Obeys(0), Comes(0), Round, Choose(1, "R1", Because::ReceiverHadIt), Obeys(0)] {
            w.apply(e);
        }
        assert_eq!(w.rx[0].runs, if quick { Runs::Between } else { Runs::No });
        w.apply(Calm);
        assert_eq!(w.named().map(|n| n.1), Some(1));
    }
}

/// An aircraft came in between: nobody is named, and DJI's firmware goes back
#[test]
fn an_aircraft_in_between() {
    for came in [LinkIs(LINKED), LinkIs(LOST), Arms] {
        let mut w = World::new(true);
        for e in
            [Choose(0, "R1", Because::UserSaid), Round, Calm, Round, Obeys(0), Comes(0), Round, Choose(1, "R1", Because::ReceiverHadIt), Obeys(0), came, Calm]
        {
            w.apply(e);
        }
        assert!(w.named().is_none() && w.next.is_none(), "{came:?}: {w:?}");
        w.apply(Obeys(0));
        assert_eq!(w.rx[0].runs, Runs::No, "{came:?}");
    }
}

/// Another channel is refused, and the disk fails meanwhile
#[test]
fn a_refused_change() {
    let n = with(&[Choose(0, "R2", Because::ReceiverHadIt), Refuses(0), DiskFails, DiskWorks, DjiUiStarts]);
    println!("a refused change: {n} states");
    let mut w = World::new(false);
    for e in [Choose(0, "R1", Because::UserSaid), Round, Calm, Round, Obeys(0), Comes(0), Round, Choose(0, "R2", Because::ReceiverHadIt), Obeys(0), Round] {
        w.apply(e);
    }
    let on = |w: &World| {
        (w.named(), w.home.as_ref().and_then(|h| h.target()).map(|t| t.channel.name().to_owned()), w.home.as_ref().and_then(|h| h.refused()).is_some())
    };
    let asked = w.named().unwrap().0;
    for e in [Refuses(0), DiskFails, Round, Round] {
        w.apply(e);
    }
    assert_eq!(on(&w), (Some((asked, 0, true)), Some("R1".into()), true), "the last whole one stays");
    w.apply(DiskWorks);
    w.apply(Round);
    assert_eq!(on(&w), (Some((asked + 1, 0, true)), Some("R1".into()), true));
    w.apply(Obeys(0));
    w.apply(Round);
    assert_eq!((w.named(), w.rx[0].runs), (Some((asked + 1, 0, true)), Runs::Yes), "once");
}

/// "None" breaks off in the middle, over and over, and Home dies meanwhile
#[test]
fn a_none_by_halves() {
    let n = with(&[DiskHalves, DiskWorks, DjiUiStarts, SaysWhy(0)]);
    println!("a none by halves: {n} states");
    let n = all_orders(&[&USUAL[..], &[DiskHalves, DiskWorks]].concat(), true);
    println!("a none by halves, straight on: {n} states");
}

#[test]
fn a_damaged_file() {
    let n = with(&[WantDamaged, DjiUiStarts]);
    println!("a damaged file: {n} states");
}
