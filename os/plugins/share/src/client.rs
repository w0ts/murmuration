//! What the other services ask the sharing one, over a socket that only programs with the system's rights reach. A line there, a line
//! back; behind a yes to `view` the pictures: the length of what follows (4 bytes, the lowest first), a letter, and
//! - `V`: how long the parameters in front are (2 bytes, the lowest first; 0: no key picture), and the picture;
//! - `L`: the same, and login data may be in it. Only [`Who::sees_all`] gets it;
//! - `E`: why there are no more, for the user.

use std::io::{self, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use rustix::net::SendFlags;
use tg_sys::mdc::{Buffer, Channel, Kind, Media, Memory, Receive, Service, What};

use crate::link::is_same;
use crate::reel::{BYTES_MAX, EXTRA_MAX};
use crate::rules::{Mode, Picture as Which, Wanted, Who};

pub const PICTURE: u8 = b'V';
pub const SECRET: u8 = b'L';
pub const END: u8 = b'E';
/// The answer takes less than a millisecond. No thread that has video on its way waits for it, see [`crate::kept`].
const PATIENCE: Duration = Duration::from_millis(500);
const LINE_MAX: usize = 1024;
/// The program that makes the feed (not in this source): its name among the plugins, of its folder, and of the socket in it.
pub const FEED: &str = "feed";
pub const FEED_SOCKET: &str = "feed.sock";
/// The same program's whole view while the front cameras are open.
pub const ROOM_SOCKET: &str = "room.sock";
/// Its largest picture.
pub const PICTURE_MAX: usize = 512 << 10;
const IN_USE: &str = "In use";
const TRIES: u32 = 10;
const TRIES_AGAIN: Duration = Duration::from_millis(50);
/// The sharing service begins and ends with those who need it.
pub const NOT_THERE: &str = "Starting";

/// How the other services reach it.
#[derive(Clone)]
pub struct Share(PathBuf);

/// See [`Share::serves`].
pub struct Serves(UnixStream);

impl Serves {
    /// So many bytes a second all browsers together get over the Wi-Fi. False: the sharing service is gone.
    pub fn uses(&self, bytes: usize) -> bool {
        (&self.0)
            .write_all(format!("uses {bytes}\n").as_bytes())
            .is_ok()
    }

    /// False: the sharing service is another one now.
    pub fn holds(&self) -> bool {
        let said = (&self.0).read(&mut [0; 16]);
        said.is_err_and(|e| e.kind() == ErrorKind::WouldBlock)
    }
}

/// It is there, and only did not come to answer in time: that may happen once on a busy processor.
pub fn is_late(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

/// Of one picture. It has no `Debug`: the link must not get into a log.
#[derive(Clone, PartialEq)]
pub struct Right {
    pub mode: Mode,
    /// Why there is no video now, for the user. Empty: there is.
    pub why: String,
    /// Why the front cameras are not in it, for the user. Empty: they are, or are closed.
    pub note: String,
    /// Another one with each new link: who came by an earlier one has to go.
    pub link: u32,
    /// The link's, and the whole link. Empty: there is none.
    word: String,
    pub address: String,
}

/// For the web page, which knows its browsers.
#[derive(Clone, PartialEq)]
pub struct Rights {
    pub view: Right,
    pub feed: Right,
    /// So many bytes a second its browsers may get over the Wi-Fi, all together: what the others leave.
    pub room: usize,
}

impl Rights {
    /// While the sharing service does not answer.
    pub fn none() -> Self {
        Rights {
            view: Right::none(),
            feed: Right::none(),
            room: 0,
        }
    }

    pub fn of(&self, picture: Which) -> &Right {
        match picture {
            Which::View => &self.view,
            Which::Feed => &self.feed,
        }
    }

    /// What the link with this word shows. Both are looked at, so the time it takes tells nothing.
    pub fn opens(&self, word: &[u8]) -> Option<Which> {
        let all = Which::ALL.map(|picture| (picture, self.of(picture).opens(word)));
        all.into_iter()
            .find(|(_, is)| *is)
            .map(|(picture, _)| picture)
    }
}

impl Right {
    fn none() -> Self {
        Right {
            mode: Mode::Off,
            why: NOT_THERE.into(),
            note: String::new(),
            link: 0,
            word: String::new(),
            address: String::new(),
        }
    }

    /// It is switched on, and there is one now.
    pub fn is_there(&self) -> bool {
        self.mode != Mode::Off && self.why.is_empty()
    }

    /// Where the link leads, without the goggles' name: over the cable they have no address. `None`: there is none.
    pub fn path(&self) -> Option<String> {
        let has = self.mode != Mode::Off && !self.word.is_empty();
        has.then(|| format!("{}{}{}", crate::LINKS, self.word, crate::PLAYS))
    }

    /// Whether the link has this word.
    fn opens(&self, word: &[u8]) -> bool {
        is_same(&self.word, word)
    }
}

impl Share {
    /// `own`: the folder of the plugin that asks. All of them are side by side.
    pub fn beside(own: &Path) -> Self {
        Share(own.with_file_name(crate::ID).join(crate::SOCKET))
    }

    fn call(&self, line: &str) -> io::Result<(String, UnixStream)> {
        let mut stream = UnixStream::connect(&self.0)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        stream.write_all(format!("{line}\n").as_bytes())?;
        let mut said = vec![];
        // one by one: what follows the line is not ours
        while said.last() != Some(&b'\n') {
            if said.len() == LINE_MAX {
                return Err(ErrorKind::InvalidData.into());
            }
            let mut one = [0];
            stream.read_exact(&mut one)?;
            said.push(one[0]);
        }
        said.pop();
        let said = String::from_utf8(said).map_err(io::Error::other)?;
        Ok((said, stream))
    }

    /// `Err`: why not, for the user. When it does not answer nobody may.
    fn yes(&self, line: &str) -> Result<UnixStream, String> {
        self.asked(line).unwrap_or_else(|_| Err(NOT_THERE.into()))
    }

    /// The outer `Err`: it did not answer.
    fn asked(&self, line: &str) -> io::Result<Result<UnixStream, String>> {
        let (said, stream) = self.call(line)?;
        match said.strip_prefix("no ") {
            None if said == "yes" => Ok(Ok(stream)),
            None => Err(ErrorKind::InvalidData.into()),
            Some(why) => Ok(Err(why.into())),
        }
    }

    /// `Err`: it did not answer. See [`is_late`].
    pub fn rights(&self) -> io::Result<Rights> {
        let (said, _) = self.call("rights")?;
        let parts: Vec<&str> = said.split('\t').collect();
        let right = |parts: &[&str]| match parts {
            [mode, link, word, address, why, note] => Some(Right {
                mode: Mode::of(mode),
                why: (*why).into(),
                note: (*note).into(),
                link: link.parse().unwrap_or(0),
                word: (*word).into(),
                address: (*address).into(),
            }),
            _ => None,
        };
        let rights = || {
            let (room, rest) = parts.split_first()?;
            let (view, feed) = rest.split_at_checked(6)?;
            Some(Rights {
                view: right(view)?,
                feed: right(feed)?,
                room: room.parse().ok()?,
            })
        };
        rights().ok_or(ErrorKind::InvalidData.into())
    }

    /// Whether this one may see it.
    pub fn may(&self, who: Who, wanted: Wanted) -> Result<(), String> {
        self.may_still(who, wanted)
            .unwrap_or_else(|_| Err(NOT_THERE.into()))
    }

    /// The outer `Err`: it did not answer. See [`is_late`].
    pub fn may_still(&self, who: Who, wanted: Wanted) -> io::Result<Result<(), String>> {
        let said = self.asked(&format!("may {} {}", who.name(), wanted.name()))?;
        Ok(said.map(drop))
    }

    /// The web page serves on this port, until what is returned is dropped.
    pub fn serves(&self, port: u16) -> Option<Serves> {
        let stream = self.yes(&format!("web {port}")).ok()?;
        stream.set_nonblocking(true).ok()?;
        Some(Serves(stream))
    }

    /// The pictures, for this one's viewers.
    pub fn view(&self, who: Who, picture: Which) -> View {
        View {
            share: self.clone(),
            line: format!("view {} {}", who.name(), picture.name()),
        }
    }
}

/// The feed as its own program makes it. Only the sharing service asks there.
#[derive(Clone)]
pub struct Feed {
    share: Share,
    /// While it is read.
    talk: Arc<Mutex<Option<Arc<UnixStream>>>>,
}

impl Feed {
    /// `own`: the folder of the sharing service.
    pub fn beside(own: &Path) -> Self {
        Feed {
            share: Share(own.with_file_name(FEED).join(FEED_SOCKET)),
            talk: Arc::default(),
        }
    }

    /// The whole view while the front cameras are open, by the same program.
    pub fn room(own: &Path) -> Self {
        Feed {
            share: Share(own.with_file_name(FEED).join(ROOM_SOCKET)),
            talk: Arc::default(),
        }
    }

    /// It is to be ready for viewers that come later: its encoder takes a moment, and is never opened while a drone is armed. `Err`: why
    /// there would be no pictures now, for the user.
    pub fn ahead(&self) -> Result<(), String> {
        match self.share.yes("open") {
            Err(why) if why != IN_USE => Err(why),
            _ => Ok(()),
        }
    }

    /// Never waits. One that is not heard is not repeated.
    pub fn say(&self, line: &str) {
        let talk = self.talk.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(stream) = talk.as_deref() {
            let line = format!("{line}\n");
            let _ = rustix::net::send(stream, line.as_bytes(), SendFlags::DONTWAIT);
        }
    }
}

impl Media for Feed {
    fn connect(&self, to: Arc<dyn Receive>) -> Result<Box<dyn Service>, String> {
        Ok(Box::new(Watching {
            share: self.share.clone(),
            line: "view".into(),
            most: PICTURE_MAX,
            to,
            why: Arc::default(),
            now: None,
            talk: Some(self.talk.clone()),
            ours: None,
        }))
    }
}

/// In place of DJI's service: the same pictures.
pub struct View {
    share: Share,
    line: String,
}

impl Media for View {
    fn connect(&self, to: Arc<dyn Receive>) -> Result<Box<dyn Service>, String> {
        Ok(Box::new(Watching {
            share: self.share.clone(),
            line: self.line.clone(),
            most: BYTES_MAX,
            to,
            why: Arc::default(),
            now: None,
            talk: None,
            ours: None,
        }))
    }
}

struct Watching {
    share: Share,
    /// What is asked for.
    line: String,
    /// The largest picture.
    most: usize,
    to: Arc<dyn Receive>,
    why: Arc<Mutex<Option<String>>>,
    now: Option<(UnixStream, JoinHandle<()>)>,
    /// See [`Feed::say`].
    talk: Option<Arc<Mutex<Option<Arc<UnixStream>>>>>,
    /// What this one has put there.
    ours: Option<Arc<UnixStream>>,
}

impl Watching {
    fn may_talk(&mut self, stream: UnixStream) {
        if let Some(talk) = &self.talk {
            let stream = Arc::new(stream);
            self.ours = Some(stream.clone());
            *talk.lock().unwrap_or_else(PoisonError::into_inner) = Some(stream);
        }
    }

    /// The next one may have begun already: its line stays.
    fn no_talk(&mut self) {
        if let (Some(talk), Some(ours)) = (&self.talk, self.ours.take()) {
            let mut talk = talk.lock().unwrap_or_else(PoisonError::into_inner);
            talk.take_if(|stream| Arc::ptr_eq(stream, &ours));
        }
    }

    /// The feed takes one at a time, and the one before may only be about to go.
    fn begin(&self) -> Result<UnixStream, String> {
        for _ in 0..TRIES {
            match self.share.yes(&self.line) {
                Err(why) if why == IN_USE => std::thread::sleep(TRIES_AGAIN),
                said => return said,
            }
        }
        Err(IN_USE.into())
    }

    fn end(&mut self) {
        let Some((stream, thread)) = self.now.take() else {
            return;
        };
        self.no_talk();
        // an error: the other side has ended it already
        let _ = stream.shutdown(Shutdown::Both);
        if thread.join().is_err() {
            eprintln!("the reader of the shared picture crashed");
        }
    }
}

impl Service for Watching {
    fn receive(&mut self, channel: &Channel) -> Result<(), String> {
        self.end();
        if channel.kind != Kind::Encoded {
            return Err("Not available".into());
        }
        let stream = self.begin()?;
        let fault = |e: io::Error| e.to_string();
        stream.set_read_timeout(None).map_err(fault)?;
        let mut from = stream.try_clone().map_err(fault)?;
        self.may_talk(stream.try_clone().map_err(fault)?);
        let (to, why, most) = (self.to.clone(), self.why.clone(), self.most);
        let read = move || {
            let said = loop {
                match next(&mut from, most) {
                    Ok(Next::Picture(picture)) => to.came(&picture),
                    Ok(Next::End(why)) => break why,
                    Err(_) => break NOT_THERE.into(),
                }
            };
            *why.lock().unwrap_or_else(PoisonError::into_inner) = Some(said);
            to.died();
        };
        let thread = std::thread::Builder::new().spawn(read).map_err(fault)?;
        self.now = Some((stream, thread));
        Ok(())
    }

    fn why(&self) -> Option<String> {
        self.why
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.end();
    }
}

enum Next {
    Picture(Picture),
    End(String),
}

fn next(from: &mut impl Read, most: usize) -> io::Result<Next> {
    let mut head = [0; 5];
    from.read_exact(&mut head)?;
    let [a, b, c, d, letter] = head;
    let long = u32::from_le_bytes([a, b, c, d]) as usize;
    let most = most + EXTRA_MAX as usize + 3;
    if !(1..=most).contains(&long) {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; long - 1];
    from.read_exact(&mut body)?;
    match letter {
        PICTURE | SECRET if body.len() > 2 => {
            let extra = usize::from(u16::from_le_bytes([body[0], body[1]]));
            if 2 + extra >= body.len() {
                return Err(ErrorKind::InvalidData.into());
            }
            Ok(Next::Picture(Picture {
                body,
                extra,
                is_secret: letter == SECRET,
            }))
        }
        END => Ok(Next::End(String::from_utf8_lossy(&body).into_owned())),
        _ => Err(ErrorKind::InvalidData.into()),
    }
}

/// As DJI's service gives it: the parameters lie behind the picture.
struct Picture {
    body: Vec<u8>,
    extra: usize,
    is_secret: bool,
}

impl Picture {
    fn parts(&self) -> (&[u8], &[u8]) {
        let (extra, data) = self.body[2..].split_at(self.extra);
        (data, extra)
    }
}

impl Buffer for Picture {
    fn what(&self) -> What {
        let (data, extra) = self.parts();
        What::Encoded {
            len: data.len() as u32,
            extra_at: data.len() as u32,
            extra_len: extra.len() as u32,
        }
    }
    fn open(&self, read: &mut dyn FnMut(&dyn Memory)) -> bool {
        read(self);
        true
    }
    fn is_secret(&self) -> bool {
        self.is_secret
    }
}

impl Memory for Picture {
    fn read(&self, at: usize, into: &mut [u8]) -> bool {
        let (data, extra) = self.parts();
        let from = match at.checked_sub(data.len()) {
            Some(at) => extra.get(at..at + into.len()),
            None => data.get(at..at + into.len()),
        };
        from.map(|from| into.copy_from_slice(from)).is_some()
    }
}
