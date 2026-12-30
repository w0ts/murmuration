//! Home's side of os/CHANNEL.md: the core tells what runs (Network, Web page, ...), and is asked. Never waited for.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;

use home_ui::socket;

use crate::field::{Field, Kind, Only};
use crate::scan::{cut, number};
use crate::services::{self, Login, Phase, Service, ServiceRow, Services, Tone};

const AGAIN_MS: i64 = 1000;
const SERVICES: usize = 16;
const FIELDS: usize = 48;
const CHOICES: usize = 16;
const ONLY: usize = 4;
const ROWS: usize = 12;
const LINE: usize = 4096;
/// Reads in one turn: the buttons come first
const READS: usize = 32;

/// What a value or a help is about
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum About {
    #[default]
    Nothing,
    Service,
    Field,
    Row,
}

#[derive(Default)]
pub struct Core {
    line: Option<UnixStream>,
    /// Not before: the next try
    again: i64,
    number: u32,
    unread: Vec<u8>,
    greeted: bool,
    /// The state that arrives. `now` stands until its end
    next: Option<Vec<Service>>,
    next_login: Option<Login>,
    about: About,
    leaving: usize,
    pub now: Services,
    /// Why the last request was refused; empty: it was not, or that was told
    pub said: String,
    /// How many `now` has no room for
    pub left_out: usize,
}

/// Not the core's language
#[derive(Debug, PartialEq, Eq)]
struct Foreign;

fn own(text: &str, room: usize) -> String {
    cut(text, room).to_owned()
}

fn whole(text: &str) -> i32 {
    number(text).and_then(|(n, _)| n.try_into().ok()).unwrap_or(0)
}

fn phase(word: &str) -> Phase {
    match word {
        "waiting" => Phase::Waiting,
        "starting" => Phase::Starting,
        "on" => Phase::On,
        "stopping" => Phase::Stopping,
        "failed" => Phase::Failed,
        _ => Phase::Off,
    }
}

fn tone(word: &str) -> Tone {
    match word {
        "good" => Tone::Good,
        "warning" => Tone::Warning,
        "bad" => Tone::Bad,
        _ => Tone::Quiet,
    }
}

fn kind(word: &str) -> Option<Kind> {
    Some(match word {
        "switch" => Kind::Switch,
        "choice" => Kind::Choice,
        "number" => Kind::Number,
        "text" => Kind::Text,
        "secret" => Kind::Secret,
        // one of later: not shown
        _ => return None,
    })
}

impl Field {
    fn told(&mut self, t: &[&str; 5]) {
        match t[0] {
            "choice" if self.choices.len() < CHOICES => self.choices.push(own(t[1], 59)),
            "range" => (self.min, self.max, self.step) = (whole(t[1]), whole(t[2]), whole(t[3]).max(1)),
            "only_with" if self.only.len() < ONLY => self.only.push(Only { key: own(t[1], 39), values: own(t[2], 127) }),
            _ => {}
        }
    }
}

impl Service {
    fn told(&mut self, about: About, t: &[&str; 5]) -> About {
        match t[0] {
            "phase" => self.phase = phase(t[1]),
            "why" => self.why = own(t[1], 159),
            "status" => (self.tone, self.text, self.detail) = (tone(t[1]), own(t[2], 95), own(t[3], 159)),
            "power_on" => self.power_on = Some(t[1].starts_with('1')),
            "follows" => self.follows = true,
            "setting" => {
                let Some(kind) = kind(t[2]).filter(|_| self.fields.len() < FIELDS) else { return About::Nothing };
                self.fields.push(Field { kind, live: true, step: 1, key: own(t[1], 39), label: own(t[3], 63), ..Field::default() });
                return About::Field;
            }
            "row" | "note" => {
                if self.rows.len() == ROWS {
                    return About::Nothing;
                }
                let note = t[0] == "note";
                let (id, label) = if note { ("", t[1]) } else { (t[1], t[2]) };
                self.rows.push(ServiceRow { note, id: own(id, 39), label: own(label, 159), ..ServiceRow::default() });
                return About::Row;
            }
            "value" | "help" => self.about_last(about, t[0] == "help", t[1]),
            "says" => {
                if let Some(r) = self.rows.last_mut().filter(|_| about == About::Row) {
                    r.state = own(t[1], 159);
                }
            }
            _ => {
                if let Some(f) = self.fields.last_mut().filter(|_| about == About::Field) {
                    f.told(t);
                }
            }
        }
        about
    }

