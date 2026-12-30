//! The programs a plugin started. They end with it, also those that went to the background.

use std::ffi::OsString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use std::{fs, io, thread};

use rustix::process::{getpid, kill_process, Pid, Signal};
use tg_plugin::wire::MARK;

const PROC: &str = "/proc";
/// A program may start another one just before it is ended, so it takes a few looks.
const LOOKS: u32 = 20;
const LATER: Duration = Duration::from_millis(500);
const BETWEEN_LOOKS: Duration = Duration::from_millis(5);
/// While a program becomes another one (`exec`), its environment and its arguments read as empty or are cut off. That is short,
/// unless it has to wait for a processor just then.
const READS: u32 = 500;
/// One that has arguments and so often no environment has none.
const HAS_NONE: u32 = 5;
const BETWEEN_READS: Duration = Duration::from_micros(200);

/// The value of [`MARK`] for a plugin of the core with these folders: no other core and no other plugin has the same.
pub fn mark(folders: &Path, id: &str) -> OsString {
    fs::canonicalize(folders)
        .unwrap_or_else(|_| folders.into())
        .join(id)
        .into()
}

/// Ends every program with this mark, however far it went from the plugin that started it.
pub fn end(mark: &OsString) {
    let mut wanted = [MARK.as_bytes(), b"="].concat();
    wanted.extend_from_slice(mark.as_bytes());
    for _ in 0..LOOKS {
        let found = marked(&wanted);
        if found.is_empty() {
            return;
        }
        for pid in found {
            if let Err(e) = kill_process(pid, Signal::KILL) {
                eprintln!("{}: program {}: {e}", mark.display(), pid.as_raw_nonzero());
            }
        }
        thread::sleep(BETWEEN_LOOKS);
    }
    eprintln!("{}: a program of it does not end", mark.display());
}

/// The same for one that has heard by itself that its core is gone, and may take so long to give everything back. `None`: there is none.
pub fn end_later(mark: &OsString, longest: Duration) -> Option<JoinHandle<()>> {
    let wanted = [MARK.as_bytes(), b"=", mark.as_bytes()].concat();
    if marked(&wanted).is_empty() {
        return None;
    }
    let (own, by) = (mark.clone(), Instant::now() + longest);
    let waits = move || {
        while Instant::now() < by && !marked(&wanted).is_empty() {
            thread::sleep(LATER);
        }
        end(&own);
    };
    match thread::Builder::new().spawn(waits) {
        Ok(thread) => Some(thread),
        Err(e) => {
            eprintln!("{}: ended at once: {e}", mark.display());
            end(mark);
            None
        }
    }
}

/// Nothing where there is no `/proc`: there only the plugin's own group ends with it.
fn marked(wanted: &[u8]) -> Vec<Pid> {
    let all = match fs::read_dir(PROC) {
        Ok(all) => all,
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                eprintln!("{PROC}: {e}");
            }
            return vec![];
        }
    };
    let pids = all
        .flatten()
        .filter_map(|p| p.file_name().to_str()?.parse().ok())
        .filter_map(Pid::from_raw);
    pids.filter(|pid| *pid != getpid() && has(*pid, wanted))
        .collect()
}

fn has(pid: Pid, wanted: &[u8]) -> bool {
    let all = environment(&Path::new(PROC).join(pid.as_raw_nonzero().to_string()));
    all.split(|b| *b == 0).any(|one| one == wanted)
}

/// One that is gone meanwhile has nothing.
fn environment(process: &Path) -> Vec<u8> {
    let read = |file| fs::read(process.join(file)).unwrap_or_default();
    let mut none = 0;
    for _ in 0..READS {
        let all = read("environ");
        if !all.is_empty() && all == read("environ") {
            return all;
        }
        // what has no file is a part of the system, or has ended; in the middle of `exec` it may also be refused
        let file = fs::read_link(process.join("exe"));
        if file.is_err_and(|e| e.kind() != io::ErrorKind::PermissionDenied) {
            break;
        }
        none += u32::from(all.is_empty() && !read("cmdline").is_empty());
        if none == HAS_NONE {
            break;
        }
        thread::sleep(BETWEEN_READS);
    }
    vec![]
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(target_os = "linux")]
    fn one_that_ends_slowly_is_not_killed_and_one_that_never_ends_is() {
        use std::time::{Duration, Instant};
        let begin = |name: &str, seconds: &str| {
            let mark = super::mark("/nowhere".as_ref(), name);
            let mut program = std::process::Command::new("sleep");
            let program = program.arg(seconds).env(super::MARK, &mark).spawn();
            (mark, program.unwrap())
        };
        assert!(super::end_later(&"/nowhere/none".into(), Duration::ZERO).is_none());
        for (seconds, in_order) in [("2", true), ("60", false)] {
            let (mark, mut program) = begin(&format!("slow-{seconds}"), seconds);
            let begun = Instant::now();
            let thread = super::end_later(&mark, Duration::from_secs(4)).unwrap();
            assert_eq!(program.wait().unwrap().success(), in_order);
            thread.join().unwrap();
            assert!(begun.elapsed() < Duration::from_secs(8));
        }
    }

    /// Each program becomes the next one, so many looks meet one that is just doing so.
    #[test]
    #[cfg(target_os = "linux")]
    fn one_that_becomes_another_is_found() {
        let next = r#"[ "$0" = 0 ] && exec sleep 60; exec sh -c "$1" $(($0 - 1)) "$1""#;
        for round in 0..40 {
            let mark = super::mark("/nowhere".as_ref(), &format!("becomes-{round}"));
            let mut program = std::process::Command::new("sh")
                .args(["-c", next, "200", next])
                .env(super::MARK, &mark)
                .spawn()
                .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(5));
            super::end(&mark);
            std::thread::sleep(std::time::Duration::from_millis(20));
            let ended = program.try_wait().unwrap();
            program.kill().unwrap();
            program.wait().unwrap();
            assert!(ended.is_some(), "round {round}");
        }
    }
}
