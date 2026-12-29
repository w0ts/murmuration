//! The goggles' addresses `<name>.local`: the one that all goggles have, their own, and one that never changes. Who may use a name, what is said when
//! somebody else has it already, and what is answered (RFC 6762, 6 to 9). Nothing here sends or waits: see [`crate::hosts`].

use std::cmp::Ordering;
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use tg_plugin::name::numbered;

use crate::mdns::{
    header, name, response, same, write, Name, Reader, Record, Reply, A, ANY, FOR_HOSTS, INTERNET,
    NSEC, QUESTIONS_MAX, RECORDS_MAX, TOP,
};

/// An address of version 6.
const AAAA: u16 = 28;
const LOOKS: u32 = 3;
const BETWEEN_LOOKS: Duration = Duration::from_millis(250);
/// Goggles that were switched on together do not all ask at the same moment.
const APART: u32 = 250;
/// Some were not listening the first time.
const AGAIN: Duration = Duration::from_secs(1);
/// Shorter than others remember it: a computer that never hears our answers still knows us.
const EVERY: Duration = Duration::from_secs(60);
/// The other one was a little ahead: it has the name by then, and says so.
const LETS_GO_FIRST: Duration = Duration::from_secs(1);
const NUMBERS_MAX: u32 = 9;
/// So often a name is asked for again after somebody else used it, too.
const QUARRELS_MAX: u32 = 3;
/// A name that somebody else may have by now is not shown for longer: a password could go to them.
const DOUBT: Duration = Duration::from_secs(2);
/// The pause before the next number, after somebody took a name that was ours. Each time it is twice as long.
const PAUSE: Duration = Duration::from_secs(1);
const PAUSE_MAX: Duration = Duration::from_secs(60);
/// Said so often, once in [`EVERY`], without a quarrel: what was before is forgotten.
const PEACE: u32 = 10;
/// All numbers were taken: somebody says so to everything.
const RESTS: Duration = Duration::from_secs(60);
/// A simple program must not keep an answer for longer (RFC 6762, 6.7).
const FOR_SIMPLE: u32 = 10;

/// Without `.local`. Empty: not yet, or somebody else has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Held {
    /// The one that all goggles have, maybe with a number.
    pub shared: String,
    pub own: String,
    /// What only this device has, whatever the user calls it. Services say that they are there, so that no quarrel about a name ends
    /// them.
    pub device: String,
}

impl Held {
    /// Each one once, the easiest first.
    pub fn all(&self) -> Vec<String> {
        let mut all: Vec<String> = vec![];
        for name in [&self.shared, &self.own, &self.device] {
            if !name.is_empty() && !all.contains(name) {
                all.push(name.clone());
            }
        }
        all
    }
}

pub struct Names {
    address: Ipv4Addr,
    wanted: Held,
    /// One for each of [`Held::all`].
    claims: Vec<Claim>,
}

struct Claim {
    /// Without a number.
    wanted: String,
    /// From 2 on it is a part of the name.
    number: u32,
    state: State,
    /// It was ours, and is not in doubt for too long.
    is_held: bool,
    /// Since when somebody else may have it.
    doubt: Option<Instant>,
    quarrels: u32,
    /// Another one that asked for it, too, was let go first already.
    has_waited: bool,
    /// So often it was ours and somebody took it.
    lost: u32,
}

#[derive(Clone, Copy)]
enum State {
    /// Is somebody there with it? Asked so many times.
    Asks(u32, Instant),
    /// Said so many times.
    Ours(u32, Instant),
    Rests(Instant),
}

/// What is to be sent now.
#[derive(Default)]
pub struct Due {
    /// To all.
    pub question: Option<Vec<u8>>,
    /// To all, and to each one that is known.
    pub announcement: Option<Vec<u8>>,
    /// Nobody can know it yet. Else it is said once more for those who missed it.
    pub is_new: bool,
}

impl Claim {
    fn new(wanted: &str, start: Instant) -> Self {
        Claim {
            wanted: wanted.into(),
            number: 1,
            state: State::Asks(0, start),
            is_held: false,
            doubt: None,
            quarrels: 0,
            has_waited: false,
            lost: 0,
        }
    }

    fn host(&self) -> String {
        numbered(&self.wanted, self.number)
    }

    fn full(&self) -> Name {
        name(&format!("{}.local", self.host()))
    }

    fn is_ours(&self) -> bool {
        matches!(self.state, State::Ours(..))
    }

