//! What runs as long as the page does: brings the adapter into USB, looks after it, and serves the computers on the cable.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::net::{Ipv4Addr, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use rustix::event::{poll, Timespec};
use tg_nearby::subnet;

use crate::back::Lost;
use crate::door::{Door, Place};
use crate::gadget::{Gadget, Seen};
use crate::mark::Mark;
use crate::proof::{Proof, Says};
use crate::settings::{self, Settings};
use crate::tries::Tries;
use crate::wall::Wall;
use crate::{adb, away, keeper, lenders, used};
use crate::{Config, Told, CALM, FORWARDS, KEPT, REFUSED, SPENT, TURNS};

const MODULE: &[u8] = include_bytes!("../kernel/tg_ecm.ko");
const LOADED: &str = "sys/module/tg_ecm";
const TICK: Duration = Duration::from_millis(500);
/// tgd may still be changing USB, and Home is starting. Also for who else takes USB again: init and tg-usbd are done long before.
const SETTLES: Duration = Duration::from_secs(5);
/// Between two tries to take USB again. There is no last one.
const TAKES_AGAIN: Duration = Duration::from_secs(3);
const AGAIN: Duration = Duration::from_secs(10);
/// So long after the mode changed the adapter may still be taken out ([`away`]). Later it stays until the next change.
const STAYS_AFTER: Duration = Duration::from_secs(4);
/// DJI's adapter, and the address that DJI gives the goggles there.
const RNDIS: &str = "rndis0";
const DJIS: Ipv4Addr = Ipv4Addr::new(192, 168, 60, 2);
const DJIS_LENDS: Ipv4Addr = Ipv4Addr::new(192, 168, 60, 100);
/// For [`Work::once`].
const USB: &str = "USB";
const PASSES: &str = "no network adapter in USB, IP forwarding on";

pub struct Work<T> {
    config: Config,
    gadget: Gadget,
    tries: Tries,
    settings: Settings,
    wall: Wall,
    over: Arc<AtomicBool>,
    tell: T,
    /// Since when USB is in our mode without a change.
    settled: Option<Instant>,
    is_refused: bool,
    /// It has to go as soon as nobody is disturbed: why.
    leaves: Option<&'static str>,
    /// We had USB let go since the goggles were switched on. From then on it is ours to see that somebody has it.
    let_go: bool,
    unbound: Option<Instant>,
    /// Our adapter was in USB, and nobody has taken USB since it is out.
    trails: bool,
    next_take: Instant,
    /// Of the adapter that is in USB now.
    proof: Proof,
    /// `adb`'s connection before it was added.
    old_adb: Option<String>,
    was_connected: bool,
    /// When USB was last taken by somebody: a computer was there, awake.
    had_computer: bool,
    /// It was, and did not set USB up any more after we changed it.
    lost: Option<Lost>,
    /// Who takes the adapter out when USB gets another mode.
    away: away::Watch,
    /// Since when it is in another mode, and whether that was said.
    strange: Option<(Instant, bool)>,
    doors: Vec<Door>,
    /// What was said last of each interface and of USB: said once.
    said: BTreeMap<String, String>,
    next_guard: Instant,
    next_doors: Instant,
    /// When it is looked again whether the wall stands, and who lends at DJI's interface.
    next_walls: Instant,
}

impl<T: Fn(Told)> Work<T> {
    pub fn new(config: Config, over: Arc<AtomicBool>, tell: T) -> Self {
        let now = Instant::now();
        let mut gadget = Gadget::new(&config.root);
        gadget.over = over.clone();
        Work {
            tries: Tries::new(&config.root, &config.root.join(KEPT)),
            settings: Settings::new(&config.root, &config.root.join(KEPT)),
            wall: Wall::default(),
            let_go: gadget.is_known(),
            gadget,
            config,
            over,
            tell,
            settled: None,
            is_refused: false,
            leaves: None,
            unbound: None,
            trails: false,
            next_take: now,
            proof: Proof::default(),
            old_adb: None,
            was_connected: false,
            had_computer: false,
            lost: None,
            away: away::Watch::default(),
            strange: None,
            doors: vec![],
            said: BTreeMap::new(),
            next_guard: now,
            next_doors: now,
            next_walls: now,
        }
    }

