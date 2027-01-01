//! One PC, from its HELO to the end. The source runs only meanwhile.

use std::fmt;
use std::os::fd::OwnedFd;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::sleep;
use std::time::{Duration, Instant};

use plugin_share::client::{is_late, Share, NOT_THERE};
use plugin_share::kept::Kept;
use plugin_share::rules::{Picture, Wanted, Who, NEEDS_LOGIN};
use plugin_share::trust;
use tg_plugin::Trusted;
use tg_sys::mdc::Media;

use crate::pc::{Pc, Said};
use crate::room::Stop;
use crate::source::{self, now_us, Next, Open, Unit};
use crate::wire::{numbers, Format, Hello, Tally, Want, FEED, NETWORK_SCALE};

const USB_HELLO: Duration = Duration::from_secs(30);
/// Anyone on the network can connect.
const NETWORK_HELLO: Duration = Duration::from_secs(5);
const FRAME_WAIT: Duration = Duration::from_millis(20);
const NOT_READING: &str = "PC not responding";
const ONE_AT_A_TIME: &str = "In use by another PC";
pub const SWITCHED_OFF: &str = "Screen mirroring to PC is off";
pub const USB_CAME: &str = "In use over USB";
/// For the PC on the network to be told and gone.
const HANDOVER: Duration = Duration::from_secs(5);
const LOOK: Duration = Duration::from_millis(10);
/// So often it is asked whether the PC may still watch, in a thread of its own: the answer may be late, and the video goes on.
const MAY_STILL: Duration = Duration::from_secs(1);

/// `Err`: why the PC may not watch any more.
type Still = Kept<Result<(), String>>;

#[derive(Clone, Debug, PartialEq)]
pub enum Peer {
    Usb,
    Network(String),
}

impl fmt::Display for Peer {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Peer::Usb => "USB",
            Peer::Network(address) => address,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Viewer {
    pub peer: Peer,
    pub format: Format,
}

#[derive(Default)]
struct Seats {
    viewer: Option<Viewer>,
    /// PCs on USB that watch or are about to.
    on_usb: usize,
}

/// What all sessions share.
pub struct Host {
    /// DJI's, for the camera alone.
    media: Arc<dyn Media>,
    /// The whole picture, and who may see what.
    share: Share,
    /// The network, when the user trusts it.
    trusted: Arc<Mutex<Option<Trusted>>>,
    seats: Mutex<Seats>,
    logs: Sender<String>,
}

impl Host {
    pub fn new(media: Arc<dyn Media>, share: Share, logs: Sender<String>) -> Self {
        Host {
            media,
            share,
            trusted: Arc::default(),
            seats: Default::default(),
            logs,
        }
    }

    pub fn trusts(&self, trusted: Option<Trusted>) {
        *self.trusted.lock().unwrap_or_else(|e| e.into_inner()) = trusted;
    }

    fn who(&self, peer: &Peer) -> Who {
        if *peer == Peer::Usb {
            return Who::PcUsb;
        }
        let trusted = self
            .trusted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if trust::holds(trusted.as_ref()) {
            Who::PcTrusted
        } else {
            Who::Pc
        }
    }

    /// Who it is, and what it gets. `Err`: why this PC may not see it, for the user.
    fn may(&self, peer: &Peer, format: Format) -> Result<(Who, Wanted), String> {
        let who = self.who(peer);
        let wanted = match format {
            Format::Nv12 => Wanted::Camera,
            Format::H264 if who == Who::PcUsb => Wanted::Of(Picture::View),
            // its program has no login: without one there is the drone's picture alone
            Format::H264 => Wanted::Of(Picture::Feed),
        };
        // over the cable the camera is open to everybody, whatever becomes of the sharing service
        if (who, wanted) != (Who::PcUsb, Wanted::Camera) {
            self.share.may(who, wanted).map_err(|why| {
                let is_off = why == Picture::Feed.off();
                if is_off {
                    NEEDS_LOGIN.into()
                } else {
                    why
                }
            })?;
        }
        Ok((who, wanted))
    }

