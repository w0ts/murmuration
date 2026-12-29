//! For a kernel that cannot hold packets: we own the only way out. As long as there is a way to the internet, two routes that
//! are closer than it (`0.0.0.0/1` and `128.0.0.0/1`) send all of the outside to a gateway that does not exist: a frame to
//! the goggles' own address, which no router passes on. We see it on the device, and send it on to the real gateway if the
//! judge lets it pass. The way itself, all inner networks and everybody's routes stay as they are.
//!
//! It fails open: the routes are gone when the device goes down, and a small shell, which waits for our end, takes them
//! away when we end in any way.

use std::collections::{BTreeSet, HashMap};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{fs, thread};

use rustix::process::{kill_process_group, Pid, Signal};
use tg_plugin::wire::MARK;

use crate::filter::{lock, now, Shared, GO_ON};
use crate::frame::{self, Mac};
use crate::packet;
use crate::tap::{own, Tap};
use crate::tool::{self, Done, LONGEST, STOPPED, TOO_LONG};

const HALVES: [(&str, u32); 2] = [("0.0.0.0/1", 0), ("128.0.0.0/1", 128)];
/// Our gateways that do not exist are in 198.18.0.0/15, which nobody uses: each run has one of its own.
const NOWHERE: [u8; 2] = [198, 18];
const WAIT: Duration = Duration::from_millis(200);
const PATIENCE: Duration = Duration::from_secs(1);
/// The kernel forgets the gateway's address when nobody asks.
const ASK: Duration = Duration::from_secs(30);
/// Nobody answers there. It only makes the kernel ask who the gateway is.
const DISCARD: u16 = 9;
const FLOWS: usize = 1024;
const SHELL: &str = "system/bin/sh";
const IP: &str = "system/bin/ip";

/// The way to the internet.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub device: String,
    pub gateway: Ipv4Addr,
}

struct Route {
    device: String,
    to: Ipv4Addr,
    gateway: Ipv4Addr,
    metric: u32,
    bits: u32,
}

fn routes(proc: &Path) -> Vec<Route> {
    let all = fs::read_to_string(proc.join("net/route")).unwrap_or_default();
    all.lines().filter_map(route).collect()
}

/// The networks the goggles are part of on every device but this one.
pub fn links_but(proc: &Path, device: &str) -> Vec<String> {
    let all = routes(proc).into_iter();
    let links = all.filter(|r| r.gateway.is_unspecified() && r.bits > 0 && r.device != device);
    text(links)
}

/// The networks the goggles are part of on this device.
pub fn links_of(proc: &Path, device: &str) -> Vec<String> {
    let all = routes(proc).into_iter();
    text(all.filter(|r| r.gateway.is_unspecified() && r.bits > 0 && r.device == device))
}

/// Each once.
fn text(links: impl Iterator<Item = Route>) -> Vec<String> {
    let all: BTreeSet<String> = links.map(|r| format!("{}/{}", r.to, r.bits)).collect();
    all.into_iter().collect()
}

fn route(line: &str) -> Option<Route> {
    let words: Vec<&str> = line.split_whitespace().collect();
    // the kernel prints addresses as this computer stores them
    let word = |i: usize| u32::from_str_radix(words.get(i)?, 16).ok();
    let address = |i| Some(Ipv4Addr::from(word(i)?.to_ne_bytes()));
    Some(Route {
        device: (*words.first()?).into(),
        to: address(1)?,
        gateway: address(2)?,
        metric: words.get(6)?.parse().ok()?,
        bits: word(7)?.count_ones(),
    })
}

fn is_ours(r: &Route) -> bool {
    let half = HALVES.iter().any(|h| r.to == Ipv4Addr::from(h.1 << 24));
    r.bits == 1 && half && r.gateway.octets()[..2] == NOWHERE
}

impl Way {
    pub fn find(proc: &Path) -> Option<Way> {
        let all = routes(proc).into_iter();
        let ways = all.filter(|r| r.bits == 0 && r.to.is_unspecified());
        let best = ways
            .filter(|r| !r.gateway.is_unspecified())
            .min_by_key(|r| r.metric)?;
        Some(Way {
            device: best.device,
            gateway: best.gateway,
        })
    }
}