    pub fn run(&mut self, enters: &impl Fn(TcpStream)) {
        while !self.over.load(Ordering::Acquire) {
            self.had_computer = self.has_computer();
            self.take_again();
            self.look_after_away();
            self.adapter();
            self.open_doors();
            self.guard();
            let is_connected = self.gadget.seen() == Seen::Ready;
            if is_connected && !self.was_connected {
                self.doors.iter_mut().for_each(Door::greet);
            }
            self.was_connected = is_connected;
            let seen = self.gadget.seen();
            if self.lost.as_mut().is_some_and(|lost| lost.is_over(seen)) {
                self.lost = None;
                (self.tell)(Told::Computer(true));
            }
            self.serve(enters);
        }
        for door in std::mem::take(&mut self.doors) {
            door.say(false);
        }
        self.leave();
    }

    /// While USB is let go, what was there before.
    fn has_computer(&self) -> bool {
        if self.gadget.is_bound() {
            self.gadget.seen().is_awake()
        } else {
            self.had_computer
        }
    }

    /// After a change that waited for the computer: says so when it did not set USB up, or only after more than one time.
    fn look_after_computer(&mut self, was_there: bool) {
        if !was_there || self.over.load(Ordering::Acquire) {
            return;
        }
        let is_back = self.gadget.seen() == Seen::Ready;
        match (is_back, self.gadget.rounds()) {
            (true, 0) => {}
            (true, more) => self.log(&format!("USB: configured after {more} more off and on")),
            (false, more) => self.log(&format!("USB: not configured after {more} more off and on")),
        }
        if self.lost.is_some() == is_back {
            self.lost = (!is_back).then(Lost::default);
            (self.tell)(Told::Computer(is_back));
        }
    }

    /// Off leaves nothing. Unless somebody would be disturbed: then the computer sees the adapter without a cable in it.
    /// There is not much time: a script looks whether the computer sets USB up again, and takes it once more if not.
    fn leave(&mut self) {
        let has_computer = self.has_computer();
        let is_off = self.let_go && !self.gadget.is_bound() && self.gadget.is_our_mode();
        let takes_out = is_off || (self.gadget.is_added() && self.may_change());
        let is_open = self.let_go && has_computer && self.gadget.seen() != Seen::Ready;
        if takes_out || is_open {
            let done = keeper::start(&self.config.root, &self.gadget, has_computer);
            if let Err(e) = done {
                self.log(&format!("nobody looks after USB at the end: {e}"));
            }
        }
        if takes_out {
            self.take_out(false);
        } else if let Some(interface) = self.gadget.interface().filter(|_| self.gadget.is_added()) {
            self.tries.survived();
            if let Err(e) = self.ip(&["link", "set", &interface, "down"]) {
                self.log(&format!("the network adapter stays: {e}"));
            }
        }
        self.settings.give_back();
    }

    fn look_after_away(&mut self) {
        match self.away.look(&self.config.root, &self.gadget) {
            Some(Ok(())) => self.log("USB: a new script looks after the adapter"),
            Some(Err(e)) => self.once("USB, after a change of mode", format!("adapter stays: {e}")),
            None => {}
        }
        let is_strange =
            self.gadget.is_added() && self.gadget.is_bound() && !self.gadget.is_our_mode();
        match (is_strange, self.strange) {
            (true, None) => self.strange = Some((Instant::now(), false)),
            (true, Some((since, false))) if since.elapsed() >= STAYS_AFTER => {
                self.strange = Some((since, true));
                self.log("USB: another mode, adapter still in USB until the next change");
                (self.tell)(Told::Stays(true));
            }
            (false, Some((_, was_said))) => {
                self.strange = None;
                if was_said {
                    (self.tell)(Told::Stays(false));
                }
            }
            _ => {}
        }
    }

