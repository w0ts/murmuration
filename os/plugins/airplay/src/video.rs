//! The picture's connection: packets with a head of 128 bytes. The parameters come open, the pictures encrypted with a key from
//! the pairing.

use std::io::{self, Read};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustix::event::{poll, PollFd, PollFlags, Timespec};

use crate::display::{Display, Over, Picture, Size, PANEL};
use crate::h264::{self, Sizes};
use crate::line::Sealer;
use crate::pairing::derive;
use crate::stop::Stop;
use crate::trace::{Meter, Trace};

const HEAD: usize = 128;
/// The decoder takes 1 MB for one picture together with its parameters.
const PICTURE_MAX: usize = (1 << 20) - (4 << 10);
const COMES_IN: Duration = Duration::from_secs(15);
/// The phone says something every second, also when nothing moves.
const SILENCE_MAX: Duration = Duration::from_secs(20);
const LOOK: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 200_000_000,
};

/// Pictures are encoded in squares of this size.
const BLOCK: u32 = 16;

const PICTURE: u8 = 0;
const PARAMETERS: u8 = 1;
/// In a parameters' head: which codec.
const HEVC: u8 = 0x1e;

const UNREADABLE: &str = "Encrypted video not supported";

/// `shared`: from the pairing. `id`: the phone's number for this stream.
pub fn key(shared: &[u8], id: u64) -> [u8; 32] {
    let salt = format!("DataStream-Salt{id}");
    derive(shared, salt.as_bytes(), b"DataStream-Output-Encryption-Key")
}

pub struct Stream {
    opener: Sealer,
    display: Arc<dyn Display>,
    /// In front of the next key picture.
    parameters: Vec<u8>,
    sizes: Option<Sizes>,
    shown: Option<Box<dyn Picture>>,
    tell: Box<dyn Fn(Size) + Send>,
    /// Nobody wants the picture any more.
    over: Box<dyn Fn() -> bool + Send>,
    trace: Trace,
    meter: Meter,
    begun: Instant,
}

fn broken<T>(why: &str) -> Result<T, Over> {
    Err(Over::Broken(why.into()))
}

impl Stream {
    pub fn new(
        key: &[u8; 32],
        display: Arc<dyn Display>,
        trace: Trace,
        tell: impl Fn(Size) + Send + 'static,
    ) -> Self {
        Stream {
            opener: Sealer::new(key),
            display,
            parameters: vec![],
            sizes: None,
            shown: None,
            over: Box::new(|| false),
            tell: Box::new(tell),
            meter: Meter::new(trace.clone()),
            trace,
            begun: Instant::now(),
        }
    }

    /// Waits for the phone, then shows what it sends until one side has enough. `Ok`: the phone closed it.
    pub fn run(mut self, listener: &TcpListener, phone: IpAddr, stop: &Stop) -> Result<(), Over> {
        let failed = |e: io::Error| Over::Broken(format!("Video connection lost: {e}"));
        let Some(mut stream) = accept(listener, phone, stop).map_err(failed)? else {
            return if stop.is_over() {
                Ok(())
            } else {
                broken("No video from device")
            };
        };
        stop.add(&stream).map_err(failed)?;
        let until = stop.clone();
        self.over = Box::new(move || until.is_over());
        self.trace.say(|| "picture's connection open".into());
        self.begun = Instant::now();
        stream.set_read_timeout(Some(SILENCE_MAX)).map_err(failed)?;
        loop {
            let mut head = [0; HEAD];
            match stream.read_exact(&mut head) {
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
                done => done.map_err(failed)?,
            }
            let long = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
            if long > PICTURE_MAX {
                return broken("Video too large");
            }
            let mut body = vec![0; long];
            stream.read_exact(&mut body).map_err(failed)?;
            self.packet(&head, &mut body)?;
        }
    }

    fn packet(&mut self, head: &[u8; HEAD], body: &mut [u8]) -> Result<(), Over> {
        if head[4] != PICTURE {
            self.trace.packet(self.begun, head, body);
            self.meter.sign();
        }
        match head[4] {
            PICTURE => self.picture(head, body),
            PARAMETERS if body.is_empty() => Ok(()),
            PARAMETERS if head[6] == HEVC => broken("H.265 not supported, H.264 required"),
            PARAMETERS => self.new_parameters(body),
            _ => self.shown.as_mut().map_or(Ok(()), |shown| shown.still()),
        }
    }