    fn about_last(&mut self, about: About, help: bool, text: &str) {
        match (about, self.fields.last_mut(), self.rows.last_mut()) {
            (About::Service, ..) if help => self.help = own(text, 159),
            (About::Field, Some(f), _) if help => f.help = own(text, 159),
            (About::Field, Some(f), _) => f.value = own(text, 127),
            (About::Row, _, Some(r)) if help => r.help = own(text, 159),
            (About::Row, _, Some(r)) => r.value = own(text, 127),
            _ => {}
        }
    }
}

impl Core {
    /// Whether there is a new state
    fn take(&mut self, line: &str) -> Result<bool, Foreign> {
        let mut t = [""; 5];
        line.split('\t').zip(&mut t).for_each(|(word, to)| *to = word);
        if !self.greeted {
            self.greeted = t[..2] == ["tg-core", "1"];
            return if self.greeted { Ok(false) } else { Err(Foreign) };
        }
        match (t[0], &mut self.next) {
            ("state", _) => {
                (self.next, self.next_login) = (Some(Vec::new()), None);
                (self.leaving, self.about) = (0, About::Nothing);
            }
            ("no", _) => self.said = own(if t[2].is_empty() { "Not available" } else { t[2] }, 159),
            (_, None) => {}
            // before the services
            ("login", Some(next)) if next.is_empty() => {
                let login = self.next_login.get_or_insert_default();
                match t[1] {
                    services::USER => login.user = own(t[2], 20),
                    services::PASSWORD => login.has_password = !t[2].is_empty(),
                    _ => {}
                }
            }
            // the first ones are shown, and what follows is about this one
            ("service", Some(next)) if next.len() == SERVICES => self.leaving += 1,
            ("service", Some(next)) => {
                next.push(Service { id: own(t[1], 39), name: services::shown_name(t[1], own(t[2], 47)), ..Service::default() });
                self.about = About::Service;
            }
            ("end", next) => {
                self.now.list = next.take().unwrap_or_default();
                // it works for others and has nothing to set or to show
                self.now.list.retain(|s| !s.follows || !s.fields.is_empty() || !s.rows.is_empty() || s.phase == Phase::Failed);
                self.now.login = self.next_login.take();
                (self.now.seen, self.left_out) = (true, self.leaving);
                return Ok(true);
            }
            (_, Some(next)) => {
                if let Some(s) = next.last_mut().filter(|_| self.leaving == 0) {
                    self.about = s.told(self.about, &t);
                }
            }
        }
        Ok(false)
    }

    fn take_lines(&mut self) -> Result<bool, Foreign> {
        let mut changed = false;
        let unread = std::mem::take(&mut self.unread);
        let end = unread.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        for line in unread[..end].split_inclusive(|b| *b == b'\n') {
            changed |= self.take(&String::from_utf8_lossy(&line[..line.len() - 1]))?;
        }
        self.unread = unread[end..].to_vec();
        if self.unread.len() >= LINE {
            Err(Foreign) // a line without an end
        } else {
            Ok(changed)
        }
    }

    fn hang_up(&mut self, now: i64) -> bool {
        let had = !self.now.list.is_empty();
        self.now.list.clear();
        self.now.login = None;
        (self.line, self.greeted, self.next, self.again) = (None, false, None, now + AGAIN_MS);
        self.unread.clear();
        had
    }

