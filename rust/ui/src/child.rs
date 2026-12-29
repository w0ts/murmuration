//! A program that plays a recording: started, and heard without waiting for it.

use std::ffi::CString;
use std::io;
use std::os::fd::AsFd;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::contract::PATH_CONFIG;
use crate::tg;

/// As tinkerglass's tg_oom.h has them: a page, and Home
pub const PAGE: i32 = 1000;
pub const HOME: i32 = 800;
/// Only while this is there does anybody but a page have a place in the order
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
        if read > 0 && now < PAGE {
            libc::pwrite(fd, b"1000".as_ptr().cast(), 4, 0);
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
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let quick = child.stdin.as_ref().map_or(Ok(()), without_waiting).and(child.stdout.as_ref().map_or(Ok(()), without_waiting));
    if quick.is_err() {
        // it may have ended by itself
        let _ = child.kill();
        let _ = child.wait();
    }
    quick.map(|()| child)
}

/// Starts one that is never on without us, with our own output. It, too, ends first when the memory runs out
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
    command.stdin(Stdio::null()).spawn()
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

/// Asks it to end
pub fn end(child: &Child) {
    tell(child, libc::SIGTERM);
}

/// Asks it to end once what it lies over has gone (mods/home/over)
pub fn end_later(child: &Child) {
    tell(child, libc::SIGUSR1);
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
        assert!(has("TG_OOM_PAGE", PAGE) && has("TG_OOM_HOME", HOME) && header.contains(&format!("TG_PATH_CONFIG \"/{ORDER}\"")));
    }

    #[test]
    fn what_can_be_started() {
        assert!(can_run(Path::new("/bin/sh")));
        assert!(!can_run(Path::new("/etc/hosts")) && !can_run(Path::new("/nowhere")));
    }
}