    /// Nobody needs USB, or the goggles, right now. When USB is let go already nobody can lose it.
    fn may_change(&mut self) -> bool {
        if !self.gadget.is_bound() {
            return true;
        }
        let why = used::why(&self.config.root, &self.gadget);
        match why {
            Some(why) => self.once(USB, format!("unchanged, waiting: {why}")),
            None => drop(self.said.remove(USB)),
        }
        why.is_none()
    }

    fn log(&self, text: &str) {
        (self.tell)(Told::Log(text.into()));
    }

    /// Not the same again and again.
    fn once(&mut self, about: &str, text: String) {
        if self.said.get(about) != Some(&text) {
            self.log(&format!("{about}: {text}"));
            self.said.insert(about.into(), text);
        }
    }

    /// Brings ours into USB, once, when nobody is disturbed.
    fn adapter(&mut self) {
        if !self.gadget.is_our_mode() {
            self.settled = None;
            // as soon as another mode has USB it is only the script's to take it out
            if self.gadget.is_added() && self.gadget.is_let_go() {
                self.log("USB gets another mode: without the network adapter");
                self.take_out(true);
            }
            return;
        }
        if let Some(why) = self.leaves {
            if self.may_change() {
                self.leaves = None;
                self.take_out(true);
                self.refused(why);
            }
            return;
        }
        let is_right = self.gadget.is_added() && self.gadget.is_last();
        if is_right {
            self.prove();
        }
        if is_right || self.is_refused {
            return;
        }
        let settled = *self.settled.get_or_insert_with(Instant::now);
        if settled.elapsed() < SETTLES || !self.gadget.is_bound() || self.is_way_through() {
            return;
        }
        if !self.may_change() {
            return;
        }
        if keeper::is_there(&self.config.root) {
            // that of the run before us is still at it
            return;
        }
        if self.gadget.is_added() {
            // in the wrong place. The goggles live with it, so it did not bring them down
            self.tries.survived();
        }
        self.old_adb = adb::connected(&self.config.root);
        let done = self.tries.may().and_then(|()| self.add());
        match done {
            Ok(()) => {
                self.log("the network adapter is in USB");
                self.proof = Proof::added(self.old_adb.is_some());
                (self.tell)(Told::Ready(Ok(())));
            }
            Err(why) => {
                if self.gadget.is_added() && self.may_change() {
                    self.take_out(true);
                }
                if !self.gadget.is_our_mode() {
                    // somebody chose another mode at that moment: later again
                    self.log(&why);
                    return;
                }
                self.refused(&why);
            }
        }
    }

    /// The goggles pass packets on, as for a hotspot: then who is in that network would get to the computer. Not for good: it is looked
    /// again until that ends. Afterwards [`Self::stay_apart`] looks after ours.
    fn is_way_through(&mut self) -> bool {
        let Some(on) = settings::forwards(&self.config.root) else {
            self.said.remove(PASSES);
            return false;
        };
        if self.said.get(PASSES) != Some(&on) {
            self.once(PASSES, on);
            (self.tell)(Told::Ready(Err(FORWARDS)));
        }
        true
    }

    fn refused(&mut self, why: &str) {
        self.is_refused = true;
        self.log(&format!("no network adapter in USB: {why}"));
        let is_spent = self.tries.is_spent();
        (self.tell)(Told::Ready(Err(if is_spent { SPENT } else { REFUSED })));
    }

    /// Also when it is out already, and USB only has to be taken again. `waits`: until the computer has set USB up again, if there was one.
    fn take_out(&mut self, waits: bool) {
        let has_computer = waits && self.has_computer();
        self.let_go = true;
        if let Err(e) = self.tries.begin() {
            self.log(&format!("taking the network adapter out: {e}"));
        }
        let done = self.gadget.remove(has_computer);
        thread::sleep(CALM);
        self.tries.survived();
        if !self.gadget.is_added() {
            self.tries.is_out();
            self.wall.open();
        }
        self.log(&format!("the network adapter is taken out: {done:?}"));
        self.look_after_computer(has_computer);
    }

