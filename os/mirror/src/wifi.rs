//! Over the Wi-Fi, to the goggles' own receiver for screens (`plugins/airplay`): encrypted, and only for those that typed the
//! goggles' code once.

use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use plugin_airplay::tv::sender::{
    Cast, Event, Fail, Finder, Job, Keyring, To, Trace, Tv, AIRPLAY, GOGGLES, GROUP,
};
use plugin_airplay::tv::{is_ours, Near, Own};
use tg_sys::mdc::{Buffer, Channel, Media, Memory, Receive, Service, What};

use crate::capture::{Capture, Picture, Wish, NO_SCREEN};
use crate::tell::{Tell, Way};
use crate::Done;

const FOUND_IN: Duration = Duration::from_secs(40);
/// For more goggles than one, when no name was given.
const OTHERS_IN: Duration = Duration::from_secs(1);
const TURN: Duration = Duration::from_millis(100);
/// Goggles that just came into the Wi-Fi are found before they take a connection. Each time takes a few seconds.
const TRIES: usize = 4;

/// More goggles than one, by name.
#[derive(Debug)]
pub struct Several(pub Vec<String>);

impl std::fmt::Display for Several {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.join(", "))
    }
}

impl std::error::Error for Several {}
/// Nothing is sent there. It only tells which of this Mac's addresses is the one to the network.
const SOMEWHERE: (Ipv4Addr, u16) = (Ipv4Addr::new(192, 0, 2, 1), 9);

pub fn show(
    name: Option<&str>,
    to: Option<SocketAddrV4>,
    whom: To,
    wish: Wish,
    kept: &Path,
    tell: &Tell,
) -> Done {
    let ring = Arc::new(Keyring::open(kept)?);
    for tries_left in (0..TRIES).rev() {
        let tv = match to {
            Some(address) => Tv::goggles(address),
            None => find(name, kept, &ring, whom, tell)?,
        };
        match play(tv, &ring, whom, wish.clone(), kept, tell)? {
            Some(Fail::NotReached) if tries_left > 0 => {}
            Some(why) => return Err(why_over(&why).into()),
            None => break,
        }
    }
    tell.ended();
    Ok(())
}

/// `Some`: why it was over.
fn play(
    tv: Tv,
    ring: &Arc<Keyring>,
    whom: To,
    wish: Wish,
    kept: &Path,
    tell: &Tell,
) -> Result<Option<Fail>, Box<dyn std::error::Error>> {
    let (called, pictures) = (tv.name.clone(), Arc::new(AtomicUsize::new(0)));
    let (events_to, events) = mpsc::channel();
    let cast = Cast::start(Job {
        tv,
        name: "Mac".into(),
        ring: ring.clone(),
        media: Arc::new(Screen(wish, pictures.clone())),
        to: whom,
        tell: events_to,
        trace: Trace::new(kept),
    })?;
    let mut since = None;
    loop {
        match events.recv_timeout(tell.every()) {
            Ok(Event::Code(true)) => cast.code(&tell.code(&called)?),
            Ok(Event::Showing(_)) => {
                tell.shows(Way::Wifi);
                pictures.store(0, Ordering::Relaxed);
                since = Some(Instant::now());
            }
            Ok(Event::Over(Some(Fail::Closed) | None)) | Err(RecvTimeoutError::Disconnected) => {
                return Ok(None)
            }
            Ok(Event::Over(why)) => return Ok(why),
            Ok(Event::Log(_) | Event::Code(false)) => {}
            Err(RecvTimeoutError::Timeout) => {
                if let Some(since) = since.as_mut().filter(|_| tell.numbers) {
                    let time = std::mem::replace(since, Instant::now()).elapsed();
                    tell.rate(pictures.swap(0, Ordering::Relaxed), time, "");
                }
            }
        }
    }
}

