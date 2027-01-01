//! Brings the link up and keeps it, in a thread of its own: much of that is waiting.

use std::net::Ipv4Addr;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use tg_plugin::{Network, Page, Row, Status, Tone, Trusted};

use crate::again::Again;
use crate::air;
use crate::band::{self, Band, FROM_5};
use crate::channel::{self, Chosen};
use crate::hotspot::{self, Hotspot};
use crate::join::Join;
use crate::known::Note;
use crate::run::{Done, Fault};
use crate::settings::Link;
use crate::system::System;
use crate::video::{self, Video};

const WEAK_DBM: i32 = -70;
/// Between two looks whether a receiver begins.
const GLANCE: Duration = Duration::from_millis(200);
/// For the user: no driver is loaded beside them.
const RECEIVES: &str = "Receiver on or drone connected";
const DISTURBS: &str = "5 GHz may interfere with DJI and analog";

#[derive(Debug, PartialEq)]
pub enum Event {
    Status(Status),
    Page(Page),
    /// The network that was joined, and what is known of the others.
    Joined(String, Vec<Note>),
    /// It cannot search or send now, see [`crate::air`]; false: it goes on.
    Waits(bool),
    /// None could be joined: why, and what is known of each. It tries again after a while.
    Nothing(String, Vec<Note>),
    /// The same, and one is only on a band that the user left out: that first. Also in the middle of a round.
    /// True: the other band would have it.
    Only(String, bool, String, Vec<Note>),
    /// The connection is gone. It looks for another one, from the first again.
    Lost,
    /// It is up, or up with another address. Without the goggles' name; `host` has what only these goggles have, and `trusted` whom to
    /// ask, whether the user trusts it or not. Its name and its router, when it was joined.
    Up(Network, String, Option<Ipv4Addr>),
    Log(String),
    /// For the user: it does not come up, or went down.
    Failed(String),
}

enum Kind {
    /// And whether it is on 2.4 GHz for a video.
    Hotspot(Hotspot, bool),
    Join(Box<Join>),
}

pub struct Worker {
    pub system: System,
    pub link: Link,
    /// The network that the user wants at once, this time.
    pub now: Option<String>,
    pub poll: Duration,
    /// See [`Join`].
    pub patience: Duration,
    /// The first pause of [`Again`].
    pub again: Duration,
    pub video: Video,
    pub tell: Sender<Event>,
}

impl Worker {
    /// Until it is stopped or the link is gone. Afterwards everything is as it was before.
    pub fn run(self) {
        let held = self.system.hold();
        let done = held.and_then(|_lock| {
            let mut again = Again::new(self.again);
            let done: Done<()> = loop {
                again.begins();
                let done = self.start(again.why()).and_then(|(kind, interface)| {
                    again.is_up();
                    self.keep(kind, &interface)
                });
                // else the hotspot starts again, on its other channel
                if let Err(fault) = done {
                    if let Err(fault) = self.waits_for_another_try(&mut again, fault) {
                        break Err(fault);
                    }
                }
            };
            self.system.clear_up();
            done
        });
        if let Err(Fault::Failed(user, log) | Fault::Ended(user, log) | Fault::Network(user, log)) =
            done
        {
            self.tell(Event::Log(log));
            self.tell(Event::Failed(user));
        }
    }

    /// `Err`: there is none. The lock stays ours meanwhile.
    fn waits_for_another_try(&self, again: &mut Again, fault: Fault) -> Done<()> {
        let s = &self.system;
        let (pause, user, log) = again.after(fault)?;
        s.clear_up();
        self.tell(Event::Log(log));
        self.tell(Event::Nothing(user, vec![]));
        s.stop.nap(pause)?;
        while self.has_to_wait() {
            s.stop.nap(self.poll)?;
        }
        // DJI may have ended it for its own Wi-Fi
        s.refuse_if_taken()
    }

    fn has_to_wait(&self) -> bool {
        let s = &self.system;
        air::forbids_a_try(s.home(), &s.proc(), !s.has_interface())
    }

    /// Directly before a driver is loaded, at the first start too: since the last look a receiver may have started and the interface
    /// gone. `why`: as for [`Self::start`].
    fn wait_to_load(&self, why: Option<&str>) -> Done<()> {
        let s = &self.system;
        if !self.has_to_wait() {
            return Ok(());
        }
        self.tell(Event::Nothing(why.unwrap_or(RECEIVES).into(), vec![]));
        while self.has_to_wait() {
            s.stop.nap(self.poll)?;
        }
        self.tell_starting();
        s.refuse_if_taken()
    }