    /// Each computer has to show that both work together.
    fn prove(&mut self) {
        let has_adb = self.proof.wants_adb() && {
            let now = adb::connected(&self.config.root);
            now.is_some() && now != self.old_adb
        };
        let seen = self.gadget.seen();
        match self.proof.look(seen, has_adb, Instant::now()) {
            Says::Nothing => {}
            Says::Begins => {
                if let Err(e) = self.tries.begin() {
                    self.log(&format!("a computer connects: {e}"));
                }
            }
            Says::Survived => self.tries.survived(),
            Says::Fails => {
                self.leaves = Some("adapter refused by the computer, or adb does not come back")
            }
        }
    }

    /// The try stays written down when it is in: the computer's side comes up only then, and [`Proof`] says when that went well.
    fn add(&mut self) -> Result<(), String> {
        self.tries.count()?;
        self.tries.begin()?;
        let (has_computer, mut is_changed) = (self.has_computer(), false);
        let entered = self.tries.enters();
        let done = entered.and_then(|()| self.load()).and_then(|()| {
            let mark = self.mark().map_err(|e| e.to_string())?;
            let [device, host] = mark.hardware();
            let made = self.gadget.make(&device, &host);
            made.map_err(|e| format!("the kernel makes none: {e}"))?;
            // a kernel that does not do this gets no adapter
            let place = self.free_place("")?;
            self.close_wall(&place)?;
            // before it is in: from then on somebody has to be there who takes it out
            let looks_after = away::start(&self.config.root, &self.gadget);
            looks_after.map_err(|e| format!("no script for the adapter: {e}"))?;
            self.let_go = true;
            is_changed = true;
            self.gadget.add()
        });
        self.look_after_computer(has_computer && is_changed);
        if done.is_err() {
            thread::sleep(CALM);
            self.tries.survived();
            if !self.gadget.is_added() {
                self.tries.is_out();
                self.wall.open();
            }
        }
        done
    }

    fn close_wall(&mut self, place: &Place) -> Result<(), String> {
        let done = self.wall.close(place);
        done.map_err(|e| format!("the kernel does not keep DJI's ports closed: {e}"))
    }

    fn load(&self) -> Result<(), String> {
        if self.config.root.join(LOADED).exists() {
            return Ok(());
        }
        let file = self.config.folder.join("tg_ecm.ko");
        fs::write(&file, MODULE).map_err(|e| format!("{}: {e}", file.display()))?;
        let done = self.program("insmod", &[&file.to_string_lossy()]);
        // it is in the kernel now, or never will be
        let _ = fs::remove_file(&file);
        done.map(drop)
    }

    /// A program that holds a part of USB may start again, and the kernel then lets go of USB; or it was not there when we wanted to take USB.
    /// Once we have touched it nobody else does it for us, so there is no end to this.
    /// In another mode only after the script let go of USB for our adapter, and was ended before it took it again.
    fn take_again(&mut self) {
        let is_let_go = self.gadget.is_let_go();
        if self.gadget.is_added() {
            self.trails = true;
        } else if !is_let_go {
            self.trails = false;
        }
        let is_ours = self.gadget.is_our_mode();
        if !is_let_go || !(is_ours || self.trails && self.gadget.has_parts()) {
            self.unbound = None;
            return;
        }
        let now = Instant::now();
        let since = *self.unbound.get_or_insert(now);
        if !self.let_go || now - since < SETTLES || now < self.next_take {
            return;
        }
        self.next_take = now + TAKES_AGAIN;
        if !is_ours {
            let done = self.gadget.remove(false);
            if self.gadget.is_bound() {
                self.said.remove(USB);
                self.log("USB was let go in another mode, taken again");
            } else {
                self.once(USB, format!("let go in another mode: {done:?}"));
            }
            return;
        }
        let has_computer = self.has_computer();
        let done = self.gadget.bind_again(has_computer);
        if self.gadget.is_bound() {
            self.said.remove(USB);
            self.log("USB was let go, taken again");
            self.proof.another();
            self.look_after_computer(has_computer);
        } else if let Err(e) = done {
            self.once(USB, format!("let go, and not to be had yet: {e}"));
        }
    }