    /// The same again and again for who came in as `who`. One silent answer ends nothing, a second one does.
    fn may_still(&self, who: Who, wanted: Wanted) -> Result<Still, String> {
        let (share, trusted) = (self.share.clone(), self.trusted.clone());
        let mut was_silent = false;
        let look = move || {
            if (who, wanted) == (Who::PcUsb, Wanted::Camera) {
                return Ok(());
            }
            let trusted = trusted.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let is_trusted = (who != Who::PcTrusted).then_some(true);
            let is_trusted = is_trusted.or_else(|| trust::now(trusted.as_ref()));
            // out of that network it is any other one
            let now = if is_trusted == Some(false) {
                Who::Pc
            } else {
                who
            };
            let said = share.may_still(now, wanted);
            let is_silent = is_trusted.is_none() || said.as_ref().is_err_and(is_late);
            let is_first = is_silent && !was_silent;
            was_silent = is_silent;
            match said {
                Ok(Err(why)) => Err(why),
                _ if is_first => Ok(()),
                Ok(Ok(())) if is_trusted.is_some() => Ok(()),
                _ => Err(NOT_THERE.into()),
            }
        };
        Kept::start(MAY_STILL, 0, look, || {}).map_err(|e| e.to_string())
    }

    /// The plugin is about to end when nobody reads it.
    pub fn log(&self, line: String) {
        let _ = self.logs.send(line);
    }

    fn seats(&self) -> MutexGuard<'_, Seats> {
        self.seats.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn viewer(&self) -> Option<Viewer> {
        self.seats().viewer.clone()
    }

    /// The network is to be closed meanwhile.
    pub fn on_usb(&self) -> bool {
        self.seats().on_usb > 0
    }

    /// USB goes first: it waits until the network is closed, and with it the PC that watches there.
    fn sit_down(&self, viewer: Viewer, stop: &Stop) -> Result<Seat<'_>, String> {
        let usb = (viewer.peer == Peer::Usb).then(|| Cable::new(self));
        let end = Instant::now() + HANDOVER;
        loop {
            let mut seats = self.seats();
            match &seats.viewer {
                None if usb.is_none() && seats.on_usb > 0 => return Err(USB_CAME.into()),
                None => {
                    seats.viewer = Some(viewer);
                    return Ok(Seat {
                        host: self,
                        _usb: usb,
                    });
                }
                Some(other) if usb.is_none() || other.peer == Peer::Usb => {
                    return Err(ONE_AT_A_TIME.into())
                }
                Some(_) if Instant::now() >= end => return Err(ONE_AT_A_TIME.into()),
                Some(_) => {}
            }
            drop(seats);
            if let Some(why) = stop.why() {
                return Err(why.into());
            }
            sleep(LOOK);
        }
    }
}

/// A PC on USB, until this is dropped.
struct Cable<'a>(&'a Host);

impl<'a> Cable<'a> {
    fn new(host: &'a Host) -> Self {
        host.seats().on_usb += 1;
        Cable(host)
    }
}

impl Drop for Cable<'_> {
    fn drop(&mut self) {
        self.0.seats().on_usb -= 1;
    }
}

/// The one viewer's, until this is dropped.
struct Seat<'a> {
    host: &'a Host,
    _usb: Option<Cable<'a>>,
}

impl Drop for Seat<'_> {
    fn drop(&mut self) {
        self.host.seats().viewer = None;
    }
}

pub fn serve(host: &Host, stream: OwnedFd, peer: &Peer, stop: &Stop) {
    let mut pc = Pc::new(stream, stop);
    let longest = if *peer == Peer::Usb {
        USB_HELLO
    } else {
        NETWORK_HELLO
    };
    let Some(hello) = pc.hello(longest) else {
        host.log(format!("{peer}: no request came"));
        return;
    };
    let why = match prepare(host, &hello, peer, stop) {
        Ok((seat, want, open, may)) => {
            let why = cast(host, &mut pc, may, &hello, want, open);
            // the next PC can have the source at once
            drop(seat);
            why
        }
        Err(why) => {
            let told = pc.send(b"INFO", &hello.info(None), &[]);
            told.map_or(NOT_READING.into(), |()| why)
        }
    };
    host.log(format!("{peer}: {why}"));
    pc.done(&why);
}

/// `Err`: what the PC gets to read. Only a good request takes the seat: a connection that says nothing keeps nobody out.
fn prepare<'a>(
    host: &'a Host,
    hello: &Hello,
    peer: &Peer,
    stop: &Stop,
) -> Result<(Seat<'a>, Want, Open, Still), String> {
    let want = hello.want.clone()?;
    if *peer != Peer::Usb && want.format == Format::Nv12 && want.scale != NETWORK_SCALE {
        return Err(format!("NV12 over the network needs scale {NETWORK_SCALE}"));
    }
    let (who, wanted) = host.may(peer, want.format)?;
    let viewer = Viewer {
        peer: peer.clone(),
        format: want.format,
    };
    let seat = host.sit_down(viewer, stop)?;
    let mut open = match wanted {
        Wanted::Of(picture) => source::open(&host.share.view(who, picture), &want, stop)?,
        Wanted::Camera => source::open(host.media.as_ref(), &want, stop)?,
    };
    if wanted == Wanted::Of(Picture::Feed) {
        open.size = Some(FEED);
    }
    let may = host.may_still(who, wanted)?;
    Ok((seat, want, open, may))
}

