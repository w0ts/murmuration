//! Settings and Logs: what our page asks is handed to Home, the goggles' home screen, and its answer to the page. Home knows the
//! rows, and what a press on each may do from a browser (`rust/home/src/web.rs`). Here is decided who asks, and whether now.
//!
//! Our page sends a line with the password, empty without, and then what Home is asked. Home gets `read`, `change` or `sure` in
//! place of the password, and answers with JSON.

use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;

use crate::may::May;

/// Home listens here, below `/` of the goggles.
const HOME: &str = "data/tinkerglass/run/home/web.sock";
const ANSWER_MAX: usize = 512 * 1024;

/// A new one for each start: only a page of ours has it.
pub fn token() -> io::Result<String> {
    let mut bytes = [0; 16];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn is_token(ours: &str, sent: &[u8]) -> bool {
    ours.as_bytes() == sent
}

/// The password, and what Home is asked.
pub fn parts(body: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = body.iter().position(|b| *b == b'\n')?;
    Some((&body[..end], &body[end + 1..]))
}

/// One that waits for its answer.
pub struct Question {
    pub line: UnixStream,
    got: Vec<u8>,
    /// Why nothing can be changed now.
    why: String,
}

impl Question {
    /// The buttons count with a receiver, too: Home knows whether its drone is disarmed.
    pub fn keys(root: &Path, may: &May, asks: &[u8]) -> io::Result<Self> {
        let may = match may {
            May::Slowly => &May::Yes,
            other => other,
        };
        Self::ask(root, may, false, asks)
    }

    pub fn ask(root: &Path, may: &May, sure: bool, asks: &[u8]) -> io::Result<Self> {
        let why = match may {
            May::Yes | May::NoCard => String::new(),
            May::Slowly => "Receiver on".into(),
            May::Not(why) => why.clone(),
        };
        let word = match (why.is_empty(), sure) {
            (false, _) => "read\n",
            (true, false) => "change\n",
            (true, true) => "sure\n",
        };
        let mut line = UnixStream::connect(root.join(HOME))?;
        line.set_nonblocking(true)?;
        // it is short: there is room for all of it at once
        line.write_all(&[word.as_bytes(), asks].concat())?;
        line.shutdown(Shutdown::Write)?;
        Ok(Question {
            line,
            got: vec![],
            why,
        })
    }

    /// `None`: there is more to come.
    pub fn hear(&mut self) -> io::Result<Option<Vec<u8>>> {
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
        // the reasons are ours, without a letter that JSON would read in another way
        let why = format!("{{\"why\":\"{}\",\"home\":", self.why);
        Ok(Some([why.as_bytes(), &self.got, b"}"].concat()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    /// What Home would be told.
    fn told(may: May, sure: bool) -> String {
        let root = Folder::new("q");
        let folder = root.path("data/tinkerglass/run/home");
        std::fs::create_dir_all(&folder).unwrap();
        let door = std::os::unix::net::UnixListener::bind(folder.join("web.sock")).unwrap();
        let question = Question::ask(&root.path(""), &may, sure, b"page\nx\n0").unwrap();
        let mut asked = String::new();
        door.accept().unwrap().0.read_to_string(&mut asked).unwrap();
        drop(question);
        asked.lines().next().unwrap().into()
    }

    #[test]
    fn changes_only_with_nothing_about() {
        assert_eq!(told(May::Yes, false), "change");
        assert_eq!(told(May::Yes, true), "sure");
        for may in [May::Slowly, May::Not("Drone armed".into())] {
            assert_eq!(told(may, true), "read");
        }
    }

    #[test]
    fn a_page_has_its_own_word() {
        let (a, b) = (token().unwrap(), token().unwrap());
        assert!(a != b && a.len() == 32 && is_token(&a, a.as_bytes()) && !is_token(&a, b""));
    }
}