/// IPv6 has a way out, which this cannot hold. The goggles' kernel has no IPv6.
pub fn has_ipv6(proc: &Path) -> bool {
    let all = fs::read_to_string(proc.join("net/ipv6_route")).unwrap_or_default();
    let nothing = "0".repeat(32);
    all.lines().any(|l| {
        let words: Vec<&str> = l.split_whitespace().collect();
        words.first() == Some(&nothing.as_str())
            && words.get(1) == Some(&"00")
            && words.last() != Some(&"lo")
    })
}

fn mac(proc: &Path, way: &Way) -> Option<Mac> {
    let all = fs::read_to_string(proc.join("net/arp")).unwrap_or_default();
    all.lines().find_map(|l| {
        let words: Vec<&str> = l.split_whitespace().collect();
        let same = words.first()?.parse() == Ok(way.gateway) && words.get(5)? == &way.device;
        if !same {
            return None;
        }
        let parts = words.get(3)?.split(':');
        let all: Vec<u8> = parts
            .filter_map(|p| u8::from_str_radix(p, 16).ok())
            .collect();
        Mac::try_from(all).ok().filter(|m| *m != [0; 6])
    })
}

#[derive(Clone)]
pub struct Tools {
    ip: PathBuf,
    shell: PathBuf,
    proc: PathBuf,
    /// [`GO_ON`], until the service stops: then nothing new is made, and only what takes away runs.
    end: Arc<AtomicU8>,
}

impl Tools {
    pub fn find(root: &Path, proc: &Path, end: Arc<AtomicU8>) -> Done<Self> {
        let find = |name: &str| {
            let file = root.join(name);
            let there = file.exists().then_some(file);
            there.ok_or(format!("the goggles have no {name}"))
        };
        Ok(Tools {
            ip: find(IP)?,
            shell: find(SHELL)?,
            proc: proc.into(),
            end,
        })
    }

    fn is_over(&self) -> bool {
        self.end.load(Ordering::Relaxed) != GO_ON
    }

    fn ip(&self, line: &str, limit: Duration, is_over: impl Fn() -> bool) -> Done<String> {
        let mut command = Command::new(&self.ip);
        let done = tool::run(command.args(line.split(' ')), "", limit, is_over);
        done.map_err(|e| format!("ip {line}: {e}"))
    }

    fn run(&self, line: &str) -> Done<String> {
        self.ip(line, LONGEST, || self.is_over())
    }

    /// Also when the service stops. All of them together have the time of one. The first that did not work is told.
    fn undo(&self, lines: &[String]) -> Done<()> {
        let by = Instant::now() + LONGEST;
        let done = lines.iter().map(|line| {
            let left = by.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("ip {line}: {TOO_LONG}"));
            }
            self.ip(line, left, || false).map(drop)
        });
        // all are tried
        done.fold(Ok(()), Result::and)
    }

    /// Takes away what an earlier run left.
    pub fn clear(&self) -> Done<()> {
        let all = routes(&self.proc);
        let ours = all.iter().filter(|r| is_ours(r));
        let lines: Vec<String> = ours
            .flat_map(|r| {
                let (to, gateway, device) = (r.to, r.gateway, &r.device);
                let route = format!("route del {to}/1 via {gateway} dev {device}");
                [route, format!("neigh del {gateway} dev {device}")]
            })
            .collect();
        self.undo_all(&lines)
    }

    fn has_routes(&self) -> bool {
        routes(&self.proc).iter().any(is_ours)
    }

    /// What counts is that no route is left: a neighbour may be gone with its device.
    fn undo_all(&self, lines: &[String]) -> Done<()> {
        let done = self.undo(lines);
        if self.has_routes() {
            return done.and(Err("our routes are still there".into()));
        }
        Ok(())
    }

    /// A packet's most bytes on the device.
    fn longest(&self, device: &str) -> Done<usize> {
        let said = self.run(&format!("link show dev {device}"))?;
        let mut words = said.split_whitespace().skip_while(|w| *w != "mtu");
        let longest = words.nth(1).and_then(|n| n.parse().ok());
        longest.ok_or(format!("{device} does not say how long a packet is"))
    }
}

/// Takes our routes away when we are gone, also by force. It is not one of the plugin's programs for the core, which ends
/// those together with us.
struct Guard {
    child: Child,
    line: Option<ChildStdin>,
    tools: Tools,
    undo: Vec<String>,
}