    fn mark(&self) -> io::Result<Mark> {
        Mark::of(&self.config.root.join(KEPT))
    }

    fn open_doors(&mut self) {
        let net = self.config.root.join("sys/class/net");
        self.doors.retain(|d| net.join(&d.place.interface).exists());
        if Instant::now() < self.next_doors {
            return;
        }
        self.next_doors = Instant::now() + TICK;
        let ours = self.gadget.interface().filter(|_| self.gadget.is_added());
        let wanted = [ours, Some(RNDIS.to_string())].into_iter().flatten();
        for interface in wanted.filter(|i| net.join(i).exists()) {
            if self.doors.iter().any(|d| d.place.interface == interface) {
                continue;
            }
            if let Err(why) = self.open_door(&interface) {
                self.fault(&interface, why);
            }
        }
    }

    fn open_door(&mut self, interface: &str) -> Result<(), String> {
        let Some(place) = self.place(interface)? else {
            self.next_doors = Instant::now() + AGAIN;
            return Ok(());
        };
        let lends = interface != RNDIS || !lenders::is_there(&self.config.root, RNDIS);
        let text = format!("goggles.local is {} on {interface}", place.address);
        let computer = self.gadget.computer(interface);
        let computer = computer.ok_or("the computer's hardware address is not known")?;
        let (root, shown) = (&self.config.root, &self.config.shown);
        let door = Door::open(root, place, computer, shown, lends).map_err(|e| e.to_string())?;
        self.doors.push(door);
        self.said.remove(interface);
        let who = if lends {
            ""
        } else {
            ", another program lends the addresses"
        };
        self.log(&format!("{text}{who}"));
        Ok(())
    }

    /// The interface with its address. `None`: not yet.
    fn place(&mut self, interface: &str) -> Result<Option<Place>, String> {
        if interface == RNDIS {
            let said = self.ip(&["-4", "addr", "show", "dev", RNDIS])?;
            if !said.contains(&format!("inet {DJIS}/24 ")) {
                return Ok(None);
            }
            self.settings.set(RNDIS, &settings::QUIET, true)?;
            return Ok(Some(Place {
                interface: RNDIS.into(),
                address: DJIS,
                bits: 24,
                lends: DJIS_LENDS,
            }));
        }
        let place = self.free_place(interface)?;
        self.settings.set(interface, &settings::QUIET, false)?;
        self.settings.set(interface, &settings::CLOSED, false)?;
        self.close_wall(&place)?;
        let address = format!("{}/{}", place.address, place.bits);
        // an earlier run may have left it
        self.ip(&["addr", "flush", "dev", interface])?;
        self.ip(&["addr", "add", &address, "dev", interface])?;
        self.ip(&["link", "set", interface, "up"])?;
        Ok(Some(place))
    }

    /// The first of our networks that the goggles are not in already by another interface.
    fn free_place(&self, interface: &str) -> Result<Place, String> {
        let mark = self.mark().map_err(|e| e.to_string())?;
        let is_free = |p: &Place| {
            let other = subnet::interface(p.address, &self.config.root);
            other.is_none_or(|name| name == p.interface)
        };
        let mut all = (0..TURNS).map(|turn| mark.place(interface, turn));
        all.find(is_free)
            .ok_or_else(|| "each network for the cable is taken".into())
    }

    fn guard(&mut self) {
        let now = Instant::now();
        if now < self.next_guard {
            return;
        }
        self.next_guard = now + TICK;
        self.stay_apart();
        if now >= self.next_walls {
            self.next_walls = now + AGAIN;
            self.look_after_walls();
            self.look_who_lends();
        }
    }

