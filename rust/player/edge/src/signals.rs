//! How the program is told to end, and that it ends. And what wakes the player: DJI's threads and the signals write into a pipe
//! that it waits for.

use std::ffi::{c_int, CString};
use std::io::{self, pipe, PipeReader, PipeWriter, Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::thread::sleep;
use std::time::Duration;

/// Should the driver not let go, the alarm ends the program all the same
pub const ENDS_S: u32 = 2;
const CRASHES: [c_int; 5] = [libc::SIGSEGV, libc::SIGBUS, libc::SIGABRT, libc::SIGILL, libc::SIGFPE];

static ENDING: AtomicBool = AtomicBool::new(false);
static WAKE: OnceLock<(PipeReader, PipeWriter)> = OnceLock::new();
/// Files that go when the program is ended by a crash, or is told to end; and what it says then
static GOES: OnceLock<CString> = OnceLock::new();
static UNFINISHED: OnceLock<([CString; 2], c_int)> = OnceLock::new();

type Handler = extern "C" fn(c_int);

fn on(signal: c_int, handler: Handler) {
    // SAFETY: the handlers here only do what is allowed in one: they set numbers, and call write, unlink, alarm, raise, signal
    // and _exit. They read a OnceLock, which is one look at a number
    unsafe { libc::signal(signal, handler as *const () as libc::sighandler_t) };
}

fn ignore(signal: c_int) {
    // SAFETY: a signal, and what the system does with it
    unsafe { libc::signal(signal, libc::SIG_IGN) };
}

/// The program ends after so many seconds, whatever it does; 0: not any more
pub fn alarm(seconds: u32) {
    // SAFETY: a number
    unsafe { libc::alarm(seconds) };
}

/// At once. DJI's libraries must not clean up: that can hang. The kernel frees the decoder
pub fn exit(code: c_int) -> ! {
    // SAFETY: a number; nothing of ours is left to be written
    unsafe { libc::_exit(code) }
}

#[cfg(target_os = "android")]
fn errno() -> *mut c_int {
    // SAFETY: this thread's own number, always there
    unsafe { libc::__errno() }
}

#[cfg(target_os = "linux")]
fn errno() -> *mut c_int {
    // SAFETY: this thread's own number, always there
    unsafe { libc::__errno_location() }
}

#[cfg(target_vendor = "apple")]
fn errno() -> *mut c_int {
    // SAFETY: this thread's own number, always there
    unsafe { libc::__error() }
}

extern "C" fn on_end(_: c_int) {
    // SAFETY: this thread's own number: what it interrupts may be about to read it
    let before = unsafe { errno().read() };
    ENDING.store(true, Ordering::Relaxed);
    alarm(ENDS_S);
    wake();
    // SAFETY: as above
    unsafe { errno().write(before) };
}

pub fn is_ending() -> bool {
    ENDING.load(Ordering::Relaxed)
}

pub fn end() {
    ENDING.store(true, Ordering::Relaxed);
}

/// From DJI's threads and signals, too
pub fn wake() {
    if let Some((_, to)) = WAKE.get() {
        // full: it is awake
        let _ = { to }.write(b"x");
    }
}

/// What to wait for
pub fn waker() -> Option<BorrowedFd<'static>> {
    WAKE.get().map(|(from, _)| from.as_fd())
}

/// It has been woken
pub fn is_awake() {
    let mut bytes = [0; 64];
    while WAKE.get().is_some_and(|(from, _)| { from }.read(&mut bytes).is_ok_and(|n| n == bytes.len())) {}
}

/// Waits so long, or until Home does not want this program any more. Whether it still does. What Home writes stays there
pub fn is_wanted_after(wait: Duration) -> bool {
    let ms = c_int::try_from(wait.as_millis()).unwrap_or(c_int::MAX);
    let mut home = [libc::pollfd { fd: libc::STDIN_FILENO, events: libc::POLLIN, revents: 0 }];
    // SAFETY: as many as the array has, and it only writes to them
    let came = unsafe { libc::poll(home.as_mut_ptr(), home.len() as libc::nfds_t, ms) } > 0;
    if is_ending() || home[0].revents & (libc::POLLHUP | libc::POLLERR) != 0 {
        return false;
    }
    if came {
        // a wish, for later: it would wake this each time
        sleep(wait);
    }
    true
}

pub fn without_waiting(file: BorrowedFd) -> io::Result<()> {
    // SAFETY: an open file, and a call that sets one of its flags
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Before it plays
pub fn prepare() -> io::Result<()> {
    let (from, to) = pipe()?;
    without_waiting(from.as_fd())?;
    without_waiting(to.as_fd())?;
    // it is asked once
    let _ = WAKE.set((from, to));
    ignore(libc::SIGPIPE);
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        on(signal, on_end);
    }
    Ok(())
}

/// When Home dies it is told to end
pub fn ends_with_home() {
    #[cfg(any(target_os = "android", target_os = "linux"))]
    // SAFETY: two numbers
    unsafe {
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM)
    };
}

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other)
}

fn unlink(path: &CString) {
    // SAFETY: a C string that is not kept
    unsafe { libc::unlink(path.as_ptr()) };
}

extern "C" fn on_crash(signal: c_int) {
    if let Some(path) = GOES.get() {
        unlink(path);
    }
    // SAFETY: a signal and what the system does with it, and then the same signal again, which ends the program
    unsafe {
        libc::signal(signal, libc::SIG_DFL);
        libc::raise(signal);
    }
}

/// This file goes when the program crashes
pub fn goes_with_a_crash(path: &Path) -> io::Result<()> {
    // it is asked once
    let _ = GOES.set(c_path(path)?);
    for signal in CRASHES {
        on(signal, on_crash);
    }
    Ok(())
}

extern "C" fn on_early_end(_: c_int) {
    let Some((files, code)) = UNFINISHED.get() else { return };
    files.iter().for_each(unlink);
    exit(*code);
}

/// When it is told to end these files go, and it ends with this
pub fn ends_early(files: [&Path; 2], code: c_int) -> io::Result<()> {
    let [a, b] = files.map(c_path);
    // it is asked once
    let _ = UNFINISHED.set(([a?, b?], code));
    on(libc::SIGTERM, on_early_end);
    Ok(())
}

pub fn goes_through() {
    ignore(libc::SIGTERM);
}

/// Everybody else comes first
pub fn be_nice() {
    // SAFETY: numbers; 0 is this process. If not, it takes a little from the others
    unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 19) };
}