/// The reasons are written for goggles that show their picture on a TV. Here it is the other way round.
fn why_over(why: &Fail) -> String {
    let text = match why {
        Fail::NotReached | Fail::Silent => "Goggles not responding. Check Wi-Fi",
        Fail::NoReceiver => "\"Screen mirroring from Mac\" off, or goggles in use",
        Fail::Nonsense => "Version mismatch. App or goggles update required",
        Fail::Refused(_) => "Not available: drone connected or receiver active",
        Fail::Stranger => {
            "Unknown goggles. Nothing sent. After a goggles reset: Forget Paired Goggles"
        }
        Fail::Wrong => "Wrong code. New code: restart screen mirroring",
        Fail::Wait => "Too many wrong codes. Next attempt in 1 minute",
        Fail::NotPaired | Fail::Forgotten | Fail::Changed => "Pairing failed",
        Fail::NoPicture | Fail::Dji(_) => NO_SCREEN,
        other => return other.to_string(),
    };
    text.into()
}

pub fn forget(kept: &Path) -> Done {
    Keyring::open(kept)?.forget_all()?;
    println!("All pairings removed");
    Ok(())
}

fn own_address() -> io::Result<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.connect(SOMEWHERE)?;
    match socket.local_addr()?.ip() {
        std::net::IpAddr::V4(address) => Ok(address),
        std::net::IpAddr::V6(_) => Err(io::ErrorKind::AddrNotAvailable.into()),
    }
}

/// Asks every address of this Mac's network too: what goes to all does not always arrive.
fn find(
    name: Option<&str>,
    kept: &Path,
    ring: &Keyring,
    whom: To,
    tell: &Tell,
) -> Result<Tv, Box<dyn std::error::Error>> {
    let address = own_address().map_err(|_| "No network connection")?;
    let own = Own {
        kept: kept.into(),
        has: Arc::new(is_ours),
        near: Near {
            known: Arc::new(Vec::new),
            is_watched: Arc::new(|| true),
            shown: kept.join("shown"),
        },
    };
    tell.looks();
    let finder = Finder::start(GOGGLES, address, GROUP, own.clone())?;
    // with a version before 28 December 2026
    let older = Finder::start(AIRPLAY, address, GROUP, own)?;
    let (begun, mut first) = (Instant::now(), None);
    while begun.elapsed() < FOUND_IN {
        thread::sleep(TURN);
        let mut all = finder.tvs();
        if all.is_empty() {
            all = older.tvs();
            all.retain(Tv::is_goggles);
        }
        if all.is_empty() {
            continue;
        }
        if whom == To::TheKnown {
            all = known_first(all, |tv| ring.has_called(&[&tv.id, &tv.name]));
        }
        let since = *first.get_or_insert_with(Instant::now);
        if let Some(tv) = choose(&all, name, since.elapsed() > OTHERS_IN)? {
            return Ok(tv);
        }
    }
    Err("Goggles not found. Required: same Wi-Fi, \"Screen mirroring from Mac\" on".into())
}

/// Those with the name of known ones, if there are any. The name proves nothing: that is up to the key.
fn known_first(all: Vec<Tv>, is_known: impl Fn(&Tv) -> bool) -> Vec<Tv> {
    let known: Vec<_> = all.iter().filter(|tv| is_known(tv)).cloned().collect();
    match known.is_empty() {
        true => all,
        false => known,
    }
}

/// `all_in`: no others are to be expected.
fn choose(all: &[Tv], name: Option<&str>, all_in: bool) -> Result<Option<Tv>, Several> {
    if let Some(name) = name {
        return Ok(all
            .iter()
            .find(|tv| tv.name.eq_ignore_ascii_case(name))
            .cloned());
    }
    match all {
        [one] if all_in => Ok(Some(one.clone())),
        [_, _, ..] => Err(Several(all.iter().map(|tv| tv.name.clone()).collect())),
        _ => Ok(None),
    }
}

/// This Mac's screen, in place of the goggles' picture.
struct Screen(Wish, Arc<AtomicUsize>);

