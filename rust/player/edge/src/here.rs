//! The program: the pipes to Home, the clock, and waiting. home_player <file> <ms> [<percent>], or --picture <file> <picture>.

use std::ffi::{c_int, OsString};
use std::fs::File;
use std::io::{self, stdin, stdout, ErrorKind, Read, Write};
use std::os::fd::{AsFd, AsRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use home_player::first::first_to_go;
use home_player::out::Screen;
use home_player::play::{run, Heard, World};
use home_player::preview::make;
use home_player::text::{log, number};
use home_player::wishes::speed;

use crate::signals::{self, alarm, ends_with_home, exit, is_awake, is_ending, waker, ENDS_S};
use crate::soft::Soft;

const USAGE: &str = "home_player <file> <ms> [<percent>], or --picture <file> <picture>";
const NO_START: &str = "The player cannot start";

/// The time, and waiting for one of these. The tests have one that is made up
pub trait Clock {
    /// us
    fn now(&mut self) -> i64;
    /// As poll(2)
    fn wait(&mut self, files: &mut [libc::pollfd], ms: c_int) -> c_int;
}

pub struct System;

impl Clock for System {
    fn now(&mut self) -> i64 {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: it only writes to `t`
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
        t.tv_sec * 1_000_000 + t.tv_nsec / 1000
    }

    fn wait(&mut self, files: &mut [libc::pollfd], ms: c_int) -> c_int {
        // SAFETY: as many as the slice has, and it only writes to them
        unsafe { libc::poll(files.as_mut_ptr(), files.len() as libc::nfds_t, ms) }
    }
}

struct Here<C> {
    clock: C,
    from_home: File,
    to_home: File,
}

fn readable(fd: RawFd) -> libc::pollfd {
    libc::pollfd { fd, events: libc::POLLIN, revents: 0 }
}

/// What wakes the player. Less than 0, which poll leaves out: there is none
fn wakes() -> libc::pollfd {
    readable(waker().map_or(-1, |w| w.as_raw_fd()))
}

impl<C: Clock> Here<C> {
    fn new(clock: C) -> io::Result<Self> {
        signals::prepare()?;
        let own = |fd: io::Result<_>| fd.map(File::from);
        let (from_home, to_home) = (own(stdin().as_fd().try_clone_to_owned())?, own(stdout().as_fd().try_clone_to_owned())?);
        signals::without_waiting(from_home.as_fd())?;
        // a Home that does not read must not stop the picture
        signals::without_waiting(to_home.as_fd())?;
        ends_with_home();
        Ok(Self { clock, from_home, to_home })
    }
}

impl<C: Clock> World for Here<C> {
    fn now(&mut self) -> i64 {
        self.clock.now()
    }

    fn wait(&mut self, ms: i32) {
        if ms > 0 {
            self.clock.wait(&mut [readable(self.from_home.as_raw_fd()), wakes()], ms);
        }
        is_awake();
    }

    fn wait_without_home(&mut self, ms: i32) {
        self.clock.wait(&mut [wakes()], ms);
    }

    fn hear(&mut self, into: &mut [u8]) -> Heard {
        loop {
            return match self.from_home.read(into) {
                Ok(0) => Heard::Closed,
                Ok(n) => Heard::Bytes(n),
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == ErrorKind::WouldBlock => Heard::Nothing,
                Err(_) => Heard::Closed,
            };
        }
    }

    fn home_is_gone(&mut self) -> bool {
        let mut home = [readable(self.from_home.as_raw_fd())];
        self.clock.wait(&mut home, 0) > 0 && home[0].revents & (libc::POLLHUP | libc::POLLERR) != 0
    }

    fn tell(&mut self, line: &str) {
        if self.to_home.write(line.as_bytes()).is_err_and(|e| e.kind() == ErrorKind::BrokenPipe) {
            signals::end();
        }
    }

    fn is_ending(&self) -> bool {
        is_ending()
    }

    fn must_end(&mut self) {
        alarm(ENDS_S);
    }
}

fn play(file: &Path, ms: i64, percent: Option<i64>, out: impl Screen, clock: impl Clock) -> c_int {
    let mut here = match Here::new(clock) {
        Ok(here) => here,
        Err(why) => {
            log(&format!("player: {NO_START}: {why}"));
            // Home may be gone
            let _ = stdout().write_all(format!("why {NO_START}\n").as_bytes());
            return 1;
        }
    };
    first_to_go();
    c_int::from(run(file, ms, percent, out, &mut here).is_err())
}

/// Does what it was started for, and ends the program
pub fn start(out: impl Screen, clock: impl Clock) -> ! {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let code = match args.as_slice() {
        [what, video, picture] if what == "--picture" => {
            ends_with_home();
            first_to_go();
            make(Path::new(video), Path::new(picture), &mut Soft::default()) as c_int
        }
        [file, ms, rest @ ..] if rest.len() < 2 && rest.iter().all(|p| speed(p.as_bytes()).is_some()) => {
            let percent = rest.first().and_then(|p| speed(p.as_bytes()));
            play(Path::new(file), number(ms.as_bytes()), percent, out, clock)
        }
        _ => {
            log(USAGE);
            2
        }
    };
    exit(code)
}
