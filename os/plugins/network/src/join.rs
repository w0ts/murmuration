//! The goggles join one of the networks they know: wpa_supplicant connects, and the network lends an address.

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use tg_plugin::Row;

use crate::air::is_near;
use crate::band::{number, seen_outside, value, Band, Span, FROM_5};
use crate::control::{wrong_password, Control, Events};
use crate::ear::Ear;
use crate::known::{none_joined, Known, Note, Trouble};
use crate::lease::{Client, Kept, Lease};
use crate::link::Event;
use crate::neighbours::Neighbours;
use crate::run::{Daemon, Done, Fault};
use crate::settings;
use crate::system::System;
use crate::video::{self, Video};

const LOOK: Duration = Duration::from_millis(250);
/// Between two rounds, as a part of the time that one has.
const PAUSE: u32 = 4;
const SCAN_EVERY: Duration = Duration::from_secs(6);
const LISTEN: Duration = Duration::from_secs(5);
const LISTEN_STARTS: Duration = Duration::from_secs(3);
const LISTEN_WHERE: &str = "SCAN freq=2412-2484,4900-5900 passive=1";
const LISTEN_2_4: &str = "SCAN freq=2412-2484 passive=1";

/// Those that may be on 5 GHz are not searched for, but for the one it was connected to when wpa_supplicant was told so.
type Held = Option<Option<usize>>;

pub struct Join {
    interface: String,
    /// In the order they are tried; the place of each is its number with wpa_supplicant. That knows the order, too, and takes
    /// the first one that it finds in a scan.
    /// Its band is the one of now: during video 2.4 GHz.
    known: Vec<Known>,
    /// The band that the user chose for each.
    chosen: Vec<Band>,
    video: Video,
    /// Only 2.4 GHz for now.
    low: bool,
    /// wpa_supplicant does not know yet that this changed.
    moves: bool,
    /// The connection left 5 GHz for the video.
    left_5: bool,
    /// Of each: why it was not joined.
    troubles: Vec<Option<Trouble>>,
    /// Those that are not tried any more in this round. The next one begins when a connection is lost, or all were tried.
    aside: Vec<bool>,
    /// The user wants this one now: it goes before the others until one is joined.
    now: Option<usize>,
    /// The one it is connected to now, whether that may stay or not.
    on: Option<usize>,
    /// The access point it is connected to now, and the last one that was in the band. Never told to anybody.
    point: String,
    good_point: String,
    /// When it was last seen in the band.
    good: Instant,
    /// The chip was told, for this connection, to stay with its access point.
    is_told: bool,
    /// What the log has of that: once is enough.
    told: Option<Result<(), String>>,
    /// The network that was told to stay with its access point.
    stays: Option<usize>,
    /// The one that lent the address.
    joined: usize,
    control: Control,
    events: Option<Events>,
    client: Client,
    ear: Ear,
    neighbours: Neighbours,
    /// How long it may take to connect, at first and when the connection is lost.
    patience: Duration,
    lease: Option<Lease>,
    /// Since when it is not connected, or cannot be shown to be in the band.
    lost: Option<Instant>,
    /// A new round has begun after a lost connection.
    searches: bool,
    /// Why the last round ended: round after round with the same reason is one line in the log.
    logged: String,
    /// What wpa_supplicant was told last.
    held: Held,
    /// The user was told that it waits.
    waits: bool,
    tell: Sender<Event>,
    wpa: Daemon,
}