    fn picture(&mut self, head: &[u8; HEAD], body: &mut [u8]) -> Result<(), Over> {
        let Some(picture) = self.opener.open(head, body) else {
            return broken(UNREADABLE);
        };
        self.trace.packet(self.begun, head, picture);
        let (long, came) = (picture.len(), Instant::now());
        let Some(key) = h264::mark_parts(picture) else {
            return broken(UNREADABLE);
        };
        let Some(shown) = &mut self.shown else {
            return broken("Invalid video from device");
        };
        if key && !self.parameters.is_empty() {
            let whole = [&std::mem::take(&mut self.parameters)[..], picture].concat();
            shown.show(&whole, true)?;
        } else {
            shown.show(picture, key)?;
        }
        self.meter.picture(long, key, came.elapsed());
        Ok(())
    }

    /// The first ones, or the phone was turned.
    fn new_parameters(&mut self, record: &[u8]) -> Result<(), Over> {
        let Some((parameters, sizes)) = h264::parameters(record) else {
            return broken("Video format not supported");
        };
        let is_large = |s: Size, unit| {
            s.width > PANEL.width.next_multiple_of(unit)
                || s.height > PANEL.height.next_multiple_of(unit)
        };
        let size = sizes.shown;
        if is_large(size, 1) || is_large(sizes.coded, BLOCK) {
            return broken("Video larger than the display");
        }
        if self.sizes != Some(sizes) {
            // the old one gives the screen back first
            self.shown = None;
            let begun = Instant::now();
            self.shown = Some(self.display.open(size, &self.over)?);
            self.sizes = Some(sizes);
            let (Size { width, height }, took) = (size, begun.elapsed().as_millis());
            self.trace
                .say(|| format!("picture is {width} x {height}, display ready after {took} ms"));
            (self.tell)(size);
        }
        self.parameters = parameters;
        Ok(())
    }
}

