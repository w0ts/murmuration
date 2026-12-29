//! Which program a connection belongs to. The kernel says which socket it is, and every process shows its open sockets.

use std::collections::HashMap;
use std::fs;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::nets::from_proc;
use crate::packet::Proto;

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    /// The name of its file; `busybox:wget` for one that is many programs.
    pub name: String,
    /// tinkerglass', one of our services, or a program that one of them started.
    pub ours: bool,
    pub pid: u32,
    /// The user it runs as; most of DJI's are root (0).
    pub user: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ends {
    pub proto: Proto,
    pub here: SocketAddr,
    pub there: SocketAddr,
}

pub trait Who: Send {
    /// `None`: it is gone already, or the kernel does not say.
    fn find(&mut self, ends: &Ends) -> Option<Program>;
}

const MANY: [&str; 6] = ["busybox", "toybox", "sh", "mksh", "bash", "app_process64"];
const LONGEST_NAME: usize = 40;
/// A socket's number may be used again.
const REMEMBER: Duration = Duration::from_secs(20);
const MARK: &[u8] = b"TG_PLUGIN=";

pub struct Processes {
    proc: PathBuf,
    /// Files below it are ours.
    homes: Vec<PathBuf>,
    known: HashMap<u64, Program>,
    since: Instant,
}

pub struct Socket {
    pub ends: Ends,
    pub user: u32,
    pub number: u64,
}

impl Processes {
    pub fn new(proc: PathBuf, homes: Vec<PathBuf>) -> Self {
        Processes {
            proc,
            homes,
            known: HashMap::new(),
            since: Instant::now(),
        }
    }

    fn owner(&self, number: u64) -> Option<(PathBuf, u32)> {
        let wanted = PathBuf::from(format!("socket:[{number}]"));
        for process in fs::read_dir(&self.proc).ok()?.flatten() {
            let Some(pid) = process.file_name().to_str().and_then(|n| n.parse().ok()) else {
                continue;
            };
            let Ok(files) = fs::read_dir(process.path().join("fd")) else {
                continue;
            };
            for file in files.flatten() {
                if fs::read_link(file.path()).is_ok_and(|to| to == wanted) {
                    return Some((process.path(), pid));
                }
            }
        }
        None
    }

    fn program(&self, number: u64, user: u32) -> Option<Program> {
        let (process, pid) = self.owner(number)?;
        let file = fs::read_link(process.join("exe")).unwrap_or_default();
        let words = fs::read(process.join("cmdline")).unwrap_or_default();
        let environment = fs::read(process.join("environ")).unwrap_or_default();
        let marked = environment.split(|b| *b == 0).any(|v| v.starts_with(MARK));
        Some(Program {
            name: name(&file, &words),
            ours: marked || self.homes.iter().any(|h| file.starts_with(h)),
            pid,
            user,
        })
    }
}

impl Who for Processes {
    fn find(&mut self, ends: &Ends) -> Option<Program> {
        if self.since.elapsed() > REMEMBER {
            self.known.clear();
            self.since = Instant::now();
        }
        let all = sockets(&self.proc, ends.proto);
        let best = all.iter().filter_map(|s| Some((fits(&s.ends, ends)?, s)));
        let socket = best.max_by_key(|(how, _)| *how)?.1;
        if let Some(program) = self.known.get(&socket.number) {
            return Some(program.clone());
        }
        let program = self.program(socket.number, socket.user)?;
        self.known.insert(socket.number, program.clone());
        Some(program)
    }
}

/// How well a socket fits: one that is connected there before one that is open for everyone.
fn fits(socket: &Ends, ends: &Ends) -> Option<(bool, bool)> {
    let anyone = |a: IpAddr| a.is_unspecified();
    let there = socket.there == ends.there;
    let here = socket.here.ip() == ends.here.ip();
    let fine = socket.here.port() == ends.here.port()
        && (here || anyone(socket.here.ip()))
        && (there || anyone(socket.there.ip()));
    fine.then_some((there, here))
}

/// Every socket of this kind.
pub fn sockets(proc: &Path, proto: Proto) -> Vec<Socket> {
    let files: &[&str] = match proto {
        Proto::Tcp => &["tcp", "tcp6"],
        Proto::Udp => &["udp", "udp6"],
        // a ping is sent by a socket of its own kind or by a raw one; both have no ports
        Proto::Icmp => &["icmp", "icmp6", "raw", "raw6"],
        Proto::Other(_) => &["raw", "raw6"],
    };
    let mut all = vec![];
    for file in files {
        let text = fs::read_to_string(proc.join("net").join(file)).unwrap_or_default();
        all.extend(text.lines().skip(1).filter_map(|line| socket(line, proto)));
    }
    all
}