impl Guard {
    fn start(tools: &Tools, undo: Vec<String>) -> Done<Self> {
        let ip = tools.ip.display();
        let all: String = undo.iter().map(|u| format!("; '{ip}' {u}")).collect();
        let mut command = Command::new(&tools.shell);
        command.arg("-c").arg(format!("read x{all}"));
        command.env_remove(MARK).process_group(0);
        command.stdin(Stdio::piped());
        command.stdout(Stdio::null()).stderr(Stdio::null());
        let started = command.spawn();
        let mut child = started.map_err(|e| format!("{}: {e}", tools.shell.display()))?;
        let line = child.stdin.take();
        Ok(Guard {
            child,
            line,
            tools: tools.clone(),
            undo,
        })
    }

    /// It hangs, or the `ip` it started: both are ended.
    fn force(&mut self) {
        // not collected yet, so the number is still its own
        let group = Pid::from_child(&self.child);
        if let Err(e) = kill_process_group(group, Signal::KILL) {
            eprintln!("the gate's guard cannot be ended: {e}");
        }
        tool::end(&mut self.child);
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        // its word to begin
        drop(self.line.take());
        let ended = tool::wait(&mut self.child, Instant::now() + LONGEST, || false);
        if !matches!(ended, Ok(Some(_))) {
            self.force();
        } else if !self.tools.has_routes() {
            return;
        }
        match self.tools.undo_all(&self.undo) {
            Ok(()) => eprintln!("the gate's guard did not do its work: done without it"),
            Err(e) => eprintln!("our routes stay until the Wi-Fi goes off: {e}"),
        }
    }
}

pub struct Gate {
    pub way: Way,
    tap: Tap,
    own: Vec<IpAddr>,
    longest: usize,
    router: Mac,
    asked: Instant,
    /// What the other side of a connection takes in one packet.
    most: HashMap<(SocketAddr, u16), u16>,
    proc: PathBuf,
    /// Last: it takes the routes away.
    _guard: Guard,
}

impl Gate {
    pub fn open(tools: &Tools, way: Way) -> Done<Self> {
        let text = |e: std::io::Error| format!("{}: {e}", way.device);
        let longest = tools.longest(&way.device)?;
        let router = router(tools, &way)?;
        // it listens before anything comes
        let tap = Tap::open(&way.device, WAIT).map_err(text)?;
        let own = own().map_err(text)?;
        let id = std::process::id().to_be_bytes();
        let nowhere = Ipv4Addr::new(NOWHERE[0], NOWHERE[1], id[2], id[3]);
        let device = &way.device;
        let ways = HALVES.map(|(half, _)| format!("route del {half} via {nowhere} dev {device}"));
        let neighbour = format!("neigh del {nowhere} dev {device}");
        let guard = Guard::start(tools, [&ways[..], &[neighbour]].concat())?;
        let mac = tap.mac.map(|b| format!("{b:02x}")).join(":");
        tools.run(&format!(
            "neigh replace {nowhere} lladdr {mac} nud permanent dev {device}"
        ))?;
        for (half, _) in HALVES {
            tools.run(&format!(
                "route add {half} via {nowhere} dev {device} onlink"
            ))?;
        }
        Ok(Gate {
            tap,
            own,
            longest,
            router,
            asked: Instant::now(),
            most: HashMap::new(),
            proc: tools.proc.clone(),
            _guard: guard,
            way,
        })
    }

    /// Whether all is as it was made. It also keeps the gateway's address.
    pub fn is_whole(&mut self) -> bool {
        if self.asked.elapsed() >= ASK {
            self.asked = Instant::now();
            ask(self.way.gateway);
        }
        if let Some(router) = mac(&self.proc, &self.way) {
            self.router = router;
        }
        let ours = routes(&self.proc);
        let ours = ours.iter().filter(|r| is_ours(r)).count();
        ours == HALVES.len() && Way::find(&self.proc).as_ref() == Some(&self.way)
    }

