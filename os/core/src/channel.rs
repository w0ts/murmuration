//! The socket for Home and other programs of ours. See `CHANNEL.md`. Nothing here ever waits for them.

use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};
use std::{fs, mem};

use tg_plugin::login;

use crate::state::{line, state};
use crate::Supervisor;

const HELLO: &str = "tg-core\t1\n";
const LONGEST_LINE: usize = 4096;
const CLIENTS: usize = 8;
const LONGEST_PATH: usize = 103;
/// At most five states a second
const BETWEEN_STATES: Duration = Duration::from_millis(200);
/// One that takes nothing for this long is closed.
const STUCK: Duration = Duration::from_secs(5);
/// No more requests are read from one that does not take its answers.
const ANSWERS: usize = 8 * 1024;

pub struct Channel {
    /// What everybody hears first
    hello: String,
    listener: UnixListener,
    clients: Vec<Client>,
    state: Rc<str>,
    number: u64,
    made: Option<Instant>,
}

struct Client {
    stream: UnixStream,
    heard: Vec<u8>,
    to_send: Vec<u8>,
    /// The state it has, or gets now
    number: u64,
    stuck: Option<Instant>,
    /// `send` lets go of it.
    gone: bool,
}

impl Channel {
    /// Also over the socket a killed core left. Only one core may do this: see `main.rs`.
    pub fn open(path: &Path) -> io::Result<Self> {
        if let Some(folder) = path.parent() {
            // nobody else gets in, also before the socket has its own mode
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(folder)?;
        }
        match fs::remove_file(path) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let listener = UnixListener::bind(path).map_err(|e| {
            let long = match path.as_os_str().len() {
                // Linux takes 107 bytes, a Mac 103
                n if n > LONGEST_PATH => format!(": the path is too long, {n} bytes"),
                _ => String::new(),
            };
            io::Error::new(e.kind(), format!("{}: {e}{long}", path.display()))
        })?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        Ok(Channel {
            hello: HELLO.into(),
            listener,
            clients: vec![],
            state: "".into(),
            number: 0,
            made: None,
        })
    }

    /// A whole line that everybody hears after the greeting.
    pub fn introduced(self, line: &str) -> Self {
        Channel {
            hello: format!("{HELLO}{line}"),
            ..self
        }
    }

    /// Call it often. `changed`: something in the core did.
    pub fn step(&mut self, core: &mut Supervisor, changed: bool) {
        self.accept();
        let mut changed = changed;
        for client in &mut self.clients {
            changed |= client.obey(core);
        }
        if changed {
            // the newest one is made when the next one may go out
            self.state = "".into();
        }
        let due = self.made.is_none_or(|at| at.elapsed() >= BETWEEN_STATES);
        if self.state.is_empty() && due && !self.clients.is_empty() {
            self.state = state(core).into();
            self.number += 1;
            self.made = Some(Instant::now());
        }
        let (now, number) = (self.state.clone(), self.number);
        self.clients.retain_mut(|c| c.send(&now, number));
    }

    fn accept(&mut self) {
        loop {
            match self.listener.accept() {
                Ok((stream, _)) if self.clients.len() < CLIENTS => {
                    match Client::new(stream, &self.hello) {
                        Ok(client) => self.clients.push(client),
                        Err(e) => eprintln!("channel: {e}"),
                    }
                }
                Ok(_) => eprintln!("channel: too many programs are connected"),
                Err(e) => {
                    if e.kind() != ErrorKind::WouldBlock {
                        eprintln!("channel: {e}");
                    }
                    return;
                }
            }
        }
    }
}

impl Client {
    fn new(stream: UnixStream, hello: &str) -> io::Result<Self> {
        check_user(&stream)?;
        stream.set_nonblocking(true)?;
        Ok(Client {
            stream,
            heard: vec![],
            to_send: hello.into(),
            number: 0,
            stuck: None,
            gone: false,
        })
    }

