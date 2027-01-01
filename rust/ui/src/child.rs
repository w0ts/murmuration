//! A program that plays a recording: started, and heard without waiting for it.

use std::ffi::CString;
use std::io;
use std::os::fd::AsFd;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::contract::PATH_CONFIG;
use crate::tg;

/// As tinkerglass's tg_oom.h has them: a page, and Home
pub const PAGE: i32 = 1000;
pub const HOME: i32 = 800;
/// What plays or makes a recording, and Home over the front camera: ends before all others while that order is off, as it is. As low as it
/// can be above DJI's programs (-1000, -950, two at 0), because the score also says how early: DJI's kernel ends those from 12 on as
/// soon as free memory and file cache are both under 64 MB, which is every day's state, and those from 1 to 5 under 8 MB. And each
/// time it prints a report that has crashed it (2026-12-29, twice in 29)
pub const FIRST: i32 = 1;
/// Only while this is there does anybody else have a place in the order
const ORDER: &str = "memory_order";

#[cfg(target_os = "android")]
fn score() -> Option<PathBuf> {
    Some("/proc/self/oom_score_adj".into())
}

/// Only the simulator has one, a file
#[cfg(not(target_os = "android"))]
fn score() -> Option<PathBuf> {
    std::env::var_os("HOME_OOM").map(PathBuf::from)
}

/// Our own place in the order in which programs end when the memory runs out. Only higher
pub fn raise(score: i32) -> io::Result<()> {
    let file = Path::new("/proc/self/oom_score_adj");
    if !file.exists() || !tg::path(&format!("{PATH_CONFIG}/{ORDER}")).exists() {
        return Ok(());
    }
    let now = std::fs::read_to_string(file)?.trim().parse::<i32>().unwrap_or(0);
    if now < score {
        std::fs::write(file, score.to_string())?;
    }
    Ok(())
}

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other)
}

/// We may start it
pub fn can_run(program: &Path) -> bool {
    // SAFETY: a C string that the function does not keep
    c_path(program).is_ok_and(|p| unsafe { libc::access(p.as_ptr(), libc::X_OK) == 0 })
}

const FIRST_TEXT: &[u8] = b"1\n";

/// Between fork and exec: only calls that are allowed there, and no memory is asked for. Only higher: the settings may have
/// it already. Where it cannot be written the program plays all the same
fn first_to_go(file: &CString) {
    let mut text = [0u8; 16];
    // SAFETY: a C string, and `text` with its size; the file is ours alone
    unsafe {
        let fd = libc::open(file.as_ptr(), libc::O_RDWR | libc::O_CLOEXEC);
        if fd < 0 {
            return;
        }
        let read = libc::read(fd, text.as_mut_ptr().cast(), text.len());
        let digits = text.iter().take(usize::try_from(read).unwrap_or(0)).take_while(|b| b.is_ascii_digit());
        let now = digits.fold(0i32, |n, b| n.saturating_mul(10).saturating_add(i32::from(b - b'0')));
        if read > 0 && now < FIRST {
            libc::pwrite(fd, FIRST_TEXT.as_ptr().cast(), FIRST_TEXT.len(), 0);
        }
        libc::close(fd);
    }
}

/// Starts it with pipes to and from it, which never make us wait. It ends first when the goggles run out of memory
pub fn start(command: &mut Command) -> io::Result<Child> {
    let file = score().map(|p| c_path(&p)).transpose()?;
    // SAFETY: what runs there is first_to_go() and one call that sets a number, see there
    unsafe {
        // it may end while we write
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
        command.pre_exec(move || {
            libc::signal(libc::SIGPIPE, libc::SIG_IGN);
            if let Some(file) = &file {
                first_to_go(file);
            }
            Ok(())
        });
    }
    let child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let quick = child.stdin.as_ref().map_or(Ok(()), without_waiting).and(child.stdout.as_ref().map_or(Ok(()), without_waiting));
    quick_or_ended(child, quick)
}

fn quick_or_ended(mut child: Child, quick: io::Result<()>) -> io::Result<Child> {
    if quick.is_err() {
        // it may have ended by itself
        let _ = child.kill();
        let _ = child.wait();
    }
    quick.map(|()| child)
}