struct Running {
    over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Media for Screen {
    fn connect(&self, to: Arc<dyn Receive>) -> Result<Box<dyn Service>, String> {
        let mut capture = Capture::start(&self.0).map_err(|e| e.to_string())?;
        let over = Arc::new(AtomicBool::new(false));
        let (until, pictures) = (over.clone(), self.1.clone());
        let thread = thread::spawn(move || {
            while !until.load(Ordering::Relaxed) {
                match capture.next() {
                    Ok(Some(picture)) => {
                        to.came(&Frame::of(picture));
                        pictures.fetch_add(1, Ordering::Relaxed);
                    }
                    Ok(None) => return to.died(),
                    Err(e) => {
                        eprintln!("Video stream error: {e}");
                        return to.died();
                    }
                }
            }
        });
        Ok(Box::new(Running {
            over,
            thread: Some(thread),
        }))
    }
}

impl Service for Running {
    fn receive(&mut self, _: &Channel) -> Result<(), String> {
        Ok(())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            // a picture comes at least every 0.2 s, then it looks
            let _ = thread.join();
        }
    }
}

/// As DJI's video lies in the memory: the picture, then its parameters.
struct Frame {
    memory: Vec<u8>,
    len: usize,
}

impl Frame {
    fn of(picture: Picture) -> Self {
        Frame {
            len: picture.data.len(),
            memory: [picture.data, picture.parameters].concat(),
        }
    }
}

impl Buffer for Frame {
    fn what(&self) -> What {
        let len = self.len as u32;
        What::Encoded {
            len,
            extra_at: len,
            extra_len: self.memory.len() as u32 - len,
        }
    }

    fn open(&self, read: &mut dyn FnMut(&dyn Memory)) -> bool {
        read(self);
        true
    }
}

impl Memory for Frame {
    fn read(&self, at: usize, into: &mut [u8]) -> bool {
        let part = self.memory.get(at..at + into.len());
        part.map(|part| into.copy_from_slice(part)).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tv(name: &str) -> Tv {
        Tv {
            name: name.into(),
            ..Tv::goggles("192.168.1.7:7000".parse().unwrap())
        }
    }

    #[test]
    fn the_only_ones_or_the_ones_with_the_name() {
        let both = [tv("Attic"), tv("Barn")];
        let name = |tv: Option<Tv>| tv.map(|tv| tv.name);
        assert_eq!(
            name(choose(&both, Some("barn"), false).unwrap()).unwrap(),
            "Barn"
        );
        assert_eq!(name(choose(&both, Some("Den"), true).unwrap()), None);
        let several = choose(&both, None, true).unwrap_err();
        assert_eq!(several.0, ["Attic", "Barn"]);
        assert_eq!(name(choose(&both[..1], None, false).unwrap()), None);
        assert_eq!(
            name(choose(&both[..1], None, true).unwrap()).unwrap(),
            "Attic"
        );
    }

    #[test]
    fn known_ones_come_before_others_with_goggles() {
        let both = || vec![tv("Attic"), tv("Barn")];
        assert_eq!(known_first(both(), |tv| tv.name == "Barn"), [tv("Barn")]);
        assert_eq!(known_first(both(), |_| false).len(), 2);
    }

    #[test]
    fn a_mac_or_a_tv_is_not_goggles() {
        assert!(tv("Attic").is_goggles());
        let apple = Tv {
            features: 0x3c17_7fde_4a7f_dfd5,
            ..tv("Den")
        };
        assert!(!apple.is_goggles());
    }

    #[test]
    fn a_picture_lies_as_the_sender_reads_it() {
        let frame = Frame::of(Picture {
            data: b"pic".to_vec(),
            parameters: b"SP".to_vec(),
            age: Duration::ZERO,
        });
        let What::Encoded {
            len,
            extra_at,
            extra_len,
        } = frame.what()
        else {
            panic!("not encoded");
        };
        assert_eq!((len, extra_at, extra_len), (3, 3, 2));
        let mut two = [0; 2];
        assert!(frame.read(3, &mut two) && &two == b"SP" && !frame.read(4, &mut two));
    }
}