impl Join {
    pub fn up(
        s: &System,
        interface: &str,
        known: &[Known],
        now: Option<&str>,
        patience: Duration,
        video: Video,
        tell: Sender<Event>,
    ) -> Done<Self> {
        let near = is_near(s.home(), &s.proc());
        let low = video.look(s);
        let now = now.and_then(|name| known.iter().position(|one| one.name == name));
        let sockets = s.sockets();
        let text = settings::wpa_supplicant(&sockets.to_string_lossy(), known, now, near, low);
        let file = s.write_for_wifi("wpa_supplicant.conf", &text)?;
        s.clear_address(interface)?;
        s.switch_on(interface)?;
        let mut command = s.program("wpa_supplicant");
        let wpa = Daemon::start(
            "wpa_supplicant",
            command.args(["-Dnl80211", "-i", interface, "-c"]).arg(file),
        )?;
        let mut join = Join {
            interface: interface.into(),
            troubles: vec![None; known.len()],
            aside: vec![false; known.len()],
            known: known.to_vec(),
            chosen: known.iter().map(|one| one.band).collect(),
            video,
            low,
            moves: false,
            left_5: false,
            now,
            on: None,
            point: String::new(),
            good_point: String::new(),
            good: Instant::now(),
            is_told: false,
            told: None,
            stays: None,
            joined: 0,
            control: Control {
                socket: sockets.join(interface),
                stop: s.stop.clone(),
            },
            events: None,
            client: Client {
                busybox: s.root.join("system/xbin/busybox"),
                host: s.host(interface),
            },
            ear: Ear::new(s, interface),
            neighbours: Neighbours::new(interface),
            patience,
            lease: None,
            lost: None,
            searches: false,
            logged: String::new(),
            held: (near && !low).then_some(None),
            waits: false,
            tell,
            wpa,
        };
        join.set_bands();
        join.join_one(s)?;
        Ok(join)
    }

    pub fn address(&self) -> &str {
        self.lease.as_ref().map_or("", |lease| &lease.address)
    }

    pub fn network(&self) -> &Known {
        &self.known[self.joined]
    }

    /// Its number with wpa_supplicant.
    pub fn number(&self) -> usize {
        self.joined
    }

    /// What is known of the others.
    pub fn notes(&self) -> Vec<Note> {
        let all = self.known.iter().zip(&self.troubles);
        all.filter_map(|(one, trouble)| {
            Some(Note {
                name: one.name.clone(),
                text: trouble.as_ref()?.short(),
            })
        })
        .collect()
    }

    /// Until one of them lends an address, round after round. One that cannot is left out in this round, and the others have
    /// their turn.
    fn join_one(&mut self, s: &System) -> Done<()> {
        loop {
            match self.connect(s).and_then(|()| self.take_address(s)) {
                Ok(true) => return Ok(()),
                Ok(false) => {}
                Err(fault) => {
                    if let Err(fault) = self.set_aside(fault) {
                        self.rest(s, fault)?;
                    }
                }
            }
        }
    }

    /// Before the next round. `Err`: it is not about a network.
    fn rest(&mut self, s: &System, fault: Fault) -> Done<()> {
        let Fault::Network(why, log) = fault else {
            return Err(fault);
        };
        // nobody listens any more: the plugin ends
        if self.logged != log {
            let _ = self.tell.send(Event::Log(log.clone()));
            self.logged = log;
        }
        let _ = self.tell.send(Event::Nothing(why, self.notes()));
        self.lease = None;
        s.clear_address(&self.interface)?;
        let end = Instant::now() + self.patience / PAUSE;
        while Instant::now() < end {
            s.stop.nap(LOOK)?;
            self.mind_video(s);
            // wpa_supplicant may still search for one that is not left out
            self.mind_aircraft(s);
        }
        self.lets_go();
        self.new_round(s, None);
        Ok(())
    }

    /// `Err`: nothing is left to try, or it is not about this one network.
    fn set_aside(&mut self, fault: Fault) -> Done<()> {
        let (Fault::Network(..), Some(on)) = (&fault, self.on) else {
            return Err(fault);
        };
        self.aside[on] = true;
        self.on = None;
        self.control.ask(&format!("DISABLE_NETWORK {on}"));
        if self.aside.contains(&false) {
            Ok(())
        } else {
            Err(self.none(fault))
        }
    }

    /// From the first one again, now that a connection is lost. `but`: it was the reason. What was wrong with the others may be
    /// over.
    fn new_round(&mut self, s: &System, but: Option<usize>) {
        // an aircraft may have come: switching a network on makes wpa_supplicant search for it
        self.mind_aircraft(s);
        for on in (0..self.known.len()).filter(|on| Some(*on) != but) {
            self.troubles[on] = None;
            if !self.aside[on] {
                continue;
            }
            // one that has to wait for an aircraft is enabled later, with all of those
            let on_5 = self.known[on].band.reaches_5();
            let waits = self.held.is_some() && on_5;
            if on_5 && !waits && is_near(s.home(), &s.proc()) {
                // wpa_supplicant did not listen: left out for this round, too
                continue;
            }
            if waits || self.control.ask(&format!("ENABLE_NETWORK {on}")).is_some() {
                self.aside[on] = false;
            }
        }
    }

