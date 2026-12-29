//! The goggles' screen by way of PC Display's program ([`Bridge`]). One is started for each picture size, as it cannot change that. Its messages are protocol buffers with
//! the length in front (`eyepiece-rpc.proto`, version 4).

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::ExitStatus;
use std::thread;
use std::time::{Duration, Instant};

use rustix::net::{recv, RecvFlags};
use tg_screen::{Bridge, Program};

use crate::display::{Display, Over, Picture, Size, PANEL};

/// The numbers of its fields and values.
mod wire {
    pub const ID: u32 = 1;
    pub const VIDEO: u32 = 50;
    pub const PING: u32 = 51;
    pub const CONTROL: u32 = 52;
    pub const FRAME: u32 = 58;
    pub const CONFIGURE: u32 = 65;
    pub const CONFIGURE_ACK: u32 = 66;
    pub const QUIT: u64 = 2;
    pub const OPAQUE: u64 = 2;
}

/// Its longest message.
const MESSAGE_MAX: usize = 4 << 20;
const STARTS_IN: Duration = Duration::from_secs(8);
const WRITES_IN: Duration = Duration::from_secs(1);
/// The word that it shall end: when it does not even take that, a signal follows.
const LAST_WORD: Duration = Duration::from_millis(100);
/// Pictures that it has not shown yet. It queues 16; with more it waits for a key picture, and a phone may never send one.
const AHEAD_MAX: usize = 8;
/// Not every picture is reported: then it goes on without.
const CATCHES_UP_IN: Duration = Duration::from_millis(100);
const LOOK: Duration = Duration::from_millis(20);

struct Shown {
    child: Program,
    stream: UnixStream,
    begun: Instant,
    /// What came from it, up to the end of a message.
    inbox: Vec<u8>,
    /// The times of the pictures on their way.
    ahead: VecDeque<u64>,
}

impl Display for Bridge {
    fn open(&self, size: Size, over: &dyn Fn() -> bool) -> Result<Box<dyn Picture>, Over> {
        // 1: ends with us. b: Back ends it. H: no head tracking
        let mut child = self
            .start("Mac", &["-1", "-b", "-H"])
            .map_err(Over::Broken)?;
        let stream = connect(&mut child, &self.folder(), over)?;
        let mut shown = Shown {
            child,
            stream,
            begun: Instant::now(),
            inbox: vec![],
            ahead: VecDeque::new(),
        };
        shown.configure(size, over)?;
        Ok(Box::new(shown))
    }

    fn hurry(&self) {
        Bridge::hurry(self);
    }
}

fn gone() -> Over {
    Over::Broken("Display stopped".into())
}

fn failed(e: &io::Error) -> Over {
    Over::Broken(format!("Display not responding: {e}"))
}

fn unwanted() -> Over {
    Over::Broken("Disconnected before start".into())
}

fn connect(
    child: &mut Program,
    folder: &Path,
    over: &dyn Fn() -> bool,
) -> Result<UnixStream, Over> {
    let end = Instant::now() + STARTS_IN;
    while !child.is_ready() {
        if let Some(status) = child.look() {
            return Err(why_ended(status));
        }
        if over() {
            return Err(unwanted());
        }
        if Instant::now() > end {
            return Err(Over::Broken("Display error".into()));
        }
        thread::sleep(LOOK);
    }
    let stream = UnixStream::connect(folder.join("stream.sock")).map_err(|e| failed(&e))?;
    stream
        .set_write_timeout(Some(WRITES_IN))
        .and_then(|()| stream.set_read_timeout(Some(LOOK)))
        .map_err(|e| failed(&e))?;
    Ok(stream)
}

fn why_ended(status: ExitStatus) -> Over {
    if status.success() {
        Over::User
    } else {
        gone()
    }
}

impl Shown {
    fn configure(&mut self, size: Size, over: &dyn Fn() -> bool) -> Result<(), Over> {
        self.send(&configure(size)).map_err(|e| failed(&e))?;
        let end = Instant::now() + STARTS_IN;
        loop {
            let mut head = [0; 4];
            self.fill(&mut head, end, over)?;
            let long = u32::from_be_bytes(head) as usize;
            if long > MESSAGE_MAX {
                return Err(gone());
            }
            let mut message = vec![0; long];
            self.fill(&mut message, end, over)?;
            // what it says about itself comes first
            let Some(answer) = Fields(&message).find(|(number, _)| *number == wire::CONFIGURE_ACK)
            else {
                continue;
            };
            let Field::Bytes(inner) = answer.1 else {
                return Err(gone());
            };
            // a status of 0 is left out
            return match Fields(inner).next() {
                None | Some((_, Field::Number(0))) => Ok(()),
                Some((_, Field::Number(n))) => Err(Over::Broken(format!(
                    "{} x {} not supported (code {n})",
                    size.width, size.height
                ))),
                Some(_) => Err(gone()),
            };
        }
    }