    fn tell_starting(&self) {
        self.tell(Event::Status(Status {
            tone: Tone::Quiet,
            text: self.link.starting().into(),
            detail: self.link.title(),
        }));
    }

    /// Nobody listens any more: the plugin ends.
    fn tell(&self, event: Event) {
        let _ = self.tell.send(event);
    }

    /// `why`: what the user was told when the link ended. `None`: it is the first start.
    fn start(&self, why: Option<&str>) -> Done<(Kind, String)> {
        let s = &self.system;
        s.refuse_if_taken()?;
        s.clear_up();
        self.tell_starting();
        self.wait_for_the_air()?;
        let interface = s.take_interface(|| self.wait_to_load(why))?;
        s.make_sockets_folder()?;
        let kind = match &self.link {
            Link::Hotspot {
                name,
                password,
                channel,
                automatic,
                country,
                channel_24,
                ..
            } => {
                let low = country.is_some() && self.video.look(s);
                let (channel, country) = if low {
                    (channel_24, None)
                } else {
                    (channel, country.as_deref())
                };
                let fixed = s.channel_beside_backpack(*channel);
                let Chosen { channel, said } = if *automatic {
                    channel::choose(s, &interface, fixed, |text| self.tell(Event::Log(text)))?
                } else {
                    Chosen {
                        channel: fixed,
                        said: "",
                    }
                };
                let mut hotspot = Hotspot::up(s, &interface, name, password, channel, country)?;
                hotspot.said = said;
                Kind::Hotspot(hotspot, low)
            }
            Link::Join { known } => {
                let tell = self.tell.clone();
                Kind::Join(Box::new(Join::up(
                    s,
                    &interface,
                    known,
                    self.now.as_deref(),
                    self.patience,
                    self.video.clone(),
                    tell,
                )?))
            }
        };
        Ok((kind, interface))
    }

    /// A hotspot on 5 GHz does not begin to send while an aircraft is near, but on 2.4 GHz during video. [`Join`] waits by itself.
    fn wait_for_the_air(&self) -> Done<()> {
        let s = &self.system;
        let is_near = || {
            self.link.is_hotspot_on_5() && !self.video.look(s) && air::is_near(s.home(), &s.proc())
        };
        if !is_near() {
            return Ok(());
        }
        self.tell(Event::Waits(true));
        while is_near() {
            s.stop.nap(self.poll)?;
        }
        self.tell(Event::Waits(false));
        // DJI may have taken the Wi-Fi meanwhile
        s.refuse_if_taken()
    }

    /// Until the next look, or until a receiver is asked for.
    fn nap(&self) -> Done<()> {
        let s = &self.system;
        if !self.link.may_be_on_5() {
            return s.stop.nap(self.poll);
        }
        let end = Instant::now() + self.poll;
        while !self.video.begins(s) {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            s.stop.nap(left.min(GLANCE))?;
        }
        Ok(())
    }

    /// `Ok`: the hotspot has to start again on its other channel.
    fn keep(&self, mut kind: Kind, interface: &str) -> Done<()> {
        let (mut shown, mut joined) = (None, None);
        self.tell_address(&kind, interface);
        loop {
            if let Kind::Join(join) = &kind {
                let now = (join.network().name.clone(), join.notes());
                if joined.as_ref() != Some(&now) {
                    self.tell(Event::Joined(now.0.clone(), now.1.clone()));
                    joined = Some(now);
                }
            }
            let now = self.look(&kind);
            if shown.as_ref() != Some(&now) {
                self.tell(Event::Status(now.0.clone()));
                self.tell(Event::Page(now.1.clone()));
                shown = Some(now);
            }
            self.nap()?;
            let moved = match &mut kind {
                Kind::Hotspot(hotspot, low) => {
                    hotspot.check()?;
                    if self.link.is_hotspot_on_5() && self.video.look(&self.system) != *low {
                        self.tell(Event::Log(video::log(!*low).into()));
                        return Ok(());
                    }
                    false
                }
                Kind::Join(join) => join.check(&self.system)?,
            };
            if moved {
                // after a wait something else is shown
                (shown, joined) = (None, None);
                self.tell_address(&kind, interface);
            }
        }
    }

