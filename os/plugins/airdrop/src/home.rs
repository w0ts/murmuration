//! Settings and Logs: what our page asks is handed to Home, the goggles' home screen, and its answer to the page. Home knows the
//! rows, and what a press on each may do from a browser (`rust/home/src/web.rs`). Here is decided who asks, and whether now.
//!
//! Our page sends a line with the password, empty without, and then what Home is asked. In place of the password Home gets how far
//! it may go: what [`Who`] asks. It answers with JSON. A guest gets `read` with a drone about, and `beside` a receiver: Home knows what
//! needs the password then. Who has logged in, is on the cable, or gave the right password with it, is refused nothing for either;
//! `beside` only tells Home then that the recordings' files are not read now.

use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;

use crate::may::May;

/// Home listens here, below `/` of the goggles.
const HOME: &str = "data/tinkerglass/run/home/web.sock";
const ANSWER_MAX: usize = 512 * 1024;
/// Before what a guest of a trusted network asks. Ours alone: Home draws the answer for him, also after a change with the password.
pub const GUEST: &[u8] = b"guest\n";
/// The page says it behind a password that it has kept from a change before. It only takes rights away: not everything may be done with it.
const KEPT: &[u8] = b"kept\n";

/// A new one for each start: only a page of ours has it.
pub fn token() -> io::Result<String> {
    let mut bytes = [0; 16];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn is_token(ours: &str, sent: &[u8]) -> bool {
    ours.as_bytes() == sent
}

/// What our page sends.
pub struct Sent<'t> {
    /// Empty: none.
    pub password: &'t [u8],
    pub is_kept: bool,
    /// What Home is asked.
    pub asks: &'t [u8],
}

pub fn parts(body: &[u8]) -> Option<Sent<'_>> {
    let end = body.iter().position(|b| *b == b'\n')?;
    let (password, rest) = (&body[..end], &body[end + 1..]);
    let kept = rest.strip_prefix(KEPT);
    Some(Sent {
        password,
        is_kept: kept.is_some(),
        asks: kept.unwrap_or(rest),
    })
}

/// Who asks, as sure as we are of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// A guest of a trusted network.
    Guest,
    /// Has logged in, or is on the cable.
    Known,
    /// Gave the right password with this request, which the page had kept.
    Kept,
    /// Typed the right password for this request.
    Proven,
}

/// Before a drone's photo.
pub const PHOTO: &[u8] = b"photo\n";

/// One that waits for its answer.
pub struct Question {
    pub line: UnixStream,
    /// What Home has not taken yet: a photo is more than there is room for at once.
    rest: Vec<u8>,
    got: Vec<u8>,
    /// Why nothing can be changed now.
    why: String,
}

impl Question {
    /// The buttons count with a receiver, too: of a guest Home knows whether its drone is disarmed.
    pub fn keys(root: &Path, may: &May, who: Who, asks: &[u8]) -> io::Result<Self> {
        let may = match may {
            _ if who != Who::Guest => &May::Yes,
            May::Slowly => &May::Yes,
            other => other,
        };
        Self::ask(root, may, who, asks)
    }

    pub fn ask(root: &Path, may: &May, who: Who, asks: &[u8]) -> io::Result<Self> {
        let why = match may {
            May::Yes | May::NoCard => String::new(),
            May::Slowly => "Receiver on".into(),
            May::Not(why) => why.clone(),
        };
        let word = match (why.is_empty(), who) {
            (false, Who::Guest) if *may != May::Slowly => "read\n",
            (false, Who::Guest) => "beside\n",
            (false, Who::Known) => "beside sure\n",
            (false, Who::Kept) => "beside kept\n",
            (false, Who::Proven) => "beside proven\n",
            (true, Who::Guest) => "change\n",
            (true, Who::Known) => "sure\n",
            (true, Who::Kept) => "kept\n",
            (true, Who::Proven) => "proven\n",
        };
        let line = UnixStream::connect(root.join(HOME))?;
        line.set_nonblocking(true)?;
        let mut question = Question {
            line,
            rest: [word.as_bytes(), asks].concat(),
            got: vec![],
            why,
        };
        question.send()?;
        Ok(question)
    }

    /// Whether Home has not got all of it yet.
    pub fn is_sending(&self) -> bool {
        !self.rest.is_empty()
    }

    fn send(&mut self) -> io::Result<()> {
        while self.is_sending() {
            match self.line.write(&self.rest) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => drop(self.rest.drain(..n)),
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        self.line.shutdown(Shutdown::Write)
    }

    /// `None`: there is more to come.
    pub fn hear(&mut self) -> io::Result<Option<Vec<u8>>> {
        if self.is_sending() {
            self.send()?;
            return Ok(None);
        }
        let mut bytes = [0; 16 * 1024];
        loop {
            match self.line.read(&mut bytes) {
                Ok(0) => break,
                Ok(n) => self.got.extend_from_slice(&bytes[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(None),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
            if self.got.len() > ANSWER_MAX {
                return Err(ErrorKind::InvalidData.into());
            }
        }
        if self.got.is_empty() {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        // the reasons are ours, without a letter that JSON would read in another way. With a receiver or a drone about Home says of each
        // row what it needs then, to everybody
        let beside = if self.why.is_empty() {
            ""
        } else {
            "\"beside\":true,"
        };
        let why = format!("{{\"why\":\"{}\",{beside}\"home\":", self.why);
        Ok(Some([why.as_bytes(), &self.got, b"}"].concat()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    /// What Home would be told.
    fn told(may: May, who: Who) -> String {
        let root = Folder::new("q");
        let folder = root.path("data/tinkerglass/run/home");
        std::fs::create_dir_all(&folder).unwrap();
        let door = std::os::unix::net::UnixListener::bind(folder.join("web.sock")).unwrap();
        let question = Question::ask(&root.path(""), &may, who, b"page\nx\n0").unwrap();
        let mut asked = String::new();
        door.accept().unwrap().0.read_to_string(&mut asked).unwrap();
        drop(question);
        asked.lines().next().unwrap().into()
    }

    #[test]
    fn a_guest_changes_only_with_nothing_about() {
        assert_eq!(told(May::Yes, Who::Guest), "change");
        assert_eq!(told(May::Yes, Who::Known), "sure");
        assert_eq!(told(May::Yes, Who::Kept), "kept");
        assert_eq!(told(May::Yes, Who::Proven), "proven");
        let armed = || May::Not("Drone armed".into());
        assert_eq!(
            [Who::Guest, Who::Known, Who::Kept, Who::Proven].map(|who| told(armed(), who)),
            ["read", "beside sure", "beside kept", "beside proven"]
        );
        // Home says what that is
        assert_eq!(told(May::Slowly, Who::Guest), "beside");
        assert_eq!(told(May::Slowly, Who::Known), "beside sure");
        assert_eq!(told(May::Slowly, Who::Kept), "beside kept");
        assert_eq!(told(May::Slowly, Who::Proven), "beside proven");
    }

    #[test]
    fn a_page_has_its_own_word() {
        let (a, b) = (token().unwrap(), token().unwrap());
        assert!(a != b && a.len() == 32 && is_token(&a, a.as_bytes()) && !is_token(&a, b""));
    }
}