    fn records(&self, address: Ipv4Addr, seconds: u32) -> [Record; 2] {
        let full = self.full();
        // only one kind: the first after 0 (RFC 4034, 4.1.2)
        let kinds = [write(&full), vec![0, 1, 0x40]].concat();
        let record = |kind, data| Record {
            name: full.clone(),
            kind,
            ours: true,
            seconds,
            data,
        };
        [record(A, address.octets().into()), record(NSEC, kinds)]
    }
}

/// Is somebody there with one of these? With what we would say, so that of two who ask at once one can give way.
fn question(claims: &[&Claim], address: Ipv4Addr) -> Vec<u8> {
    let count = claims.len() as u16;
    let mut out = header(0, 0, count, 0);
    out[8..10].copy_from_slice(&count.to_be_bytes());
    for claim in claims {
        out.extend(write(&claim.full()));
        out.extend([ANY, INTERNET].map(u16::to_be_bytes).concat());
    }
    for claim in claims {
        let [ours, _] = claim.records(address, FOR_HOSTS);
        out.extend(write(&ours.name));
        out.extend([A, INTERNET].map(u16::to_be_bytes).concat());
        out.extend(ours.seconds.to_be_bytes());
        out.extend((ours.data.len() as u16).to_be_bytes());
        out.extend(ours.data);
    }
    out
}

impl Names {
    /// `wanted`: as [`tg_plugin::name::host`] makes them.
    pub fn new(address: Ipv4Addr, wanted: Held, now: Instant) -> Self {
        let start = now + Duration::from_millis((u32::from(address) % APART).into());
        let all = wanted.all();
        Names {
            address,
            claims: all.iter().map(|n| Claim::new(n, start)).collect(),
            wanted,
        }
    }

    pub fn held(&self) -> Held {
        let of = |wanted: &String| {
            let mut held = self.claims.iter().filter(|c| c.is_held);
            let one = held.find(|c| c.wanted == *wanted);
            one.map(Claim::host).unwrap_or_default()
        };
        Held {
            shared: of(&self.wanted.shared),
            own: of(&self.wanted.own),
            device: of(&self.wanted.device),
        }
    }

    /// Something happens within a moment.
    pub fn is_asking(&self) -> bool {
        let asks = |c: &Claim| matches!(c.state, State::Asks(1.., _)) || c.doubt.is_some();
        self.claims.iter().any(asks)
    }

    /// Another own name. What is said about the old one, when it was ours.
    pub fn rename(&mut self, own: &str, now: Instant) -> Option<Vec<u8>> {
        if self.wanted.own == own {
            return None;
        }
        self.wanted.own = own.into();
        let wanted = self.wanted.all();
        let (stay, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.claims)
            .into_iter()
            .partition(|c| wanted.contains(&c.wanted));
        self.claims = stay;
        for (at, name) in wanted.iter().enumerate() {
            if !self.claims.iter().any(|c| c.wanted == *name) {
                self.claims.insert(at, Claim::new(name, now));
            }
        }
        // another one may have the same with its number
        let stays = |c: &Claim| {
            let mut ours = self.claims.iter().filter(|c| c.is_ours());
            ours.any(|o| o.host() == c.host())
        };
        let gone: Vec<_> = gone.iter().filter(|c| !stays(c)).collect();
        self.said(&gone, 0)
    }

    /// Those that are ours.
    pub fn announcement(&self) -> Option<Vec<u8>> {
        self.said(&self.claims.iter().collect::<Vec<_>>(), FOR_HOSTS)
    }

    pub fn goodbye(&self) -> Option<Vec<u8>> {
        self.said(&self.claims.iter().collect::<Vec<_>>(), 0)
    }

    fn said(&self, claims: &[&Claim], seconds: u32) -> Option<Vec<u8>> {
        let records = self.records(claims, seconds);
        (!records.is_empty()).then(|| response(0, &[], &records.iter().collect::<Vec<_>>()))
    }

    fn records(&self, claims: &[&Claim], seconds: u32) -> Vec<Record> {
        let mut all: Vec<Record> = vec![];
        for claim in claims.iter().filter(|c| c.is_ours()) {
            let new = claim.records(self.address, seconds);
            if !all.iter().any(|r| same(&r.name, &new[0].name)) {
                all.extend(new);
            }
        }
        all
    }