/// Until it ends; why. The source is closed then.
fn cast(host: &Host, pc: &mut Pc, may: Still, hello: &Hello, want: Want, mut open: Open) -> String {
    let (first, size) = (open.first.take(), open.size);
    if pc.send(b"INFO", &hello.info(size), &[]).is_err() {
        return NOT_READING.into();
    }
    let (width, height) = size.unwrap_or(want.size());
    host.log(format!("casting {} {width}x{height}", want.format.name()));
    let tally = Tally::new(open.source.counters());
    let mut cast = Cast {
        may,
        pc,
        want,
        size,
        open,
        first,
        tally,
        number: 0,
    };
    loop {
        if let Err(why) = cast.step() {
            let frames = cast.number;
            host.log(format!(
                "{frames} frames, {} dropped",
                cast.open.source.counters().dropped
            ));
            return why;
        }
    }
}

struct Cast<'a, 'b> {
    may: Still,
    pc: &'a mut Pc<'b>,
    want: Want,
    size: Option<(u32, u32)>,
    open: Open,
    first: Option<Unit>,
    tally: Tally,
    number: u32,
}

impl Cast<'_, '_> {
    /// `Err`: why it ends.
    fn step(&mut self) -> Result<(), String> {
        self.listen()?;
        self.may.now().unwrap_or(Err(NOT_THERE.into()))?;
        if let Some(body) = self.tally.finish(self.open.source.counters()) {
            self.send(b"STAT", &body, &[])?;
        }
        let unit = match self.first.take() {
            Some(first) => first,
            None => match self.open.source.next(FRAME_WAIT) {
                Next::Unit(unit) => unit,
                Next::Nothing => return Ok(()),
                Next::Died => {
                    let why = self.open.service.why();
                    return Err(why.unwrap_or("DJI video service stopped".into()));
                }
            },
        };
        if unit.size.is_some() && unit.size != self.size {
            return Err("Video size changed. Restart".into());
        }
        let head = [&unit.at.to_be_bytes()[..], &numbers(&[self.number])].concat();
        let from = now_us();
        self.send(b"FRAM", &head, &unit.data)?;
        let now = now_us();
        self.tally
            .sent(unit.data.len(), unit.key, now - unit.at, now - from);
        self.number = self.number.wrapping_add(1);
        Ok(())
    }

    fn send(&mut self, tag: &[u8; 4], body: &[u8], more: &[u8]) -> Result<(), String> {
        let sent = self.pc.send(tag, body, more);
        sent.map_err(|_| self.pc.is_over().unwrap_or(NOT_READING).into())
    }

    /// Without waiting. A QUIT with a HELO behind it is an earlier PC's: the later one's cast goes on.
    fn listen(&mut self) -> Result<(), String> {
        if let Some(why) = self.pc.is_over() {
            return Err(why.into());
        }
        let gone = loop {
            match self.pc.hear(Duration::ZERO) {
                Ok(true) => {}
                Ok(false) => break false,
                Err(_) => break true,
            }
        };
        let mut quit = false;
        while let Some(said) = self.pc.said().map_err(|_| "Invalid data from PC")? {
            match said {
                Said::Ping(time) => {
                    self.send(b"PONG", &[time, now_us().to_be_bytes()].concat(), &[])?
                }
                Said::Quit => quit = true,
                Said::Hello(hello) => {
                    quit = false;
                    self.hello_again(&hello)?;
                }
                Said::Other => {}
            }
        }
        if quit {
            return Err("Ended by PC".into());
        }
        if gone {
            return Err("PC disconnected".into());
        }
        Ok(())
    }

    /// The first HELO may have been left in the cable by an earlier PC, and this PC skips everything until the INFO with
    /// its own nonce. It can go on when it wants the same.
    fn hello_again(&mut self, hello: &Hello) -> Result<(), String> {
        let same = hello.want.as_ref() == Ok(&self.want);
        if same {
            self.open.source.restart();
        }
        self.send(b"INFO", &hello.info(self.size), &[])?;
        if same {
            return Ok(());
        }
        Err("Request changed. Restart".into())
    }
}