    /// One that the user wanted at once has had its turn: its own number counts again.
    fn end_now(&mut self) {
        if let Some(on) = self.now {
            let priority = settings::priority(self.known.len(), on);
            let ask = format!("SET_NETWORK {on} priority {priority}");
            if self.control.ask(&ask).is_some() {
                self.now = None;
            }
        }
    }

    /// Of several networks each has its own reason.
    fn none(&self, fault: Fault) -> Fault {
        match fault {
            Fault::Network(_, log) if self.known.len() > 1 => {
                Fault::network(&none_joined(&self.known, &self.troubles), log)
            }
            fault => fault,
        }
    }

    fn trouble(&mut self, on: usize, trouble: Trouble, log: String) -> Fault {
        let fault = Fault::network(&trouble.alone(), log);
        self.troubles[on] = Some(trouble);
        fault
    }

    fn set_bands(&mut self) {
        for (one, chosen) in self.known.iter_mut().zip(&self.chosen) {
            one.band = if self.low { Band::Two4 } else { *chosen };
        }
    }

    /// Those that the user wants on 5 GHz, whatever counts now.
    fn chosen_5(&self) -> Vec<usize> {
        let all = self.chosen.iter().enumerate();
        all.filter(|(_, band)| band.reaches_5())
            .map(|(on, _)| on)
            .collect()
    }

    /// It is on 2.4 GHz for a video, and the user chose 5 GHz.
    pub fn is_moved(&self) -> bool {
        self.low && self.chosen[self.joined].reaches_5()
    }

    /// A video begins, or is over for some time: a connection on the wrong band is made again on the other one. Address and
    /// lease outlive that. True: just now.
    fn mind_video(&mut self, s: &System) -> bool {
        let low = self.video.look(s);
        let changes = low != self.low;
        if changes {
            self.low = low;
            if !self.chosen_5().is_empty() {
                self.set_bands();
                self.log(video::log(low).into());
                // it may be on the band that counts no more
                self.good_point.clear();
                self.moves = true;
            }
        }
        // it may not listen yet: then all of it again the next time
        if self.moves && self.move_band().is_some() {
            self.moves = false;
        }
        changes
    }

    fn move_band(&mut self) -> Option<()> {
        self.lets_go();
        for on in self.chosen_5() {
            let list = settings::list(&self.known[on].band.listed());
            for key in ["scan_freq", "freq_list"] {
                self.control
                    .ask(&format!("SET_NETWORK {on} {key} {list}"))?;
            }
            // one that had to wait for an aircraft
            if self.low && self.held.is_some() && !self.aside[on] {
                self.control.ask(&format!("ENABLE_NETWORK {on}"))?;
            }
            self.troubles[on] = None;
        }
        if self.low && self.held.is_some() {
            self.control.ask("STA_AUTOCONNECT 1")?;
            self.held = None;
        }
        if let Some((on, _)) = self.connected() {
            let span = self.span()?;
            let returns = !self.low && self.left_5 && self.chosen[on].reaches_5();
            if self.known[on].band.allows(span) && !returns {
                return Some(());
            }
            // off the air at once
            self.control.ask("DISCONNECT")?;
            self.left_5 = self.low && span.main >= FROM_5;
            (self.on, self.is_told) = (None, false);
            (self.lost, self.searches) = (Some(Instant::now()), true);
        }
        self.control.ask("REASSOCIATE").map(drop)
    }

    /// Not found on 2.4 GHz during video: it may be on 5 GHz.
    fn pause(&mut self) {
        if self.low {
            for on in self.chosen_5() {
                self.troubles[on].get_or_insert(Trouble::Paused);
            }
        }
    }