    /// Whoever switches it on for all interfaces, as for a hotspot, switches it on here too.
    fn stay_apart(&mut self) {
        let mut leaks = vec![];
        for door in &self.doors {
            let interface = &door.place.interface;
            let file = self.settings.file("ipv4", interface, "forwarding");
            let is_off = fs::read_to_string(&file).is_ok_and(|now| now.trim() == "0");
            if !is_off {
                let all = [("ipv4", "forwarding", "0")];
                let done = self.settings.set(interface, &all, interface == RNDIS);
                leaks.push((interface.clone(), done));
            }
        }
        for (interface, done) in leaks {
            self.log(&format!(
                "{interface}: forwarding was on, off again: {done:?}"
            ));
            if done.is_err() {
                // rather no page than a way into the Wi-Fi
                self.shut(&interface);
            }
        }
    }

    fn look_after_walls(&mut self) {
        let ours = self.doors.iter().map(|d| &d.place);
        let Some(place) = ours.into_iter().find(|p| p.interface != RNDIS).cloned() else {
            return;
        };
        if let Err(why) = self.close_wall(&place) {
            self.shut(&place.interface);
            let down = self.ip(&["link", "set", &place.interface, "down"]);
            self.fault(&place.interface, format!("{why}. Off: {}", down.is_ok()));
        }
    }

    /// DJI's program may come later than we, or go.
    fn look_who_lends(&mut self) {
        let is_wrong = |d: &Door| {
            let interface = &d.place.interface;
            interface == RNDIS && d.lends() == lenders::is_there(&self.config.root, RNDIS)
        };
        if self.doors.iter().any(is_wrong) {
            self.shut(RNDIS);
            self.next_doors = Instant::now();
        }
    }

    fn shut(&mut self, interface: &str) {
        self.doors.retain(|d| d.place.interface != interface);
        self.next_doors = Instant::now() + AGAIN;
    }

    fn fault(&mut self, interface: &str, why: String) {
        self.next_doors = Instant::now() + AGAIN;
        self.once(interface, why);
    }

    fn serve(&mut self, enters: &impl Fn(TcpStream)) {
        let mut all: Vec<_> = self.doors.iter().flat_map(Door::waits).collect();
        let wait = Timespec::try_from(TICK).ok();
        match poll(&mut all, wait.as_ref()) {
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(e) => {
                self.log(&format!("waiting for the cable: {e}"));
                thread::sleep(TICK);
            }
        }
        let mut said = vec![];
        self.doors.retain_mut(|door| match door.serve(enters) {
            Ok(()) => true,
            Err(e) => {
                said.push((door.place.interface.clone(), e.to_string()));
                false
            }
        });
        for (interface, why) in said {
            self.fault(&interface, why);
        }
        // a bridge on the computer, or a computer that does not take the hardware address we gave it
        let asked = self.doors.iter_mut().filter_map(|door| {
            let is_new = door.stranger();
            is_new.then(|| door.place.interface.clone())
        });
        for interface in asked.collect::<Vec<_>>() {
            self.log(&format!(
                "{interface}: another hardware address asks, it gets none"
            ));
        }
    }

    fn ip(&self, args: &[&str]) -> Result<String, String> {
        self.program("ip", args)
    }