    /// Does what it asks for. True: something may have changed.
    fn obey(&mut self, core: &mut Supervisor) -> bool {
        let mut asked = false;
        let mut part = [0; 1024];
        while self.to_send.len() < ANSWERS {
            match self.stream.read(&mut part) {
                Ok(n) if n > 0 => self.heard.extend_from_slice(&part[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                _ => {
                    self.gone = true;
                    break;
                }
            }
            while let Some(end) = self.heard.iter().position(|b| *b == b'\n') {
                let rest = self.heard.split_off(end + 1);
                let one = mem::replace(&mut self.heard, rest);
                if let Some(answer) = request(core, &String::from_utf8_lossy(&one[..end])) {
                    self.to_send.extend_from_slice(answer.as_bytes());
                    asked = true;
                }
            }
            if self.heard.len() > LONGEST_LINE {
                eprintln!("channel: a line is too long");
                self.gone = true;
                break;
            }
        }
        asked
    }

    /// False: it is gone.
    fn send(&mut self, state: &str, number: u64) -> bool {
        if self.gone || self.stuck.is_some_and(|since| since.elapsed() >= STUCK) {
            return false;
        }
        if self.stuck.is_none() && self.number != number && !state.is_empty() {
            self.to_send.extend_from_slice(state.as_bytes());
            self.number = number;
        }
        while !self.to_send.is_empty() {
            match self.stream.write(&self.to_send) {
                Ok(n) if n > 0 => {
                    self.to_send.drain(..n);
                    self.stuck = None;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    self.stuck.get_or_insert_with(Instant::now);
                    return true;
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                _ => return false,
            }
        }
        true
    }
}

/// The answer; nothing for a line without a number.
fn request(core: &mut Supervisor, text: &str) -> Option<String> {
    let mut fields = text.splitn(3, '\t');
    let number = fields.next()?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let done = act(core, fields.next()?, fields.next().unwrap_or_default());
    let mut answer = String::new();
    match done {
        Ok(()) => line(&mut answer, "ok", &[number]),
        Err(why) => line(&mut answer, "no", &[number, &why]),
    }
    Some(answer)
}

fn act(core: &mut Supervisor, what: &str, rest: &str) -> Result<(), String> {
    let mut fields = rest.splitn(3, '\t');
    let mut next = || fields.next().unwrap_or_default();
    let id = next();
    let failed = |e: io::Error| match e.kind() {
        ErrorKind::InvalidInput => "Invalid value".to_string(),
        ErrorKind::NotFound => "Unknown setting".to_string(),
        _ => format!("Not saved: {e}"),
    };
    if !matches!(what, "on" | "off" | "power_on" | "set" | "press") {
        return Err("Unknown".into());
    }
    if what == "set" && id == login::ID {
        return core.set_login(next(), next());
    }
    if !core.has(id) {
        return Err("Not installed".into());
    }
    if core.follows(id) && matches!(what, "on" | "off" | "power_on") {
        return Err("No switch: on with the others".into());
    }
    match what {
        "on" | "off" => core.switch(id, what == "on"),
        "power_on" => {
            let on = match next() {
                "1" => true,
                "0" => false,
                _ => return Err("Invalid value".into()),
            };
            core.keep_at_power_on(id, on).map_err(failed)?;
        }
        "set" => core.set(id, next(), next()).map_err(failed)?,
        _ => {
            if !core.press(id, next()) {
                return Err("Off".into());
            }
        }
    }
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn check_user(stream: &UnixStream) -> io::Result<()> {
    let user = rustix::net::sockopt::socket_peercred(stream)?.uid;
    if user == rustix::process::geteuid() {
        return Ok(());
    }
    Err(io::Error::new(ErrorKind::PermissionDenied, "another user"))
}

/// In the simulator the mode of the folder has to do.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn check_user(_: &UnixStream) -> io::Result<()> {
    Ok(())
}