    /// Takes the next frame, if one comes.
    pub fn next(&mut self, judge: &Shared) -> Done<()> {
        let mac = self.tap.mac;
        let text = |e: std::io::Error| format!("{}: {e}", self.way.device);
        let Some((data, outgoing)) = self.tap.next().map_err(text)? else {
            return Ok(());
        };
        let Some(f) = frame::parse(data) else {
            return Ok(());
        };
        let Some(p) = packet::parse(f.packet) else {
            return Ok(());
        };
        let now = now();
        if !outgoing {
            if f.from != mac {
                note_most(&mut self.most, &p, f.packet);
                lock(judge).packet(&p, true, now);
            }
            return Ok(());
        }
        if f.to != mac {
            // inside, or sent by us. Only a question for a name is of interest
            let mut judge = lock(judge);
            if judge.inner.has(p.to) {
                judge.saw_question(&p, now);
            }
            return Ok(());
        }
        // what the goggles pass on for a phone is not theirs
        let passes = !self.own.contains(&p.from) || lock(judge).packet(&p, false, now);
        if passes {
            let most = self.most.get(&((p.to, p.to_port).into(), p.from_port));
            for frame in frame::ready(f.packet, self.router, mac, self.longest, most.copied()) {
                self.tap.send(&frame).map_err(text)?;
            }
        }
        Ok(())
    }
}

fn note_most(all: &mut HashMap<(SocketAddr, u16), u16>, p: &packet::Packet, data: &[u8]) {
    if let Some(most) = frame::most(data) {
        if all.len() >= FLOWS {
            all.clear();
        }
        all.insert(((p.from, p.from_port).into(), p.to_port), most);
    }
}

/// Who the gateway is on this network.
fn router(tools: &Tools, way: &Way) -> Done<Mac> {
    let end = Instant::now() + PATIENCE;
    loop {
        if let Some(mac) = mac(&tools.proc, way) {
            return Ok(mac);
        }
        if tools.is_over() {
            return Err(STOPPED.into());
        }
        if Instant::now() >= end {
            return Err(format!("the gateway {} does not answer", way.gateway));
        }
        ask(way.gateway);
        thread::sleep(Duration::from_millis(50));
    }
}