/// `None`: it did not come in time, or is not wanted any more. Others than the phone are sent away.
fn accept(listener: &TcpListener, phone: IpAddr, stop: &Stop) -> io::Result<Option<TcpStream>> {
    listener.set_nonblocking(true)?;
    let end = Instant::now() + COMES_IN;
    while !stop.is_over() && Instant::now() < end {
        poll(&mut [PollFd::new(listener, PollFlags::IN)], Some(&LOOK))?;
        match listener.accept() {
            Ok((stream, from)) if from.ip() == phone => {
                stream.set_nonblocking(false)?;
                return Ok(Some(stream));
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
    }
    Ok(None)
}

#[cfg(test)]
pub mod phone {
    use super::*;

    /// A packet as a phone makes it.
    pub fn packet(kind: u8, flags: u8, codec: u8, body: &[u8]) -> Vec<u8> {
        let mut head = [0; HEAD];
        head[..4].copy_from_slice(&(body.len() as u32).to_le_bytes());
        head[4] = kind;
        head[5] = flags;
        head[6] = codec;
        [&head, body].concat()
    }

    pub fn parameters(record: &[u8]) -> Vec<u8> {
        packet(PARAMETERS, 0, 0x16, record)
    }

    /// One part, sealed.
    pub fn picture(sealer: &mut Sealer, part: &[u8]) -> Vec<u8> {
        let mut body = [&(part.len() as u32).to_be_bytes(), part].concat();
        let mut all = packet(PICTURE, 0, 0, &vec![0; body.len() + 16]);
        let tag = sealer.seal(&all[..HEAD], &mut body).unwrap();
        all.truncate(HEAD);
        [all, body, tag.to_vec()].concat()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{damaged, record, sps, sps_with_edge, unhex, Screen};

    fn stream(screen: &Screen, key: &[u8; 32]) -> Stream {
        let trace = Trace::new(std::path::Path::new("/nowhere"));
        Stream::new(key, Arc::new(screen.clone()), trace, |_| {})
    }

    fn take(stream: &mut Stream, packet: &[u8]) -> Result<(), Over> {
        let (head, body) = packet.split_at(HEAD);
        stream.packet(head.try_into().unwrap(), &mut body.to_vec())
    }

    /// Fixed values from doubletake (LGPL-3), `receiver_video_crypto_test.go`, made there with Python's `cryptography`.
    #[test]
    fn key_and_encryption_are_those_of_other_programs() {
        let shared: Vec<u8> = (0..32).collect();
        let key = key(&shared, 1_234_567);
        let expected = "fdefc241634f4abd824c6bc3993938beee8cc83a565440e9ad679d79923638cf";
        assert_eq!(key[..], unhex(expected));
        let first = unhex("51fa46d2a91dc83d2ee8e9febeff4aefc85c0ba7f362");
        let second = unhex("b1750386aba110c060a803f1378705fb39e08c1c93");
        let screen = Screen::default();
        let mut stream = stream(&screen, &key);
        take(&mut stream, &phone::parameters(&record(&sps(1920, 1080)))).unwrap();
        take(&mut stream, &phone::packet(PICTURE, 0x10, 0, &first)).unwrap();
        // what is not encrypted does not count
        take(&mut stream, &phone::packet(2, 0, 0, &[])).unwrap();
        take(&mut stream, &phone::packet(PICTURE, 0, 0, &second)).unwrap();
        let shown = screen.pictures();
        assert!(shown[0].1 && shown[0].0.ends_with(&[0, 0, 0, 1, 0x65, 0x80]));
        assert_eq!(shown[1], (vec![0, 0, 0, 1, 0x61], false));
    }

    #[test]
    fn a_turned_phone_gets_the_screen_anew() {
        let screen = Screen::default();
        let mut stream = stream(&screen, &[1; 32]);
        let mut sealer = Sealer::new(&[1; 32]);
        for (width, height) in [(498, 1080), (498, 1080), (1920, 886)] {
            take(
                &mut stream,
                &phone::parameters(&record(&sps(width, height))),
            )
            .unwrap();
            take(&mut stream, &phone::picture(&mut sealer, &[0x65, 1])).unwrap();
        }
        assert_eq!(screen.sizes(), [(498, 1080), (1920, 886)]);
        assert_eq!(screen.pictures().len(), 3);
        drop(stream);
        assert_eq!(screen.open(), 0);
    }

    #[test]
    fn what_cannot_be_shown_ends_it_with_a_reason() {
        let screen = Screen::default();
        let sealed = phone::picture(&mut Sealer::new(&[2; 32]), &[0x65]);
        let start = phone::parameters(&record(&sps(1920, 1080)));
        // all but a small part of it is said to be edge
        let hidden = sps_with_edge((8192, 8192), (640, 480));
        for (packets, why) in [
            (vec![&start, &sealed], "Encrypted video"),
            (
                vec![&phone::picture(&mut Sealer::new(&[1; 32]), &[0x65])],
                "Invalid video",
            ),
            (vec![&phone::packet(PARAMETERS, 0, HEVC, &[1; 30])], "H.265"),
            (vec![&phone::parameters(&[1, 2, 3])], "format not supported"),
            (
                vec![&phone::parameters(&record(&sps(3840, 2160)))],
                "larger than the display",
            ),
            (
                vec![&phone::parameters(&record(&hidden))],
                "larger than the display",
            ),
        ] {
            let mut stream = stream(&screen, &[1; 32]);
            let last = packets.iter().map(|p| take(&mut stream, p)).last();
            let Some(Err(Over::Broken(text))) = last else {
                panic!("{why}: {last:?}");
            };
            assert!(why.split('|').any(|w| text.contains(w)), "{text}");
        }
    }

    #[test]
    fn damaged_packets_never_crash() {
        let good = phone::parameters(&record(&sps(498, 1080)));
        for bad in damaged(&good, 20_000) {
            if bad.len() >= HEAD {
                let _ = take(&mut stream(&Screen::default(), &[1; 32]), &bad);
            }
        }
    }
}
