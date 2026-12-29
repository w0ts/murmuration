//! Decides about each packet that goes outside or comes from there, and keeps the list. It touches nothing itself.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};

use crate::dns;
use crate::hello;
use crate::nets::Inner;
use crate::packet::{Packet, Proto};
use crate::rules::{allowed, Call, Rule, Where, Who as Whose};
use crate::seen::{Place, Seen};
use crate::who::{Ends, Program, Who};

const DNS: u16 = 53;
const FLOWS: usize = 1024;
const NAMES: usize = 2048;
const ASKED: usize = 256;
/// More than this many at once nobody answers.
pub const QUESTIONS: usize = 8;
/// A host's name is said in the first packets or not at all.
const LOOKS: u8 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Other {
    #[default]
    Allow,
    Block,
    Ask,
}

/// What the user chose.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub rules: Vec<Rule>,
    /// Until the service ends.
    pub once: Vec<Rule>,
    pub block_dji: bool,
    /// For programs without a rule; never for ours.
    pub other: Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub id: u32,
    pub program: String,
    pub to: String,
    pub port: u16,
}

struct Flow {
    program: Program,
    host: Option<String>,
    place: u32,
    looks: u8,
    blocked: bool,
    used: u64,
}

pub struct Judge {
    who: Box<dyn Who>,
    pub choice: Choice,
    pub inner: Inner,
    pub seen: Seen,
    pub questions: VecDeque<Question>,
    /// Calls that were blocked since this was set to 0.
    pub tries: u64,
    flows: HashMap<Ends, Flow>,
    names: Names,
    /// Questions for a name that have no answer yet.
    asked: VecDeque<(Ends, u16, String)>,
    count: u64,
    next: u32,
}

/// The name an address was given for last.
#[derive(Default)]
struct Names {
    all: HashMap<IpAddr, String>,
    order: VecDeque<IpAddr>,
}

impl Names {
    fn learn(&mut self, address: IpAddr, name: &str) {
        if self.all.insert(address, name.into()).is_none() {
            self.order.push_back(address);
        }
        if self.order.len() > NAMES {
            self.order.pop_front().map(|old| self.all.remove(&old));
        }
    }
}

impl Judge {
    pub fn new(who: Box<dyn Who>, inner: Inner, choice: Choice, seen: Seen) -> Self {
        Judge {
            who,
            choice,
            inner,
            seen,
            questions: VecDeque::new(),
            tries: 0,
            flows: HashMap::new(),
            names: Names::default(),
            asked: VecDeque::new(),
            count: 0,
            next: 0,
        }
    }

    /// Whether the packet may pass. `now`: seconds since 1970.
    pub fn packet(&mut self, p: &Packet, incoming: bool, now: u64) -> bool {
        self.count += 1;
        let (here, there) = if incoming {
            ((p.to, p.to_port), (p.from, p.from_port))
        } else {
            ((p.from, p.from_port), (p.to, p.to_port))
        };
        let ends = Ends {
            proto: p.proto,
            here: here.into(),
            there: there.into(),
        };
        // without its first part the rest of a packet is of no use to anybody
        if p.rest || here.0.is_loopback() || there.0.is_loopback() {
            return true;
        }
        // errors and neighbours: connections need them, programs do not send them
        if p.proto == Proto::Icmp && !p.echo {
            return true;
        }
        if there.1 == DNS && matches!(p.proto, Proto::Tcp | Proto::Udp) {
            if let Some(pass) = self.name_service(p, ends, incoming, true, now) {
                return pass;
            }
        }
        if self.inner.has(there.0) {
            return true;
        }
        self.outside(p, ends, incoming, now)
    }

    /// A question for a name that passed already, only to be noted.
    pub fn saw_question(&mut self, p: &Packet, now: u64) {
        self.count += 1;
        let ends = Ends {
            proto: p.proto,
            here: (p.from, p.from_port).into(),
            there: (p.to, p.to_port).into(),
        };
        if p.to_port == DNS && matches!(p.proto, Proto::Tcp | Proto::Udp) {
            self.name_service(p, ends, false, false, now);
        }
    }

    fn outside(&mut self, p: &Packet, ends: Ends, incoming: bool, now: u64) -> bool {
        let new = !self.flows.contains_key(&ends);
        if new {
            self.open(ends, incoming, now);
        }
        let mut found = None;
        if let Some(flow) = self.flows.get_mut(&ends) {
            flow.used = self.count;
            if !incoming && !p.body.is_empty() && flow.looks < LOOKS {
                flow.looks += 1;
                found = hello::host(p.body);
            }
        }
        if let Some(host) = found {
            self.named(&ends, host, now);
        }
        let Some(flow) = self.flows.get(&ends) else {
            return true;
        };
        let (place, was) = (flow.place, flow.blocked);
        let pass = self.decide(&flow.program.clone(), flow.host.clone(), ends.there);
        let size = u64::from(p.size);
        let stopped = !pass && (new || !was);
        self.tries += u64::from(stopped);
        if let Some(place) = self.seen.get(place) {
            place.last = now;
            place.blocked += u64::from(stopped);
            match (pass, incoming) {
                (false, _) => {}
                (_, true) => place.received += size,
                (_, false) => place.sent += size,
            }
        }
        if let Some(flow) = self.flows.get_mut(&ends) {
            flow.blocked = !pass;
        }
        pass
    }