    pub fn act(&mut self, now: Instant) -> Due {
        let mut due = Due::default();
        let (mut says, mut asks) = (false, vec![]);
        for (at_claim, claim) in self.claims.iter_mut().enumerate() {
            if claim.doubt.is_some_and(|since| now >= since + DOUBT) {
                claim.is_held = false;
            }
            claim.state = match claim.state {
                State::Asks(LOOKS, at) if now >= at => {
                    (says, due.is_new, claim.is_held) = (true, true, true);
                    (claim.doubt, claim.has_waited) = (None, false);
                    State::Ours(1, now + AGAIN)
                }
                State::Asks(asked, at) if now >= at => {
                    asks.push(at_claim);
                    State::Asks(asked + 1, now + BETWEEN_LOOKS)
                }
                State::Ours(said, at) if now >= at => {
                    says = true;
                    if said >= PEACE {
                        (claim.quarrels, claim.lost) = (0, 0);
                    }
                    State::Ours(said.saturating_add(1), now + EVERY)
                }
                State::Rests(until) if now >= until => {
                    (claim.number, claim.quarrels) = (1, 0);
                    State::Asks(0, now)
                }
                still => still,
            };
        }
        if says {
            due.announcement = self.announcement();
            // all of them were said
            for claim in &mut self.claims {
                if let State::Ours(2.., at) = &mut claim.state {
                    *at = now + EVERY;
                }
            }
        }
        if !asks.is_empty() {
            let asks: Vec<_> = asks.iter().map(|at| &self.claims[*at]).collect();
            due.question = Some(question(&asks, self.address));
        }
        due
    }

    /// What somebody in our network says. `plain`: it comes from a simple program, which only knows ordinary answers.
    pub fn hear(&mut self, message: &[u8], plain: bool, now: Instant) -> Option<Reply> {
        let heard = Heard::read(message)?;
        if !heard.is_answer {
            self.give_way(&heard, now);
            return self.answer(&heard, message, plain);
        }
        // a real one comes from the port that all share (RFC 6762, 6)
        if !plain {
            self.mind(&heard, now);
        }
        None
    }

    /// Whether somebody else has one of the names.
    fn mind(&mut self, heard: &Heard, now: Instant) {
        let ours = self.address.octets();
        for at in 0..self.claims.len() {
            let full = self.claims[at].full();
            let is_other = |r: &Entry| {
                let is_address = r.kind == A && r.data != ours || r.kind == AAAA;
                r.seconds > 0 && is_address && same(&r.name, &full)
            };
            if !heard.records.iter().any(is_other) {
                continue;
            }
            let claim = &mut self.claims[at];
            match claim.state {
                State::Asks(..) => self.step_aside(at, now),
                State::Ours(..) if claim.quarrels == QUARRELS_MAX => self.step_aside(at, now),
                // who has it will say so
                State::Ours(..) => {
                    claim.quarrels += 1;
                    claim.doubt = claim.doubt.or(Some(now));
                    claim.state = State::Asks(0, now);
                }
                State::Rests(_) => {}
            }
        }
    }

    /// The next number, but not one that is our other name.
    fn step_aside(&mut self, at: usize, now: Instant) {
        let others: Vec<String> = self.claims.iter().map(Claim::host).collect();
        let claim = &mut self.claims[at];
        let is_free = |n: &u32| !others.contains(&numbered(&claim.wanted, *n));
        let next = (claim.number + 1..=NUMBERS_MAX).find(is_free);
        // was it ours? Then somebody may want each of them
        let pause = if claim.is_held || claim.doubt.is_some() {
            claim.lost += 1;
            (PAUSE * (1 << (claim.lost - 1).min(6))).min(PAUSE_MAX)
        } else {
            Duration::ZERO
        };
        (claim.is_held, claim.doubt) = (false, None);
        (claim.quarrels, claim.has_waited) = (0, false);
        claim.state = match next {
            Some(number) => {
                claim.number = number;
                State::Asks(0, now + pause)
            }
            None => State::Rests(now + RESTS),
        };
    }

    /// Two ask for the same name at once: the one with the higher address goes first (RFC 6762, 8.2). But only once: it has the
    /// name by then, or it only keeps others from it.
    fn give_way(&mut self, heard: &Heard, now: Instant) {
        let ours = vec![(INTERNET, A, self.address.octets().to_vec())];
        for at in 0..self.claims.len() {
            let claim = &mut self.claims[at];
            if !matches!(claim.state, State::Asks(1.., _)) {
                continue;
            }
            let full = claim.full();
            let own = heard.records.iter().filter(|r| r.part == Part::Authority);
            let mut theirs: Vec<_> = own
                .filter(|r| same(&r.name, &full))
                .map(|r| (r.class & !TOP, r.kind, r.data.clone()))
                .collect();
            theirs.sort();
            if theirs.cmp(&ours) != Ordering::Greater {
                continue;
            }
            if claim.has_waited {
                self.step_aside(at, now);
            } else {
                claim.has_waited = true;
                claim.state = State::Asks(0, now + LETS_GO_FIRST);
            }
        }
    }