    fn tell_address(&self, kind: &Kind, interface: &str) {
        self.tell(Event::Log(format!("up on {interface}, {}", address(kind))));
        let (number, name, router) = match kind {
            Kind::Hotspot(..) => (None, String::new(), None),
            Kind::Join(join) => (
                Some(join.number()),
                join.network().name.clone(),
                join.router(),
            ),
        };
        let up = Network {
            address: address(kind).into(),
            interface: interface.into(),
            host: self.system.own_mark(interface),
            trusted: Some(Trusted {
                socket: self.system.sockets().join(interface),
                network: number,
            }),
            ..Network::default()
        };
        self.tell(Event::Up(up, name, router));
    }

    fn look(&self, kind: &Kind) -> (Status, Page) {
        let (rows, weak, more) = match kind {
            Kind::Hotspot(hotspot, _) => {
                let rows = hotspot.rows(&self.system);
                let more = devices(&rows);
                (rows, false, Some(more))
            }
            Kind::Join(join) => {
                let signal = join.signal();
                (
                    join.rows(signal),
                    signal.is_some_and(|dbm| dbm < WEAK_DBM),
                    signal.map(said_signal),
                )
            }
        };
        let (name, on_5) = match (&self.link, kind) {
            (_, Kind::Join(join)) => (join.network().name.clone(), joined_on_5(join)),
            (
                Link::Hotspot {
                    country, channel, ..
                },
                _,
            ) => {
                let on_5 = country
                    .as_ref()
                    .filter(|_| !matches!(kind, Kind::Hotspot(_, true)))
                    .map(|_| disturbs(Some(*channel)));
                (self.link.title(), on_5)
            }
            (Link::Join { .. }, _) => (self.link.title(), None),
        };
        let why = why_orange(on_5.is_some(), weak);
        let address = Some(address(kind).to_string());
        // the reason takes the name's place beside the icon
        let (tone, text, name) = match why {
            Some(why) => (Tone::Warning, why.into(), Some(name)),
            None => (Tone::Good, name, None),
        };
        let low = match kind {
            Kind::Hotspot(_, low) => *low,
            Kind::Join(join) => join.is_moved(),
        };
        let low = low.then(|| video::SAYS.to_string());
        let detail: Vec<String> = [name, address, on_5, low, more]
            .into_iter()
            .flatten()
            .collect();
        let status = Status {
            tone,
            text,
            detail: detail.join("  ·  "),
        };
        (
            status,
            Page {
                note: String::new(),
                rows,
            },
        )
    }
}

/// Why the icon is orange, for beside it.
fn why_orange(is_5: bool, weak: bool) -> Option<&'static str> {
    match (is_5, weak) {
        (true, _) => Some("On 5 GHz"),
        (false, true) => Some("Weak signal"),
        (false, false) => None,
    }
}

/// Of the channel that it is on: a network that may be on both bands is often on 2.4 GHz.
fn joined_on_5(join: &Join) -> Option<String> {
    match join.span() {
        Some(span) if span.main < FROM_5 => None,
        Some(span) => Some(disturbs(Some(band::channel(span.main)))),
        // it does not say: only this band is surely not
        None => (join.network().band != Band::Two4).then(|| disturbs(None)),
    }
}

fn disturbs(channel: Option<i32>) -> String {
    let channel = channel
        .map(|n| format!("Channel {n}: "))
        .unwrap_or_default();
    format!("{channel}{DISTURBS}")
}

fn said_signal(dbm: i32) -> String {
    let weak = if dbm < WEAK_DBM { ", weak" } else { "" };
    format!("{dbm} dBm{weak}")
}

/// The first row is the channel.
fn devices(rows: &[Row]) -> String {
    match rows.len().saturating_sub(1) {
        1 => "1 device".into(),
        n => format!("{n} devices"),
    }
}

fn address(kind: &Kind) -> &str {
    match kind {
        Kind::Hotspot(..) => hotspot::ADDRESS,
        Kind::Join(join) => join.address(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_orange_icon_says_why() {
        assert_eq!(why_orange(true, true), Some("On 5 GHz"));
        assert_eq!(why_orange(false, true), Some("Weak signal"));
        assert_eq!(why_orange(false, false), None);
    }
}