    fn fill(&mut self, all: &mut [u8], end: Instant, over: &dyn Fn() -> bool) -> Result<(), Over> {
        let mut got = 0;
        while got < all.len() {
            match self.stream.read(&mut all[got..]) {
                Ok(0) => return Err(self.ended()),
                Ok(more) => got += more,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    if over() {
                        return Err(unwanted());
                    }
                    if Instant::now() > end {
                        return Err(failed(&e));
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(self.lost(&e)),
            }
        }
        Ok(())
    }

    fn send(&mut self, message: &[u8]) -> io::Result<()> {
        self.stream
            .write_all(&(message.len() as u32).to_be_bytes())?;
        self.stream.write_all(message)
    }

    /// Takes what it reports, without waiting.
    fn listen(&mut self) -> Result<(), Over> {
        let mut buffer = [0; 4096];
        loop {
            match recv(&self.stream, &mut buffer, RecvFlags::DONTWAIT) {
                Ok((0, _)) => return Err(self.ended()),
                Ok((got, _)) => self.inbox.extend_from_slice(&buffer[..got]),
                Err(rustix::io::Errno::AGAIN) => return Ok(()),
                Err(e) => return Err(self.lost(&e.into())),
            }
            while let Some((shown, used)) = report(&self.inbox) {
                self.inbox.drain(..used);
                if let Some(time) = shown {
                    self.ahead.retain(|t| *t > time);
                }
            }
            if self.inbox.len() > MESSAGE_MAX {
                return Err(gone());
            }
        }
    }

    /// Until it is nearly up to date. Meanwhile the phone waits too.
    fn keep_close(&mut self) -> Result<(), Over> {
        let end = Instant::now() + CATCHES_UP_IN;
        self.listen()?;
        while self.ahead.len() >= AHEAD_MAX {
            if Instant::now() > end {
                self.ahead.clear();
            }
            thread::sleep(Duration::from_millis(2));
            self.listen()?;
        }
        Ok(())
    }

    fn lost(&mut self, e: &io::Error) -> Over {
        match e.kind() {
            io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::UnexpectedEof => self.ended(),
            _ => failed(e),
        }
    }

    /// It closed the connection. Whether by Back tells its end.
    fn ended(&mut self) -> Over {
        self.child.asked = true;
        match self.child.wait() {
            Some(status) => why_ended(status),
            None => gone(),
        }
    }
}

impl Picture for Shown {
    fn show(&mut self, picture: &[u8], key: bool) -> Result<(), Over> {
        self.keep_close()?;
        let time = self.begun.elapsed().as_micros() as u64;
        self.ahead.push_back(time);
        self.send(&video(time, key, picture))
            .map_err(|e| self.lost(&e))
    }

    /// Without a word for 5 s it would think that we hang.
    fn still(&mut self) -> Result<(), Over> {
        self.listen()?;
        let time = self.begun.elapsed().as_micros() as u64;
        let ping = message(wire::PING, &number(1, time));
        self.send(&ping).map_err(|e| self.lost(&e))
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        let quit = message(wire::CONTROL, &number(1, wire::QUIT));
        let sent = self.stream.set_write_timeout(Some(LAST_WORD));
        // when it cannot hear that, a signal follows at once; its end comes when `child` is dropped
        self.child.asked = sent.and_then(|()| self.send(&quit)).is_ok();
    }
}

/// The first message and its length, and the time of the picture that it says is shown.
fn report(inbox: &[u8]) -> Option<(Option<u64>, usize)> {
    let head: [u8; 4] = inbox.get(..4)?.try_into().ok()?;
    let end = 4 + u32::from_be_bytes(head) as usize;
    let message = inbox.get(4..end)?;
    let shown = Fields(message).find_map(|field| match field {
        (wire::FRAME, Field::Bytes(inner)) => Some(match Fields(inner).next() {
            Some((1, Field::Number(time))) => time,
            _ => 0,
        }),
        _ => None,
    });
    Some((shown, end))
}

/// The whole panel, or a window in its middle for every other size.
fn configure(size: Size) -> Vec<u8> {
    let mut inner = vec![];
    if size != PANEL {
        let pane = [
            number(1, (PANEL.width.saturating_sub(size.width) / 2).into()),
            number(2, (PANEL.height.saturating_sub(size.height) / 2).into()),
            number(3, size.width.into()),
            number(4, size.height.into()),
            number(5, wire::OPAQUE),
        ];
        inner = bytes(3, &pane.concat());
    }
    message(wire::CONFIGURE, &inner)
}

fn video(time: u64, key: bool, picture: &[u8]) -> Vec<u8> {
    let head = [number(1, time), number(3, key.into())].concat();
    message(wire::VIDEO, &[head, bytes(4, picture)].concat())
}

/// Every message has a number; the answer to it is not looked at.
fn message(kind: u32, inner: &[u8]) -> Vec<u8> {
    [bytes(wire::ID, b"1"), bytes(kind, inner)].concat()
}

fn varint(mut n: u64) -> Vec<u8> {
    let mut out = vec![];
    while n > 127 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
    out
}

/// Zero is left out, as everywhere in this format.
fn number(field: u32, n: u64) -> Vec<u8> {
    if n == 0 {
        return vec![];
    }
    [varint(u64::from(field) << 3), varint(n)].concat()
}

fn bytes(field: u32, inner: &[u8]) -> Vec<u8> {
    let head = [
        varint(u64::from(field) << 3 | 2),
        varint(inner.len() as u64),
    ];
    [&head.concat(), inner].concat()
}

enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// Ends at the first one that is broken or of another kind.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn varint(&mut self) -> Option<u64> {
        let mut n = 0;
        for shift in (0..64).step_by(7) {
            let (first, rest) = self.0.split_first()?;
            self.0 = rest;
            n |= u64::from(first & 127) << shift;
            if *first < 128 {
                return Some(n);
            }
        }
        None
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = (u32, Field<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        let head = self.varint()?;
        let field = u32::try_from(head >> 3).ok()?;
        match head & 7 {
            0 => Some((field, Field::Number(self.varint()?))),
            2 => {
                let long = usize::try_from(self.varint()?).ok()?;
                let inner = self.0.get(..long)?;
                self.0 = &self.0[long..];
                Some((field, Field::Bytes(inner)))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "bridge_tests.rs"]
mod tests;