    fn answer(&self, heard: &Heard, message: &[u8], plain: bool) -> Option<Reply> {
        // the question goes back to a simple program, and it has only one
        if plain && heard.questions.len() != 1 {
            return None;
        }
        let ours = self.address.octets();
        let (mut asked, mut alone, mut wants_address) = (vec![], true, false);
        let mut defends = false;
        for claim in self.claims.iter().filter(|c| c.is_ours()) {
            let full = claim.full();
            // it says itself that it knows, and for how long (RFC 6762, 7.1)
            let knows = |r: &Entry| {
                let is_it = r.kind == A && r.data == ours && same(&r.name, &full);
                r.part == Part::Answer && is_it && r.seconds >= FOR_HOSTS / 2
            };
            let is_known = heard.records.iter().any(knows);
            let of_it = heard.questions.iter().filter(|q| same(&q.name, &full));
            let open: Vec<_> = of_it.filter(|q| q.kind != A || !is_known).collect();
            if open.is_empty() {
                continue;
            }
            alone &= open.iter().all(|q| q.class & TOP != 0);
            wants_address |= open.iter().any(|q| [A, ANY].contains(&q.kind));
            // it says what it would do with the name
            let takes = |r: &Entry| r.part == Part::Authority && same(&r.name, &full);
            defends |= heard.records.iter().any(takes);
            asked.push(claim);
        }
        if asked.is_empty() {
            return None;
        }
        if !plain {
            // also that there is no address of version 6: else a computer waits for one
            let message = self.said(&asked, FOR_HOSTS)?;
            return Some(Reply {
                message,
                alone,
                defends,
            });
        }
        let records = self.records(&asked, FOR_SIMPLE);
        let chosen: Vec<_> = records
            .iter()
            .filter(|r| r.kind == A && wants_address)
            .collect();
        Some(Reply {
            message: response(heard.id, &message[12..heard.end], &chosen),
            alone: true,
            defends,
        })
    }
}

/// A message, as far as names need it.
struct Heard {
    id: u16,
    is_answer: bool,
    questions: Vec<Question>,
    /// Where the questions end.
    end: usize,
    records: Vec<Entry>,
}

struct Question {
    name: Name,
    kind: u16,
    class: u16,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Answer,
    Authority,
    More,
}

struct Entry {
    part: Part,
    name: Name,
    kind: u16,
    class: u16,
    seconds: u32,
    data: Vec<u8>,
}

impl Heard {
    fn read(message: &[u8]) -> Option<Self> {
        let mut reader = Reader {
            all: message,
            at: 0,
        };
        let (id, flags, count) = (reader.short()?, reader.short()?, reader.short()?);
        let parts = [Part::Answer, Part::Authority, Part::More];
        let mut order = vec![];
        for part in parts {
            let count = reader.short()?.min(RECORDS_MAX);
            order.extend((0..count).map(|_| part));
        }
        if count > QUESTIONS_MAX {
            return None;
        }
        let mut questions = vec![];
        for _ in 0..count {
            questions.push(Question {
                name: reader.name()?,
                kind: reader.short()?,
                class: reader.short()?,
            });
        }
        let end = reader.at;
        // what is broken further on does not take the question away
        let records = order.into_iter().map_while(|p| Entry::read(&mut reader, p));
        Some(Heard {
            id,
            is_answer: flags & 0x8000 != 0,
            questions,
            end,
            records: records.collect(),
        })
    }
}

impl Entry {
    fn read(reader: &mut Reader, part: Part) -> Option<Self> {
        let (name, kind, class) = (reader.name()?, reader.short()?, reader.short()?);
        let seconds = u32::from(reader.short()?) << 16 | u32::from(reader.short()?);
        let long = usize::from(reader.short()?);
        let data = reader.all.get(reader.at..reader.at + long)?.to_vec();
        reader.at += long;
        Some(Entry {
            part,
            name,
            kind,
            class,
            seconds,
            data,
        })
    }
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