    /// Connects and reads. Whether something is different
    pub fn step(&mut self, path: &Path, now: i64) -> bool {
        let mut changed = false;
        if self.line.is_none() && now >= self.again {
            self.again = now + AGAIN_MS;
            // it is tried again
            self.line = socket::call(path).ok();
        }
        for _ in 0..READS {
            let Some(line) = &mut self.line else { break };
            let mut bytes = [0; LINE];
            match line.read(&mut bytes) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Ok(n) if n > 0 => {
                    self.unread.extend(&bytes[..n]);
                    match self.take_lines() {
                        Ok(is) => changed |= is,
                        Err(Foreign) => changed |= self.hang_up(now),
                    }
                }
                _ => changed |= self.hang_up(now),
            }
        }
        self.now.there = self.line.is_some() && !self.now.list.is_empty();
        changed || !self.said.is_empty()
    }

    pub fn find(&self, id: &str) -> Option<&Service> {
        self.now.list.iter().find(|s| s.id == id)
    }

    /// `what`: on, off, power_on, set, press. `a` and `b`: empty for none
    pub fn ask(&mut self, what: &str, id: &str, a: &str, b: &str) -> io::Result<()> {
        let Some(line) = &mut self.line else { return Err(io::ErrorKind::NotConnected.into()) };
        self.number += 1;
        let (before_a, before_b) = (if a.is_empty() { "" } else { "\t" }, if what == "set" { "\t" } else { "" });
        let text = format!("{}\t{what}\t{id}{before_a}{a}{before_b}{b}\n", self.number);
        if text.len() >= LINE {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if line.write(text.as_bytes())? == text.len() {
            Ok(())
        } else {
            Err(io::ErrorKind::WriteZero.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    const STATE: &str = "tg-core\t1\nstate\nservice\tnetwork\tNetwork\nhelp\tWi-Fi for the other plugins\nphase\toff\nstatus\tquiet\t\t\npower_on\t0\n\
        setting\tmode\tchoice\tMode\nhelp\tMake a network, or join one.\nvalue\thotspot\nchoice\thotspot\nchoice\tjoin\n\
        setting\tchannel\tnumber\t2.4 GHz channel\nvalue\t6\nrange\t1\t13\t1\nonly_with\tmode\thotspot\nonly_with\thotspot_5g\toff\n\
        setting\tpsk\tsecret\tNetwork password\nhelp\tEmpty for an open network.\nvalue\t\nonly_with\tmode\tjoin\n\
        a word of later\tx\nsetting\tcolor\trainbow\tOf later\nvalue\tred\nrow\tforget\tForget\nhelp\tAll of them\nsays\tNone yet\nnote\tHello\nend\n";

    fn feed(c: &mut Core, text: &str) -> Result<bool, Foreign> {
        c.unread.extend(text.as_bytes());
        c.take_lines()
    }

    #[test]
    fn understands() {
        let mut c = Core::default();
        assert_eq!(feed(&mut c, STATE), Ok(true));
        let s = c.find("network").unwrap();
        assert_eq!((s.phase, s.power_on, s.fields.len(), s.rows.len(), &*s.help), (Phase::Off, Some(false), 3, 2, "Wi-Fi for the other plugins"));
        assert_eq!((s.fields[0].choices.len(), &*s.fields[0].value, s.fields[1].max, &*s.fields[1].value), (2, "hotspot", 13, "6"));
        assert_eq!((s.fields[2].kind, s.fields[1].is_shown(&s.fields), s.fields[2].is_shown(&s.fields)), (Kind::Secret, true, false));
        assert_eq!((s.rows[0].note, &*s.rows[0].help, &*s.rows[0].state, s.rows[1].note, &*s.rows[1].label), (false, "All of them", "None yet", true, "Hello"));
        // not before its end
        assert_eq!(feed(&mut c, "state\nservice\ta\tA\nphase\twaiting\n"), Ok(false));
        assert!(c.find("network").is_some());
        assert_eq!(feed(&mut c, "end\n"), Ok(true));
        assert!(c.find("network").is_none() && c.find("a").unwrap().is_on());
        assert_eq!(feed(&mut c, "no\t3\tInvalid value\n"), Ok(false));
        assert_eq!(c.said, "Invalid value");
    }

    #[test]
    fn a_service_without_a_switch() {
        let mut c = Core::default();
        feed(&mut c, "tg-core\t1\nstate\nservice\tshare\tSharing\nphase\ton\nfollows\nrow\tlink\tLink\nservice\tfeed\tVideo feed\nphase\ton\nfollows\nend\n")
            .unwrap();
        let s = c.find("share").unwrap();
        assert_eq!((s.follows, s.power_on), (true, None));
        assert!(c.find("feed").is_none(), "nothing of it is for the user");
        feed(&mut c, "state\nservice\tfeed\tVideo feed\nphase\tfailed\nfollows\nend\n").unwrap();
        assert!(c.find("feed").is_some());
    }

    #[test]
    fn the_login() {
        let mut c = Core::default();
        let state = |login: &str| format!("state\n{login}service\tx\tX\nlogin\tuser\tx\nend\n");
        feed(&mut c, &("tg-core\t1\n".to_owned() + &state("login\tuser\tmia\nlogin\tpassword\tset\n"))).unwrap();
        assert_eq!(c.now.login, Some(Login { user: "mia".into(), has_password: true }));
        feed(&mut c, &state("login\tuser\tgoggles\nlogin\tpassword\t\n")).unwrap();
        assert_eq!(c.now.login, Some(Login { user: "goggles".into(), has_password: false }));
        feed(&mut c, &state("")).unwrap();
        assert_eq!(c.now.login, None, "a core from before");
    }

    #[test]
    fn another_language() {
        assert_eq!(feed(&mut Core::default(), "tg-core\t2\n"), Err(Foreign));
        let mut c = Core::default();
        assert_eq!(feed(&mut c, "tg-core\t1\nphase\ton\nvalue\tx\nhelp\tx\nend\nchoice\tx\nstate\nvalue\tx\nend\n"), Ok(true));
        assert!(c.now.list.is_empty());
    }

    #[test]
    fn more_than_fits() {
        let mut c = Core::default();
        let mut text = String::from("tg-core\t1\nstate\nservice\tx\tX\n");
        (0..100).for_each(|i| text += &format!("setting\tk{i}\tchoice\tL\nvalue\tv\nrow\tr\tR\nvalue\tv\n"));
        assert_eq!(feed(&mut c, &(text + "end\n")), Ok(true));
        assert_eq!((c.now.list[0].fields.len(), c.now.list[0].rows.len()), (FIELDS, ROWS));
        for (n, shown, left_out) in [(9, 9, 0), (16, 16, 0), (17, 16, 1), (40, 16, 24), (2, 2, 0)] {
            let one = |i| format!("service\ts{i}\tS{i}\nphase\ton\nsetting\tk{i}\ttext\tK\nvalue\tv{i}\nrow\tr\tR\n");
            let all: String = (0..n).map(one).collect();
            assert_eq!(feed(&mut c, &format!("state\n{all}end\n")), Ok(true));
            assert_eq!((c.now.list.len(), c.left_out), (shown, left_out));
            let last = c.now.list.last().unwrap();
            assert_eq!((last.fields.len(), &*last.fields[0].value, last.rows.len()), (1, &*format!("v{}", shown - 1), 1));
        }
    }

    #[test]
    fn talks() {
        let dir = crate::testing::Folder::new("core");
        let path = dir.path("s");
        let mut c = Core::default();
        assert!(!c.step(&path, 1000) && c.ask("on", "a", "", "").is_err());
        let server = UnixListener::bind(&path).unwrap();
        assert!(!c.step(&path, 1500) && c.line.is_none()); // once a second
        assert!(!c.step(&path, 2100) && c.line.is_some());
        let (mut core, _) = server.accept().unwrap();
        core.write_all(&STATE.as_bytes()[..100]).unwrap(); // in two parts
        assert!(!c.step(&path, 2200));
        core.write_all(&STATE.as_bytes()[100..]).unwrap();
        assert!(c.step(&path, 2300) && c.now.there);
        c.ask("set", "network", "psk", "a\tb").unwrap();
        c.ask("on", "network", "", "").unwrap();
        c.ask("set", "network", "psk", "").unwrap();
        let mut got = [0; 200];
        let n = core.read(&mut got).unwrap();
        assert_eq!(std::str::from_utf8(&got[..n]).unwrap(), "1\tset\tnetwork\tpsk\ta\tb\n2\ton\tnetwork\n3\tset\tnetwork\tpsk\t\n");
        drop(core);
        assert!(c.step(&path, 2400) && !c.now.there && c.now.seen);
        assert!(!c.step(&path, 3500) && c.line.is_some());
        let (mut core, _) = server.accept().unwrap();
        core.write_all(&[b'x'; LINE * 2]).unwrap();
        c.step(&path, 3600);
        assert!(c.line.is_none());
    }
}