fn socket(line: &str, proto: Proto) -> Option<Socket> {
    let mut words = line.split_whitespace().skip(1);
    let (here, there) = (from_proc(words.next()?)?, from_proc(words.next()?)?);
    let user = words.nth(4)?.parse().ok()?;
    let number = words.nth(1)?.parse().ok().filter(|n| *n != 0)?;
    let with_ports = matches!(proto, Proto::Tcp | Proto::Udp);
    let end = |(ip, port)| SocketAddr::new(ip, if with_ports { port } else { 0 });
    let ends = Ends {
        proto,
        here: end(here),
        there: end(there),
    };
    Some(Socket { ends, user, number })
}

fn name(file: &Path, words: &[u8]) -> String {
    let last = |path: &str| path.rsplit('/').next().unwrap_or_default().to_string();
    let file = last(&file.to_string_lossy());
    let file = file.strip_suffix(" (deleted)").unwrap_or(&file).to_string();
    let mut words = words
        .split(|b| *b == 0)
        .map(|w| last(&String::from_utf8_lossy(w)))
        .filter(|w| !w.is_empty() && !w.starts_with('-'));
    let first = words.next().unwrap_or_default();
    let name = match file.as_str() {
        "" => first,
        many if MANY.contains(&many) => {
            let what = Some(first).filter(|f| f != many).or_else(|| words.next());
            what.map_or(file.clone(), |w| format!("{file}:{w}"))
        }
        _ => file,
    };
    // it goes into rules and on the screen
    let fine = |c: char| if c.is_ascii_graphic() { c } else { '_' };
    let name: String = name.chars().take(LONGEST_NAME).map(fine).collect();
    if name.is_empty() {
        "unknown".into()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn ends(here: &str, there: &str) -> Ends {
        Ends {
            proto: Proto::Tcp,
            here: here.parse().unwrap(),
            there: there.parse().unwrap(),
        }
    }

    #[test]
    fn names_of_programs() {
        let of = |file: &str, words: &[u8]| name(Path::new(file), words);
        assert_eq!(
            of("/system/bin/dji_network", b"dji_network\0-x\0"),
            "dji_network"
        );
        assert_eq!(
            of("/system/xbin/busybox", b"busybox\0udhcpc\0"),
            "busybox:udhcpc"
        );
        assert_eq!(
            of("/system/xbin/busybox", b"/system/bin/wget\0-q\0"),
            "busybox:wget"
        );
        assert_eq!(
            of("/system/bin/sh", b"sh\0-c\0/system/bin/x.sh\0"),
            "sh:x.sh"
        );
        assert_eq!(of("/data/x (deleted)", b""), "x");
        assert_eq!(of("", b"\x1b[31m evil\0"), "_[31m_evil");
        assert_eq!(of("", b""), "unknown");
    }

    #[test]
    fn a_connection_finds_its_program() {
        let dir = std::env::temp_dir().join(format!("tg-who-{}", std::process::id()));
        for folder in ["net", "7/fd", "8/fd"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        let head = "  sl  local_address rem_address   st tx rx tr tm->when retrnsmt   uid  timeout inode\n";
        let tail = "01 0:0 0:0 0 1000 0";
        // 10.0.0.1:4000 to 203.0.113.9:443, and one that listens on 4000
        let lines = format!(
            "{head} 0: 0100000A:0FA0 097100CB:01BB {tail} 55 1\n 1: 00000000:0FA0 00000000:0000 {tail} 66 1\nrubbish\n"
        );
        fs::write(dir.join("net/tcp"), lines).unwrap();
        for (pid, number, file) in [(7, 55, "/system/bin/dji_a"), (8, 66, "/data/tinkerglass/b")] {
            symlink(
                format!("socket:[{number}]"),
                dir.join(format!("{pid}/fd/3")),
            )
            .unwrap();
            symlink(file, dir.join(format!("{pid}/exe"))).unwrap();
        }
        let mut who = Processes::new(dir.clone(), vec!["/data/tinkerglass".into()]);
        let a = who.find(&ends("10.0.0.1:4000", "203.0.113.9:443")).unwrap();
        assert_eq!(
            (a.name.as_str(), a.ours, a.pid, a.user),
            ("dji_a", false, 7, 1000)
        );
        let b = who.find(&ends("10.0.0.1:4000", "203.0.113.8:99")).unwrap();
        assert_eq!((b.name.as_str(), b.ours, b.pid), ("b", true, 8));
        assert_eq!(who.find(&ends("10.0.0.1:4001", "203.0.113.9:443")), None);
        fs::remove_dir_all(dir).unwrap();
    }
}
