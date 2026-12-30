//! Plays a recording and does what Home writes to it. It ends when that pipe does, so also when Home dies.

use std::path::Path;

use crate::guard::{Guard, Why};
use crate::mov::Mov;
use crate::out::{Screen, PICTURES, PICTURES_BACK};
use crate::show::Show;
use crate::source::{About, Codec, Source};
use crate::text::log;
use crate::wishes::{Reader, Wishes};

const SAY_US: i64 = 100_000;
/// For an aircraft
const LOOK_US: i64 = 500_000;
/// So long for a little more memory. Home waits 6 s for the first word
const ROOM_US: i64 = 3_000_000;
const AGAIN_MS: i32 = 250;
const OWN_SPEED: i64 = 100;

/// What came through the pipe from Home
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    Bytes(usize),
    Nothing,
    Closed,
}

/// The system, as the player needs it
pub trait World {
    /// us, on a clock that only goes on
    fn now(&mut self) -> i64;
    /// Until something happens at the decoder or the screen, Home writes, or the time is over
    fn wait(&mut self, ms: i32);
    /// The same, but whatever Home writes stays there
    fn wait_without_home(&mut self, ms: i32);
    fn hear(&mut self, into: &mut [u8]) -> Heard;
    /// Home has closed the pipe
    fn home_is_gone(&mut self) -> bool;
    /// Does not wait: a Home that does not read must not stop the picture
    fn tell(&mut self, line: &str);
    /// It was asked to end
    fn is_ending(&self) -> bool;
    /// From here on it ends within seconds, also when a driver does not let go
    fn must_end(&mut self);
}

fn tell_why(world: &mut impl World, why: &str) {
    log(&format!("player: {why}"));
    world.tell(&format!("why {why}\n"));
}

/// None: Home is gone
fn hear(world: &mut impl World, reader: &mut Reader) -> Option<Wishes> {
    let (mut wishes, mut bytes) = (Wishes::default(), [0; 256]);
    loop {
        match world.hear(&mut bytes) {
            Heard::Bytes(n) => reader.take(&bytes[..n], &mut wishes),
            Heard::Nothing => return Some(wishes),
            Heard::Closed => return None,
        }
    }
}

/// None: it was asked to end
fn play<S: Source, O: Screen>(show: &mut Show<S, O>, world: &mut impl World, guard: &mut Guard) -> Option<&'static str> {
    let (mut said, mut looked, mut measured, mut reader) = (0, world.now(), false, Reader::default());
    while !world.is_ending() {
        let heard = hear(world, &mut reader);
        let now = world.now();
        let asked = heard?;
        if let Some(ms) = asked.seek {
            show.jump(ms.saturating_mul(1000), now);
        }
        if let Some(percent) = asked.percent {
            show.speed(percent, now);
        }
        if let Some(goes) = asked.go {
            show.go(goes, now);
        }
        let next = show.step(now);
        if show.why.is_some() {
            return show.why;
        }
        if now - looked >= LOOK_US {
            let why = guard.aircraft();
            if why.is_some() {
                return why;
            }
            looked = now;
        }
        let now = world.now();
        if show.shown > 0 && !measured {
            guard.say_used("the first picture is shown");
            measured = true;
        }
        if show.shown > 0 && now - said >= SAY_US || asked.any {
            let (ms, word) = show.place();
            world.tell(&format!("at {ms} {word}\n"));
            said = now;
        }
        world.wait(((next - now).max(0) + 999) as i32 / 1000);
    }
    None
}

/// Backwards it is smoother with more pictures: as many as there is room for
fn take_more(out: &mut impl Screen, about: &About, guard: &Guard) {
    for n in (PICTURES + 1..=PICTURES_BACK).rev() {
        out.take_pictures(n);
        if guard.has(out.needs_kb(about)) {
            return;
        }
    }
    out.take_pictures(PICTURES);
}

/// What is free goes up and down by some MB from one second to the next: when a little is missing it is asked for again
fn wait_for_room(need_kb: i64, world: &mut impl World, guard: &mut Guard) -> Result<Room, Why> {
    let until = world.now() + ROOM_US;
    loop {
        let Some(short) = guard.memory(need_kb) else { return Ok(Room::There) };
        if !short.is_close || world.now() >= until {
            return Err(short.why);
        }
        world.wait_without_home(AGAIN_MS);
        if world.is_ending() || world.home_is_gone() {
            return Ok(Room::NotWanted);
        }
        if let Some(why) = guard.aircraft() {
            return Err(why.into());
        }
    }
}

enum Room {
    There,
    /// Home does not want it any more
    NotWanted,
}

/// Everything but the way out of the program. `percent`: for a replay. An error: why it could not, which Home was told
pub fn run(path: &Path, from_ms: i64, percent: Option<i64>, mut out: impl Screen, world: &mut impl World) -> Result<(), Why> {
    let mut guard = Guard::new();
    let opened = open(path, percent, &mut out, world, &mut guard);
    let source = match opened {
        Ok(Some(source)) => source,
        Ok(None) => return Ok(()),
        Err(why) => {
            tell_why(world, &why);
            return Err(why);
        }
    };
    let about = *source.about();
    let codec = if about.codec == Codec::H264 { 4 } else { 5 };
    let order = if about.reorders { ", reordered" } else { "" };
    log(&format!("player: {} x {}, H.26{codec}{order}, {} ms, {} pictures", about.w, about.h, about.us / 1000, out.pictures()));

    let mut show = Show::new(source, out, from_ms.saturating_mul(1000), percent.unwrap_or(OWN_SPEED), world.now());
    let why = match show.out.open(&about) {
        Ok(()) => play(&mut show, world, &mut guard),
        Err(why) => Some(why),
    };
    guard.say_used("at the end");
    world.must_end();
    // the screen first
    show.out.close();
    if let Some(why) = why {
        tell_why(world, why);
    }
    log(&show.sums());
    why.map_or(Ok(()), |why| Err(why.into()))
}

/// None: Home does not want it any more
fn open(path: &Path, percent: Option<i64>, out: &mut impl Screen, world: &mut impl World, guard: &mut Guard) -> Result<Option<Mov>, Why> {
    if let Some(why) = guard.aircraft() {
        return Err(why.into());
    }
    let source = Mov::open(path)?;
    if percent.is_some() {
        take_more(out, source.about(), guard);
    }
    let room = wait_for_room(out.needs_kb(source.about()), world, guard)?;
    Ok(match room {
        Room::There if !world.is_ending() => Some(source),
        _ => None,
    })
}