    fn program(&self, name: &str, args: &[&str]) -> Result<String, String> {
        let path = Path::new("system/bin").join(name);
        let done = Command::new(self.config.root.join(path))
            .args(args)
            .output()
            .map_err(|e| format!("{name}: {e}"))?;
        if !done.status.success() {
            let why = String::from_utf8_lossy(&done.stderr);
            return Err(format!("{name}: {}: {}", done.status, why.trim()));
        }
        Ok(String::from_utf8_lossy(&done.stdout).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gadget::{CONTROLLERS, GADGET, MODE};
    use crate::FORWARDS;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;
    use std::sync::mpsc;

    struct Goggles(PathBuf);

    impl Goggles {
        fn put(&self, file: &str, text: &str) {
            let file = self.0.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        fn forwards(&self, interface: &str, is: &str) {
            let file = format!("proc/sys/net/ipv4/conf/{interface}/forwarding");
            self.put(&file, &format!("{is}\n"));
        }
    }

    impl Drop for Goggles {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// DJI's mode has our adapter: only the script lets go of it, at once or not at all. We say that it is there.
    #[test]
    fn an_adapter_in_another_mode_stays_and_is_said() {
        let root = std::env::temp_dir().join(format!("tg-usbnet-strange-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let goggles = Goggles(root.clone());
        let mode = |name| {
            let file = format!("{GADGET}/configs/c.1/strings/0x409/configuration");
            goggles.put(&file, name);
        };
        mode("rndis,mass_storage,bulk,acm,adb");
        goggles.put(&format!("{GADGET}/UDC"), "usb.0");
        for part in ["f1", "f10", "f11"] {
            symlink("x", root.join(GADGET).join("configs/c.1").join(part)).unwrap();
        }
        // one is there
        goggles.put(
            "proc/13/cmdline",
            &format!("sh\0-c\0(...)\0{}\0", away::NAME),
        );
        let (tell, told) = mpsc::channel();
        let config = Config {
            root: root.clone(),
            folder: root.join("kept"),
            shown: "Mia".into(),
        };
        let mut work = Work::new(config, Arc::default(), move |t| tell.send(t).unwrap());
        let mut looks = |is_late: bool| {
            if let Some((since, _)) = work.strange.as_mut().filter(|_| is_late) {
                *since = since.checked_sub(STAYS_AFTER).unwrap();
            }
            work.look_after_away();
            work.adapter();
            assert!(work.gadget.is_added() && work.gadget.is_bound());
            let stays = |t| match t {
                Told::Stays(is) => Some(is),
                _ => None,
            };
            told.try_iter().filter_map(stays).collect::<Vec<_>>()
        };
        assert_eq!(looks(false), [false; 0], "the script may be at it");
        assert_eq!(looks(true), [true]);
        assert_eq!(looks(true), [false; 0], "said once");
        mode(MODE);
        assert_eq!(looks(false), [false]);
    }

    /// The script let go of USB to take our adapter out of DJI's mode, and was ended before it took it again. Nobody else would.
    #[test]
    fn usb_the_script_let_go_of_is_taken_again() {
        let root = std::env::temp_dir().join(format!("tg-usbnet-trail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let goggles = Goggles(root.clone());
        let at = |file: &str| root.join(GADGET).join(file);
        goggles.put(
            &format!("{GADGET}/configs/c.1/strings/0x409/configuration"),
            "rndis,mass_storage,bulk,acm,adb",
        );
        goggles.put(&format!("{CONTROLLERS}/usb.0/state"), "configured\n");
        goggles.put(&format!("{GADGET}/UDC"), "usb.0");
        goggles.put(
            "proc/13/cmdline",
            &format!("sh\0-c\0(...)\0{}\0", away::NAME),
        );
        // it is in since the goggles were switched on
        fs::create_dir_all(at("functions/ecm.tg")).unwrap();
        // without f1
        for part in ["g2", "f11"] {
            symlink("x", at("configs/c.1").join(part)).unwrap();
        }
        let config = Config {
            root: root.clone(),
            folder: root.join("kept"),
            shown: "Mia".into(),
        };
        let mut work = Work::new(config, Arc::default(), |_| {});
        work.gadget.settles = Duration::from_millis(10);
        let is_bound = || !fs::read_to_string(at("UDC")).unwrap().trim().is_empty();
        let long_ago = Instant::now().checked_sub(2 * SETTLES);
        work.take_again();
        let let_go = |work: &mut Work<_>| {
            goggles.put(&format!("{GADGET}/UDC"), "\n");
            work.take_again();
            assert!(!is_bound(), "whoever is at it needs a while");
            work.unbound = work.unbound.and(long_ago);
            work.take_again();
            is_bound()
        };
        fs::remove_file(at("configs/c.1/f11")).unwrap();
        assert!(let_go(&mut work));
        // the next time it was not for us
        work.take_again();
        work.next_take = Instant::now();
        assert!(!let_go(&mut work));
        // and never what has no parts: that is init's "none"
        goggles.put(&format!("{GADGET}/UDC"), "usb.0");
        symlink("x", at("configs/c.1/f11")).unwrap();
        work.take_again();
        fs::remove_file(at("configs/c.1/f11")).unwrap();
        fs::remove_file(at("configs/c.1/g2")).unwrap();
        assert!(!let_go(&mut work));
    }

    /// Whether USB is let go cannot be read: DJI's mode may have it.
    #[test]
    fn what_cannot_be_read_lets_go_of_nothing() {
        let root = std::env::temp_dir().join(format!("tg-usbnet-unread-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let goggles = Goggles(root.clone());
        goggles.put(&format!("{CONTROLLERS}/usb.0/state"), "configured\n");
        fs::create_dir_all(root.join(GADGET).join("configs/c.1")).unwrap();
        // no text can be read from a folder
        fs::create_dir_all(root.join(GADGET).join("UDC")).unwrap();
        fs::create_dir_all(
            root.join(GADGET)
                .join("functions/mass_storage.0/lun.0/file"),
        )
        .unwrap();
        for part in ["f1", "f11"] {
            symlink("x", root.join(GADGET).join("configs/c.1").join(part)).unwrap();
        }
        let config = Config {
            root: root.clone(),
            folder: root.join("kept"),
            shown: "Mia".into(),
        };
        let mut work = Work::new(config, Arc::default(), |_| {});
        work.gadget.settles = Duration::from_millis(10);
        work.adapter();
        assert!(work.gadget.is_added());
        assert!(work.gadget.is_card_lent());
    }

    /// USB is ours, taken, and has been so for a while. Then only what [`used::why`] says keeps the adapter out, here an unknown drone.
    #[test]
    fn no_adapter_while_packets_are_passed_on() {
        let root = std::env::temp_dir().join(format!("tg-usbnet-work-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let goggles = Goggles(root.clone());
        goggles.put(
            &format!("{GADGET}/configs/c.1/strings/0x409/configuration"),
            MODE,
        );
        goggles.put(&format!("{GADGET}/UDC"), "usb.0");
        goggles.put(&format!("{CONTROLLERS}/usb.0/state"), "configured\n");
        for part in ["f1", "f10"] {
            symlink("x", root.join(GADGET).join("configs/c.1").join(part)).unwrap();
        }
        let (tell, told) = mpsc::channel();
        let config = Config {
            root: root.clone(),
            folder: root.join("kept"),
            shown: "Mia".into(),
        };
        let mut work = Work::new(config, Arc::default(), move |t| tell.send(t).unwrap());
        work.settled = Instant::now().checked_sub(2 * SETTLES);
        let mut looks = || {
            work.adapter();
            let mut all = vec![];
            for one in told.try_iter() {
                all.push(match one {
                    Told::Log(text) => text,
                    Told::Ready(is) => format!("{is:?}"),
                    Told::Computer(is) => format!("computer {is}"),
                    Told::Stays(is) => format!("stays {is}"),
                });
            }
            assert!(!root.join("kept").exists() && !work.is_refused);
            all.join("; ")
        };
        let refused = format!("{:?}", Err::<(), _>(FORWARDS));
        let waits = "USB: unchanged, waiting: drone or receiver on, or unknown";
        // nobody can tell
        let said = looks();
        assert!(said.ends_with(&refused), "{said}");
        for interface in ["all", "default", "lo", "wlan0"] {
            goggles.forwards(interface, "0");
        }
        assert_eq!(looks(), waits, "all are off");
        goggles.forwards("wlan0", "1");
        let said = looks();
        assert!(said.contains("wlan0") && said.ends_with(&refused), "{said}");
        assert_eq!(looks(), "", "said once");
        // it comes in by itself when that has ended
        goggles.forwards("wlan0", "0");
        looks();
        goggles.forwards("all", "1");
        assert!(looks().contains("all"), "and it is said again");
    }
}