    /// While an aircraft is near nothing is searched for on 5 GHz. A connection that is there stays, but
    /// wpa_supplicant must not look for it by itself when it is lost.
    fn mind_aircraft(&mut self, s: &System) {
        let near = is_near(s.home(), &s.proc());
        let wanted: Held = near.then(|| self.on.filter(|on| self.known[*on].band.reaches_5()));
        if self.held == wanted {
            return;
        }
        let kept = wanted.flatten();
        let word = if near { "DISABLE" } else { "ENABLE" };
        let mut all = vec![format!("STA_AUTOCONNECT {}", u8::from(kept.is_none()))];
        let others = self.on_5().filter(|on| Some(*on) != kept);
        all.extend(others.map(|on| format!("{word}_NETWORK {on}")));
        if self.on.is_none() && self.scan(near).is_some() {
            all.push("REASSOCIATE".into());
        }
        // it may not listen yet: then all of it again the next time
        if all.iter().all(|what| self.control.ask(what).is_some()) {
            self.held = wanted;
        }
    }

    /// Those still tried that may be on 5 GHz.
    fn on_5(&self) -> impl Iterator<Item = usize> + '_ {
        let all = self.known.iter().zip(&self.aside).enumerate();
        all.filter(|(_, (one, aside))| one.band.reaches_5() && !**aside)
            .map(|(on, _)| on)
    }

    /// How to search. `None`: there is nothing that may be searched for.
    fn scan(&self, near: bool) -> Option<String> {
        if !near {
            return Some("SCAN".into());
        }
        let left = self.aside.iter().filter(|aside| !**aside).count();
        (left > self.on_5().count()).then(|| {
            let all = Band::Two4.frequencies();
            let all: Vec<String> = all.iter().map(i32::to_string).collect();
            format!("SCAN freq={}", all.join(","))
        })
    }

    /// Whether one it knows can only be searched for later. The user is told when that changes.
    fn has_to_wait(&mut self) -> bool {
        let waits = self.held.is_some() && self.on_5().next().is_some();
        if self.waits != waits {
            self.waits = waits;
            // nobody listens any more: the plugin ends
            let _ = self.tell.send(Event::Waits(waits));
        }
        waits
    }

    /// False: it is on another network meanwhile, which has to lend one.
    fn take_address(&mut self, s: &System) -> Done<bool> {
        let on = self.on.unwrap_or(0);
        let lease = match Lease::get(&self.client, &self.interface, &s.folder, &s.stop)? {
            Ok(lease) => lease,
            Err(said) => return Err(self.trouble(on, Trouble::Address, said)),
        };
        if !lease.named {
            let line = "no address with the goggles' name in the request, but one without it";
            // nobody listens any more: the plugin ends
            let _ = self.tell.send(Event::Log(line.into()));
        }
        s.set_address(&self.interface, &lease.with_prefix())?;
        self.lease = Some(lease);
        self.joined = on;
        // the network may have moved or gone meanwhile
        let there = self.is_there(s)?;
        if there && self.on != Some(on) {
            return Ok(false);
        }
        if !there {
            self.on = Some(on);
            let log = "not connected after the lease".into();
            return Err(self.trouble(on, Trouble::Gone, log));
        }
        self.troubles[on] = None;
        self.waits = false;
        self.ear.rest();
        self.neighbours.forget();
        Ok(true)
    }

    /// The number of the network it is connected to, and its access point. One that was set aside does not count, also when it
    /// is not gone yet.
    fn connected(&self) -> Option<(usize, String)> {
        let status = self.control.ask("STATUS")?;
        let on = number(&status, "id").and_then(|id| usize::try_from(id).ok());
        (value(&status, "wpa_state") == Some("COMPLETED"))
            .then_some(on.unwrap_or(0))
            .filter(|on| self.aside.get(*on) == Some(&false))
            .map(|on| (on, value(&status, "bssid").unwrap_or_default().into()))
    }

    /// The Wi-Fi chip changes to another access point of the same network by itself, also to one outside of the band. Then it
    /// goes back to the one before and stays there. False: it did not change, or it did not stay.
    fn goes_back(&mut self, s: &System) -> bool {
        let Some(on) = self.on.filter(|on| *on == self.joined) else {
            return false;
        };
        // it would search on 5 GHz
        if self.known[on].band.reaches_5() && is_near(s.home(), &s.proc()) {
            return false;
        }
        let moved = !self.good_point.is_empty() && self.point != self.good_point;
        if !moved || self.stays == Some(on) {
            return false;
        }
        let stay = format!("SET_NETWORK {on} bssid {}", self.good_point);
        // off the air at once
        let all = [stay.as_str(), "DISCONNECT", "REASSOCIATE"];
        if !all.iter().all(|what| self.control.ask(what).is_some()) {
            // else it may stay disconnected, or tied to that one
            self.control.ask(&format!("SET_NETWORK {on} bssid any"));
            self.control.ask("REASSOCIATE");
            return false;
        }
        self.troubles[on] = None;
        (self.on, self.stays) = (None, Some(on));
        (self.lost, self.searches) = (Some(Instant::now()), true);
        self.log(format!(
            "the Wi-Fi chip left the band by itself: back to the access point before, {} ms after the last look",
            self.good.elapsed().as_millis()
        ));
        true
    }

    /// Any access point will do again.
    fn lets_go(&mut self) {
        if let Some(on) = self.stays {
            let any = format!("SET_NETWORK {on} bssid any");
            if self.control.ask(&any).is_some() {
                self.stays = None;
            }
        }
    }

    pub fn span(&self) -> Option<Span> {
        let signal = self
            .control
            .ask("SIGNAL_POLL")
            .and_then(|signal| Span::read(&signal));
        let status = || {
            number(&self.control.ask("STATUS")?, "freq")
                .filter(|f| *f > 0)
                .map(Span::around)
        };
        signal.or_else(status)
    }

    /// Connected and, with a band, shown to be in it. `Err`: outside of it.
    fn is_there(&mut self, s: &System) -> Done<bool> {
        let there = self.is_in_band();
        if !matches!(there, Ok(true)) {
            self.is_told = false;
            return there;
        }
        self.good_point.clone_from(&self.point);
        self.good = Instant::now();
        if !self.is_told {
            self.stay_there(s)?;
        }
        Ok(true)
    }

    /// The chip looks for a better access point some seconds after it is connected, and takes one on another band, too: neither
    /// wpa_supplicant's list of frequencies nor its access point reaches the chip. So it is told with each connection, on
    /// whichever band: wpa_supplicant alone chooses.
    fn stay_there(&mut self, s: &System) -> Done<()> {
        let told = s.roaming_off(&self.interface)?;
        self.is_told = true;
        if self.told.as_ref() != Some(&told) {
            self.log(match &told {
                Ok(()) => "roaming of the Wi-Fi chip is off".into(),
                Err(why) => format!("roaming of the Wi-Fi chip stays on: {why}"),
            });
            self.told = Some(told);
        }
        Ok(())
    }

    fn log(&self, line: String) {
        // nobody listens any more: the plugin ends
        let _ = self.tell.send(Event::Log(line));
    }

    fn is_in_band(&mut self) -> Done<bool> {
        self.on = None;
        let Some((on, point)) = self.connected() else {
            return Ok(false);
        };
        // it was made again between two looks
        self.is_told &= point == self.point;
        (self.on, self.point) = (Some(on), point);
        let band = self.known[on].band;
        match self.span() {
            _ if band == Band::Both => Ok(true),
            None => Ok(false),
            Some(span) if band.allows(span) => Ok(true),
            Some(span) => {
                let log = format!("{} to {} MHz", span.from, span.to);
                Err(self.trouble(on, Trouble::Band(span.to_string()), log))
            }
        }
    }

    /// True: a password turned out to be wrong that was not known to be.
    fn hear(&mut self) -> bool {
        if self.events.is_none() {
            self.events = Events::open(&self.control);
        }
        let heard = self.events.as_ref().map(Events::heard).unwrap_or_default();
        let mut news = false;
        for on in heard.iter().filter_map(|event| wrong_password(event)) {
            if let Some(trouble) = self.troubles.get_mut(on).filter(|t| t.is_none()) {
                *trouble = Some(Trouble::Password);
                news = true;
            }
        }
        news
    }

    fn connect(&mut self, s: &System) -> Done<()> {
        let mut end = Instant::now() + self.patience;
        let mut next_scan = Instant::now();
        loop {
            // that took its time: the others get theirs
            if self.hear() && self.known.len() > 1 {
                end = Instant::now() + self.patience;
                next_scan = Instant::now();
            }
            if self.mind_video(s) {
                end = Instant::now() + self.patience;
                next_scan = Instant::now();
            }
            let there = self.is_there(s)?;
            self.mind_aircraft(s);
            if there {
                return Ok(());
            }
            self.wpa.check()?;
            if self.has_to_wait() {
                end = Instant::now() + self.patience;
            }
            if Instant::now() >= end {
                return Err(self.why_not_found(s)?);
            }
            // it never scans by itself; it may not listen yet
            if Instant::now() >= next_scan {
                let scan = self.scan(self.held.is_some() || self.low);
                if scan.is_some_and(|scan| self.control.ask(&scan).is_some()) {
                    next_scan = Instant::now() + SCAN_EVERY;
                }
            }
            s.stop.nap(LOOK)?;
        }
    }

    fn why_not_found(&mut self, s: &System) -> Done<Fault> {
        let log = format!(
            "{:?}",
            self.control.ask("STATUS").map(|s| without_names(&s))
        );
        if self.on.is_none() {
            self.look_outside(s)?;
            self.pause();
        }
        let fault = match self.troubles.iter().flatten().next() {
            Some(trouble) => Fault::network(&trouble.alone(), log),
            None => Fault::network("Not connected. Check password and range", log),
        };
        Ok(self.none(fault))
    }

    /// It listens on every channel, without sending, whether a network is on one that its band leaves out.
    fn look_outside(&mut self, s: &System) -> Done<()> {
        if self.known.iter().all(|one| one.band == Band::Both) {
            return Ok(());
        }
        let end = Instant::now() + LISTEN_STARTS;
        let place = if self.held.is_some() || self.low {
            LISTEN_2_4
        } else {
            LISTEN_WHERE
        };
        // the last scan in the band may still run
        while self
            .control
            .ask(place)
            .is_some_and(|a| a.starts_with("FAIL-BUSY"))
            && Instant::now() < end
        {
            s.stop.nap(LOOK)?;
        }
        s.stop.nap(LISTEN.min(self.patience))?;
        let results = self.control.ask("SCAN_RESULTS").unwrap_or_default();
        for (one, trouble) in self.known.iter().zip(&mut self.troubles) {
            let outside = || seen_outside(&results, &one.name, one.band);
            if let Some(channels) = trouble.is_none().then(outside).flatten() {
                let channels: Vec<String> = channels.iter().map(i32::to_string).collect();
                *trouble = Some(Trouble::Band(format!("channel {}", channels.join(", "))));
            }
        }
        Ok(())
    }

    /// True: its address or the network changed.
    pub fn check(&mut self, s: &System) -> Done<bool> {
        match self.look(s) {
            Err(fault @ Fault::Network(..)) => {
                if self.has_to_wait() {
                    self.lease = None;
                    s.clear_address(&self.interface)?;
                } else {
                    self.rest(s, fault)?;
                }
                self.join_one(s)?;
                (self.lost, self.searches) = (None, false);
                Ok(true)
            }
            done => done,
        }
    }

    /// A lost connection has some time to come back, or to be made to another network that is known: address and lease outlive
    /// it.
    fn look(&mut self, s: &System) -> Done<bool> {
        self.wpa.check()?;
        self.end_now();
        if self.hear() && self.lost.is_some() {
            // that took its time: the others get theirs
            self.lost = Some(Instant::now());
        }
        self.mind_video(s);
        let mut bad = None;
        let there = match self.is_there(s) {
            Err(Fault::Network(..)) if self.goes_back(s) => false,
            Err(fault) => {
                bad = self.on;
                if matches!(fault, Fault::Network(..)) {
                    self.log("the Wi-Fi chip left the band: this network is left out".into());
                }
                self.set_aside(fault).map(|()| false)?
            }
            there => there?,
        };
        if there && self.on == Some(self.joined) {
            self.searches = false;
        } else if !there && self.on.is_none() && !self.searches {
            self.searches = true;
            self.lets_go();
            self.new_round(s, bad);
            self.lost = Some(Instant::now());
            // nobody listens any more: the plugin ends
            let _ = self.tell.send(Event::Lost);
        }
        self.mind_aircraft(s);
        if there && self.on != Some(self.joined) {
            let taken = match self.take_address(s) {
                Err(fault) => {
                    self.lost = Some(Instant::now());
                    self.set_aside(fault).map(|()| false)?
                }
                taken => taken?,
            };
            if taken {
                (self.lost, self.searches) = (None, false);
            }
            return Ok(taken);
        }
        let changed = self.keep_lease(s)?;
        if there {
            self.lost = None;
            self.learn(s)?;
            self.listen(s)?;
        } else if self.lost.get_or_insert_with(Instant::now).elapsed() >= self.patience {
            self.pause();
            let why = self.troubles[self.joined].as_ref();
            let why = why.filter(|why| **why == Trouble::Paused);
            return Err(Fault::network(
                &why.map_or("Network lost".into(), Trouble::alone),
                "not connected, or its channel is not known",
            ));
        }
        Ok(changed)
    }

    fn learn(&mut self, s: &System) -> Done<()> {
        let Some(lease) = &self.lease else {
            return Ok(());
        };
        for line in self.neighbours.learn(s, lease)? {
            // nobody listens any more: the plugin ends
            let _ = self.tell.send(Event::Log(line));
        }
        Ok(())
    }

    /// Nothing more is sent on the air while an aircraft is near.
    fn listen(&mut self, s: &System) -> Done<()> {
        if is_near(s.home(), &s.proc()) {
            self.ear.rest();
            return Ok(());
        }
        let Some(lease) = &self.lease else {
            return Ok(());
        };
        for line in self
            .ear
            .listen(s, &self.control, &self.client.busybox, lease)?
        {
            // nobody listens any more: the plugin ends
            let _ = self.tell.send(Event::Log(line));
        }
        Ok(())
    }

    fn keep_lease(&mut self, s: &System) -> Done<bool> {
        let Some(lease) = &mut self.lease else {
            return Ok(false);
        };
        if let Kept::Same = lease.keep(&self.client, &self.interface, &s.folder, &s.stop)? {
            return Ok(false);
        }
        s.set_address(&self.interface, &lease.with_prefix())?;
        Ok(true)
    }

    /// How strong it is here, in dBm.
    pub fn signal(&self) -> Option<i32> {
        strength(&self.control.ask("SIGNAL_POLL")?)
    }

    pub fn rows(&self, signal: Option<i32>) -> Vec<Row> {
        let row = |id: &str, label: &str, value| Row {
            id: id.into(),
            label: label.into(),
            value,
            ..Row::default()
        };
        let signal = signal.map(|dbm| row("signal", "Signal", format!("{dbm} dBm")));
        let channel = self.span().map(|span| {
            row(
                "channel",
                "Channel",
                crate::band::channel(span.main).to_string(),
            )
        });
        signal.into_iter().chain(channel).collect()
    }
}

/// Of a status, for the log.
fn without_names(status: &str) -> String {
    let kept = |line: &&str| line.starts_with("wpa_state=") || line.starts_with("freq=");
    status.lines().filter(kept).collect::<Vec<_>>().join(" ")
}

fn strength(signal: &str) -> Option<i32> {
    let usable = |key| number(signal, key).filter(|dbm| (-127..=0).contains(dbm));
    usable("AVG_RSSI").or_else(|| usable("RSSI"))
}

#[cfg(test)]
mod tests {
    use super::strength;

    #[test]
    fn the_average_comes_first() {
        assert_eq!(
            strength("RSSI=-50\nLINKSPEED=65\nFREQUENCY=2437\nAVG_RSSI=-61\n"),
            Some(-61)
        );
        assert_eq!(strength("RSSI=-50\nAVG_RSSI=9999\n"), Some(-50));
        assert_eq!(strength("FAIL\n"), None);
        assert_eq!(strength("RSSI=-9999\n"), None);
    }
}