fn ask(gateway: Ipv4Addr) {
    let sent = UdpSocket::bind("0.0.0.0:0").and_then(|s| s.send_to(&[], (gateway, DISCARD)));
    if let Err(e) = sent {
        eprintln!("the gateway {gateway}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slow::{folder, program};

    const HEAD: &str = "Iface Destination Gateway Flags RefCnt Use Metric Mask MTU Window IRTT\n";

    fn proc(name: &str, file: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tg-gate-{name}-{}", std::process::id()));
        fs::create_dir_all(dir.join("net")).unwrap();
        fs::write(dir.join("net").join(file), text).unwrap();
        dir
    }

    #[test]
    fn the_way_out() {
        let rest = "rndis0 003CA8C0 00000000 0001 0 0 0 00FFFFFF 0 0 0\n";
        let dir = proc("way", "route", &format!("{HEAD}{rest}"));
        // as measured on the goggles: no way
        assert_eq!(Way::find(&dir), None);
        let way = "wlan0 00000000 0101A8C0 0003 0 0 5 00000000 0 0 0\n";
        let worse = "eth1 00000000 0102A8C0 0003 0 0 9 00000000 0 0 0\n";
        let ours = "wlan0 00000080 080012C6 0003 0 0 0 00000080 0 0 0\n";
        fs::write(
            dir.join("net/route"),
            format!("{HEAD}{ours}{rest}{worse}{way}rubbish\n"),
        )
        .unwrap();
        let found = Way::find(&dir).unwrap();
        assert_eq!(
            (found.device.as_str(), found.gateway),
            ("wlan0", [192, 168, 1, 1].into())
        );
        assert_eq!(routes(&dir).iter().filter(|r| is_ours(r)).count(), 1);
        fs::write(
            dir.join("net/arp"),
            "IP address HW type Flags HW address Mask Device\n192.168.1.1 0x1 0x2 aa:bb:cc:00:11:22 * wlan0\n",
        )
        .unwrap();
        assert_eq!(mac(&dir, &found), Some([0xaa, 0xbb, 0xcc, 0, 0x11, 0x22]));
        fs::write(
            dir.join("net/arp"),
            "192.168.1.1 0x1 0x0 00:00:00:00:00:00 * wlan0\n",
        )
        .unwrap();
        assert_eq!(mac(&dir, &found), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_way_with_ipv6() {
        let zero = "0".repeat(32);
        let line = |device| format!("{zero} 00 {zero} 00 {zero} ffffffff 1 0 200200 {device}\n");
        let dir = proc("six", "ipv6_route", &line("lo"));
        assert!(!has_ipv6(&dir));
        fs::write(dir.join("net/ipv6_route"), line("wlan0")).unwrap();
        assert!(has_ipv6(&dir));
        fs::remove_dir_all(dir).unwrap();
    }

    const OURS: &str = "wlan0 00000000 010012C6 0003 0 0 0 00000080 0 0 0\n";

    fn tools(dir: &Path, end: u8) -> Tools {
        Tools::find(dir, &dir.join("proc"), Arc::new(AtomicU8::new(end))).unwrap()
    }

    /// `ip` writes down what it is asked, and the routes are gone after it.
    fn ip(dir: &Path, first: &str) {
        let text = format!(
            "{first}\necho \"$*\" >> '{0}/log'; : > '{0}/proc/net/route'",
            dir.display()
        );
        program(dir, "ip", &text);
    }

    fn log(dir: &Path) -> String {
        fs::read_to_string(dir.join("log")).unwrap_or_default()
    }

    #[test]
    fn a_guard_that_never_ends_is_replaced() {
        let dir = folder("guard");
        ip(&dir, "");
        // it hears nothing, and has a child that hangs too
        program(&dir, "sh", "sleep 99 & sleep 99");
        fs::write(dir.join("proc/net/route"), OURS).unwrap();
        let guard = Guard::start(&tools(&dir, 1), vec!["route del x".into()]).unwrap();
        let group = Pid::from_child(&guard.child);
        let start = Instant::now();
        drop(guard);
        let took = start.elapsed();
        assert!(took < 2 * LONGEST, "{took:?}");
        assert_eq!(log(&dir), "route del x\n");
        thread::sleep(Duration::from_millis(100));
        assert!(
            rustix::process::test_kill_process_group(group).is_err(),
            "its child still runs"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_ip_that_never_ends_stops_nobody() {
        let dir = folder("ip");
        ip(&dir, "exec sleep 99");
        std::os::unix::fs::symlink("/bin/sh", dir.join("system/bin/sh")).unwrap();
        fs::write(dir.join("proc/net/route"), OURS).unwrap();
        let took = |work: &dyn Fn()| {
            let start = Instant::now();
            work();
            start.elapsed()
        };
        let late = Duration::from_millis(300);
        let going = tools(&dir, GO_ON);
        let once = took(&|| assert!(going.longest("wlan0").unwrap_err().ends_with(TOO_LONG)));
        assert!(once >= LONGEST && once < LONGEST + late, "{once:?}");
        let cleared = took(&|| assert!(going.clear().is_err()));
        assert!(cleared < LONGEST + late, "all together: {cleared:?}");
        let stopped = took(&|| assert!(tools(&dir, 1).longest("wlan0").is_err()));
        assert!(stopped < late, "{stopped:?}");
        // the guard's own ip hangs, and ours
        let whole = took(&|| drop(Guard::start(&going, vec!["route del x".into()]).unwrap()));
        assert!(whole < 2 * LONGEST + late, "{whole:?}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_guard_whose_ip_fails_is_helped() {
        let dir = folder("fails");
        let once = dir.join("once").display().to_string();
        ip(
            &dir,
            &format!("[ -e '{once}' ] || {{ : > '{once}'; exit 2; }}"),
        );
        std::os::unix::fs::symlink("/bin/sh", dir.join("system/bin/sh")).unwrap();
        fs::write(dir.join("proc/net/route"), OURS).unwrap();
        drop(Guard::start(&tools(&dir, 1), vec!["route del x".into()]).unwrap());
        assert_eq!(log(&dir), "route del x\n");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_guard_that_works_is_not_helped() {
        let dir = folder("good");
        ip(&dir, "");
        std::os::unix::fs::symlink("/bin/sh", dir.join("system/bin/sh")).unwrap();
        let undo = vec!["route del x".into(), "neigh del y".into()];
        drop(Guard::start(&tools(&dir, 1), undo).unwrap());
        assert_eq!(log(&dir), "route del x\nneigh del y\n");
        fs::remove_dir_all(dir).unwrap();
    }
}