/// Starts one that is never on without us, with our own output, or a pipe for its errors that never makes us wait. It, too, ends first when the memory runs out
pub fn start_with_us(command: &mut Command) -> io::Result<Child> {
    let file = score().map(|p| c_path(&p)).transpose()?;
    #[cfg(any(target_os = "android", target_os = "linux"))]
    let us = std::process::id();
    // SAFETY: what runs there is first_to_go() and calls that set or read a number, see there
    unsafe {
        command.pre_exec(move || {
            // Home's own would swallow it
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            #[cfg(any(target_os = "android", target_os = "linux"))]
            {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                if u32::try_from(libc::getppid()) != Ok(us) {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
            }
            if let Some(file) = &file {
                first_to_go(file);
            }
            Ok(())
        });
    }
    let child = command.stdin(Stdio::null()).spawn()?;
    let quick = child.stderr.as_ref().map_or(Ok(()), without_waiting);
    quick_or_ended(child, quick)
}

/// As tinkerglass's tg_popvideo.h has it
const PICTURE: &str = "TG_POPUP_VIDEO";

/// For a program that shows Home's page: where its frames lie when that is the video memory. It has no name, so a program can only be
/// given it at its start
pub fn give_picture(command: &mut Command) -> &mut Command {
    // SAFETY: it reads a number
    let fd = unsafe { crate::tg_ui_popup_video() };
    if fd < 0 {
        return command.env_remove(PICTURE);
    }
    // SAFETY: between fork and exec, one call that sets a flag in the child alone
    unsafe {
        command.pre_exec(move || match libc::fcntl(fd, libc::F_SETFD, 0) {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        });
    }
    command.env(PICTURE, fd.to_string())
}

/// Ends it at once
pub fn kill(pid: i32) -> io::Result<()> {
    if pid <= 1 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // SAFETY: a number and a signal
    if unsafe { libc::kill(pid, libc::SIGKILL) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Ended by force, as the kernel does it when the memory runs out
pub fn was_killed(ended: ExitStatus) -> bool {
    ended.signal() == Some(libc::SIGKILL)
}

/// There is such a process, also one that is not ours
pub fn is_there(pid: i32) -> bool {
    // SAFETY: signal 0 is sent to nobody
    let there = unsafe { libc::kill(pid, 0) } == 0;
    there || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Asks it for what this signal means to it. One that has ended already is not touched: its number is ours until it is collected
fn tell(child: &Child, signal: libc::c_int) {
    if let Ok(pid) = libc::pid_t::try_from(child.id()) {
        // SAFETY: a number and a signal
        unsafe { libc::kill(pid, signal) };
    }
}

static TOLD: AtomicBool = AtomicBool::new(false);

extern "C" fn told(_: libc::c_int) {
    TOLD.store(true, Ordering::Relaxed);
}

/// For a program that has something to put back first: from now on SIGTERM only says so, see `is_told_to_end`
pub fn ends_in_order() {
    let on_term: extern "C" fn(libc::c_int) = told;
    // SAFETY: the handler does nothing but set a flag that is there for as long as the program
    unsafe { libc::signal(libc::SIGTERM, on_term as libc::sighandler_t) };
}

pub fn is_told_to_end() -> bool {
    TOLD.load(Ordering::Relaxed)
}

/// Asks it to end
pub fn end(child: &Child) {
    tell(child, libc::SIGTERM);
}

/// Asks it to end once what it lies over has gone (mods/home/over)
pub fn end_later(child: &Child) {
    tell(child, libc::SIGUSR1);
}

/// The same, and a receiver is what lets that go
pub fn end_after_receiver(child: &Child) {
    tell(child, libc::SIGUSR2);
}

fn without_waiting(file: &impl AsFd) -> io::Result<()> {
    // SAFETY: an open file, and two calls that only read and set its flags
    let set = unsafe {
        let fd = file.as_fd().as_raw_fd();
        libc::fcntl(fd, libc::F_SETFL, libc::fcntl(fd, libc::F_GETFL) | libc::O_NONBLOCK)
    };
    if set < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_tinkerglass_has_it() {
        let header = concat!(env!("TG_SRC"), "/device/sdk/tg_oom.h");
        let header = std::fs::read_to_string(header).unwrap();
        let has = |name: &str, score: i32| header.lines().any(|l| l.trim_start().starts_with(name) && l.contains(&format!("= {score},")));
        let video = std::fs::read_to_string(concat!(env!("TG_SRC"), "/device/sdk/tg_popvideo.h")).unwrap();
        assert!(video.contains(&format!("TG_POPVIDEO_ENV \"{PICTURE}\"")));
        assert!(has("TG_OOM_PAGE", PAGE) && has("TG_OOM_HOME", HOME) && header.contains(&format!("TG_PATH_CONFIG \"/{ORDER}\"")));
    }

    /// `/sys/module/lowmemorykiller/parameters` on the goggles, measured 2026-12-28: from this score on, below so many pages of 4 kB
    const LEVELS: [(i32, u64); 4] = [(0, 1536), (1, 2048), (6, 4096), (12, 16384)];

    /// Below so much, in MB, the kernel ends one with this score
    fn ends_below(score: i32) -> u64 {
        LEVELS.iter().filter(|(from, _)| score >= *from).map(|(_, pages)| pages * 4 / 1024).max().unwrap_or(0)
    }

    /// 1000 had the front camera's program ended again and again with 62 MB free, and the kernel crashed over its own report
    #[test]
    fn it_ends_first_but_only_when_memory_is_really_short() {
        assert_eq!((FIRST, ends_below(FIRST), ends_below(PAGE)), (1, 8, 64));
        // before the highest of DJI's
        assert!(FIRST > 0);
        assert_eq!(FIRST_TEXT, format!("{FIRST}\n").as_bytes());
        let header = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../mods/home/ui/first_to_go.h")).unwrap();
        assert!(header.contains(&format!("FIRST_TO_GO = {FIRST} ")));
    }

    #[test]
    fn it_only_raises_its_score() {
        let file = std::env::temp_dir().join(format!("home-score-{}", std::process::id()));
        for (from, to) in [("-1000", "1"), ("-950", "1"), ("0", "1"), ("1", "1"), ("800", "800")] {
            std::fs::write(&file, format!("{from}\n")).unwrap();
            first_to_go(&c_path(&file).unwrap());
            assert_eq!(std::fs::read_to_string(&file).unwrap().lines().next(), Some(to), "{from}");
        }
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn what_can_be_started() {
        assert!(can_run(Path::new("/bin/sh")));
        assert!(!can_run(Path::new("/etc/hosts")) && !can_run(Path::new("/nowhere")));
    }
}