    /// A call that was only seen, not held: nothing is decided.
    pub fn saw(&mut self, ends: Ends, now: u64) {
        self.count += 1;
        if self.inner.has(ends.there.ip()) {
            return;
        }
        if !self.flows.contains_key(&ends) {
            self.open(ends, false, now);
        }
        if let Some(flow) = self.flows.get_mut(&ends) {
            flow.used = self.count;
            if let Some(place) = self.seen.get(flow.place) {
                place.last = now;
            }
        }
    }

    fn open(&mut self, ends: Ends, incoming: bool, now: u64) {
        if self.flows.len() >= FLOWS {
            // an eighth at once, so that it is not done for every packet of a flood
            let mut used: Vec<u64> = self.flows.values().map(|f| f.used).collect();
            used.sort_unstable();
            let end = used[FLOWS / 8];
            self.flows.retain(|_, f| f.used > end);
        }
        let program = self.program(&ends);
        let host = self.names.all.get(&ends.there.ip()).cloned();
        let place = self.place(&program, host.as_deref(), ends.there, incoming, now);
        let flow = Flow {
            program,
            host,
            place,
            looks: 0,
            blocked: false,
            used: self.count,
        };
        self.flows.insert(ends, flow);
    }

    fn program(&mut self, ends: &Ends) -> Program {
        self.who.find(ends).unwrap_or(Program {
            name: "unknown".into(),
            ours: false,
            pid: 0,
            user: 0,
        })
    }

    fn place(
        &mut self,
        program: &Program,
        host: Option<&str>,
        there: SocketAddr,
        incoming: bool,
        now: u64,
    ) -> u32 {
        self.seen.call(Place {
            id: 0,
            program: program.name.clone(),
            ours: program.ours,
            pid: program.pid,
            user: program.user,
            to: host.map_or_else(|| there.ip().to_string(), String::from),
            address: there.ip(),
            // the caller's own port says nothing
            port: if incoming { 0 } else { there.port() },
            incoming,
            first: now,
            last: now,
            calls: 1,
            blocked: 0,
            sent: 0,
            received: 0,
        })
    }

    /// The program itself said which host it calls.
    fn named(&mut self, ends: &Ends, host: String, now: u64) {
        let Some(flow) = self.flows.get(ends) else {
            return;
        };
        if flow.host.as_ref() == Some(&host) {
            return;
        }
        let (program, old) = (flow.program.clone(), flow.place);
        let new = self.place(&program, Some(&host), ends.there, false, now);
        if new != old {
            self.seen.uncall(old);
        }
        if let Some(flow) = self.flows.get_mut(ends) {
            (flow.place, flow.host) = (new, Some(host));
        }
    }

    fn decide(&mut self, program: &Program, host: Option<String>, there: SocketAddr) -> bool {
        let call = Call {
            program: &program.name,
            ours: program.ours,
            host: host.as_deref(),
            address: there.ip(),
            port: there.port(),
        };
        let switch = Rule {
            allow: false,
            who: Whose::Dji,
            to: Where::Anywhere,
            port: None,
        };
        let c = &self.choice;
        let switch = c.block_dji.then_some(&switch);
        let said =
            allowed(c.once.iter(), &call).or_else(|| allowed(c.rules.iter().chain(switch), &call));
        match (said, c.other) {
            (Some(pass), _) => pass,
            (None, _) if program.ours => true,
            (None, Other::Allow) => true,
            (None, Other::Block) => false,
            (None, Other::Ask) => {
                let to = host.unwrap_or_else(|| there.ip().to_string());
                self.ask(&program.name, to, there.port());
                false
            }
        }
    }

    fn ask(&mut self, program: &str, to: String, port: u16) {
        let same = |q: &Question| q.program == program && q.to == to;
        if self.questions.len() >= QUESTIONS || self.questions.iter().any(same) {
            return;
        }
        self.next = self.next.wrapping_add(1);
        self.questions.push_back(Question {
            id: self.next,
            program: program.into(),
            to,
            port,
        });
    }

    /// Also at an inner address: a router answers for the whole internet. `None`: it is not about a name.
    fn name_service(
        &mut self,
        p: &Packet,
        ends: Ends,
        incoming: bool,
        held: bool,
        now: u64,
    ) -> Option<bool> {
        // over TCP the message's length comes first
        let body = if p.proto == Proto::Tcp {
            p.body.get(2..)?
        } else {
            p.body
        };
        let message = dns::parse(body)?;
        if incoming {
            let same = |a: &(Ends, u16, String)| *a == (ends, message.id, message.name.clone());
            // an answer nobody asked for teaches nothing
            if let Some(i) = self
                .asked
                .iter()
                .position(same)
                .filter(|_| message.is_answer)
            {
                self.asked.remove(i);
                for address in &message.addresses {
                    self.names.learn(*address, &message.name);
                }
            }
            return Some(true);
        }
        if message.is_answer {
            return Some(true);
        }
        let program = self.program(&ends);
        let there = SocketAddr::new(ends.there.ip(), 0);
        let pass = !held || self.decide(&program, Some(message.name.clone()), there);
        // asked twice, for both kinds of addresses
        let again = self
            .asked
            .iter()
            .any(|(e, _, n)| *e == ends && *n == message.name);
        if !again {
            let id = self.place(&program, Some(&message.name), there, false, now);
            if let Some(place) = self.seen.get(id).filter(|_| !pass) {
                place.blocked += 1;
                self.tries += 1;
            }
        }
        if self.asked.len() >= ASKED {
            self.asked.pop_front();
        }
        self.asked.push_back((ends, message.id, message.name));
        Some(pass)
    }
}

#[cfg(test)]
#[path = "judge_tests.rs"]
mod tests;
