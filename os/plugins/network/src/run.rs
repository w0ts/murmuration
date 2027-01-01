//! Runs the system's programs: short ones to their end, and those that keep the link up. All of them can be ended at any
//! moment, so that switching off never waits.

use std::io::{self, Read};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{fmt, thread};

use rustix::process::{kill_process, kill_process_group, test_kill_process_group, Pid, Signal};

const LOOK: Duration = Duration::from_millis(5);
/// See [`Stop::or_when`].
const ASK: Duration = Duration::from_millis(100);
/// Of what a program says, for the log.
const OUTPUT_MAX: usize = 4096;
/// What a pipe holds: a program that writes without pause does not keep this from its deadline.
const DRAIN_MAX: usize = 65536;
const GROUP_GONE: Duration = Duration::from_secs(1);
/// A program that is told to end is ended by force after this.
const TERM: Duration = Duration::from_millis(700);

#[derive(Debug)]
pub enum Fault {
    /// The user switched it off.
    Stopped,
    /// For the user, and more for the log.
    Failed(String, String),
    /// The same: a program that keeps the link up ended by itself. See [`crate::again`].
    Ended(String, String),
    /// The same, about the network and not the goggles: another one, or a later try, may do.
    Network(String, String),
}

pub type Done<T> = Result<T, Fault>;

impl Fault {
    pub fn new(user: &str, log: impl fmt::Display) -> Self {
        Fault::Failed(user.into(), log.to_string())
    }
    pub fn network(user: &str, log: impl fmt::Display) -> Self {
        Fault::Network(user.into(), log.to_string())
    }
}

/// The second one: of [`Stop::or_when`].
#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>, Option<Arc<AtomicBool>>);

impl Stop {
    pub fn set(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn check(&self) -> Done<()> {
        let is_set = |stop: &AtomicBool| stop.load(Ordering::Relaxed);
        if is_set(&self.0) || self.1.as_deref().is_some_and(is_set) {
            Err(Fault::Stopped)
        } else {
            Ok(())
        }
    }
    /// Runs this, and ends it as at a stop once `ends` is true; that is asked several times a second. `None`: that ended it.
    pub fn or_when<T>(
        &self,
        ends: impl Fn() -> bool + Sync,
        work: impl FnOnce(&Stop) -> Done<T>,
    ) -> Done<Option<T>> {
        let ended = Arc::new(AtomicBool::new(false));
        let stop = Stop(self.0.clone(), Some(ended.clone()));
        let is_done = AtomicBool::new(false);
        let done = thread::scope(|scope| {
            scope.spawn(|| {
                while !is_done.load(Ordering::Relaxed) {
                    if ends() {
                        return ended.store(true, Ordering::Relaxed);
                    }
                    thread::sleep(ASK);
                }
            });
            let done = work(&stop);
            is_done.store(true, Ordering::Relaxed);
            done
        });
        match done {
            Err(Fault::Stopped) if self.check().is_ok() => Ok(None),
            done => done.map(Some),
        }
    }
    pub fn nap(&self, time: Duration) -> Done<()> {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.check()?;
            thread::sleep(LOOK.max(time / 10).min(Duration::from_millis(100)));
        }
        self.check()
    }
}

/// Runs a program to its end, `longest` at most; then it is ended with all it started. What it said, or why it failed.
pub fn run(command: &mut Command, longest: Duration, stop: &Stop) -> Done<Result<String, String>> {
    run_long(command, longest, stop, OUTPUT_MAX)
}

/// The same for one that says a lot. `most`: what is kept of it, in bytes.
pub fn run_long(
    command: &mut Command,
    longest: Duration,
    stop: &Stop,
    most: usize,
) -> Done<Result<String, String>> {
    stop.check()?;
    let end = Instant::now() + longest;
    let started = start(command);
    let (mut child, mut from) = match started {
        Ok(started) => started,
        Err(e) => return Ok(Err(e.to_string())),
    };
    let mut said = vec![];
    loop {
        drain(&mut from, &mut said, most);
        let why = match child.try_wait() {
            Ok(Some(status)) => {
                drain(&mut from, &mut said, most);
                let said = String::from_utf8_lossy(&said).trim_end().to_string();
                if status.signal().is_some() {
                    end_group(&mut child);
                }
                return Ok(if status.success() {
                    Ok(said)
                } else {
                    Err(format!("{status}: {}", without_names(&said)))
                });
            }
            Ok(None) if stop.check().is_err() => Err(Fault::Stopped),
            Ok(None) if Instant::now() >= end => Ok(Err(format!("not done after {longest:?}"))),
            Ok(None) => {
                thread::sleep(LOOK);
                continue;
            }
            Err(e) => Ok(Err(e.to_string())),
        };
        end_group(&mut child);
        return why;
    }
}

/// Goes into the log, and that into a report: no line that names a Wi-Fi.
fn without_names(said: &str) -> String {
    let named = |line: &&str| !line.to_ascii_lowercase().contains("ssid");
    said.lines().filter(named).collect::<Vec<_>>().join("\n")
}

fn start(command: &mut Command) -> io::Result<(Child, io::PipeReader)> {
    let (from, to) = io::pipe()?;
    rustix::io::ioctl_fionbio(&from, true)?;
    // a group of its own: it ends with everything it started
    let child = command
        .stdin(Stdio::null())
        .stdout(to.try_clone()?)
        .stderr(to)
        .process_group(0)
        .spawn()?;
    Ok((child, from))
}

fn drain(from: &mut io::PipeReader, said: &mut Vec<u8>, most: usize) {
    let mut piece = [0; 4096];
    let mut got = 0;
    while let Ok(n @ 1..) = from.read(&mut piece) {
        said.extend_from_slice(&piece[..n.min(most - said.len())]);
        got += n;
        if got >= DRAIN_MAX {
            return;
        }
    }
}

/// Afterwards nothing of it can undo what comes next.
fn end_group(child: &mut Child) {
    let group = Pid::from_child(child);
    // an error: all of it has ended
    let _ = kill_process_group(group, Signal::KILL);
    let _ = child.wait();
    let end = Instant::now() + GROUP_GONE;
    while test_kill_process_group(group).is_ok() && Instant::now() < end {
        thread::sleep(LOOK);
    }
}

/// A program that runs as long as the link. It ends with this.
pub struct Daemon {
    pub name: &'static str,
    child: Child,
}

impl Daemon {
    pub fn start(name: &'static str, command: &mut Command) -> Done<Self> {
        // its input stays open: Android's dnsmasq takes orders there, and may not expect its end
        let command = command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let child = command
            .spawn()
            .map_err(|e| Fault::new("Wi-Fi error", format!("{name}: {e}")))?;
        Ok(Daemon { name, child })
    }

    pub fn check(&mut self) -> Done<()> {
        match self.child.try_wait() {
            Ok(None) => Ok(()),
            Ok(Some(status)) => Err(Fault::Ended(
                "Wi-Fi stopped".into(),
                format!("{} ended: {status}", self.name),
            )),
            Err(e) => Err(Fault::new("Wi-Fi stopped", format!("{}: {e}", self.name))),
        }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let end = Instant::now() + TERM;
        let told = matches!(self.child.try_wait(), Ok(None))
            && kill_process(Pid::from_child(&self.child), Signal::TERM).is_ok();
        while told && Instant::now() < end && matches!(self.child.try_wait(), Ok(None)) {
            thread::sleep(LOOK);
        }
        // it may have ended already
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOON: Duration = Duration::from_secs(10);

    #[test]
    fn work_ends_with_the_stop_or_when_something_comes() {
        let stop = Stop::default();
        let long = |stop: &Stop| stop.nap(SOON);
        let begin = Instant::now();
        assert!(matches!(stop.or_when(|| true, long), Ok(None)));
        assert!(matches!(stop.or_when(|| false, |_| Ok(7)), Ok(Some(7))));
        assert!(stop.check().is_ok(), "only that work");
        stop.set();
        assert!(matches!(stop.or_when(|| false, long), Err(Fault::Stopped)));
        assert!(begin.elapsed() < SOON / 2);
    }

    fn sh(text: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", text]);
        command
    }

    #[test]
    fn what_a_program_says_and_how_it_ends() {
        let stop = Stop::default();
        assert_eq!(
            run(&mut sh("echo one; echo two >&2"), SOON, &stop).unwrap(),
            Ok("one\ntwo".into())
        );
        let failed = run(&mut sh("echo no; exit 3"), SOON, &stop)
            .unwrap()
            .unwrap_err();
        assert!(failed.contains('3') && failed.ends_with(": no"), "{failed}");
        let named = sh("echo 'wlan0 with ssid \"Attic\"'; echo no; exit 3");
        let failed = run(&mut { named }, SOON, &stop).unwrap().unwrap_err();
        assert!(failed.ends_with(": no") && !failed.contains("Attic"));
        assert!(run(&mut Command::new("/none"), SOON, &stop)
            .unwrap()
            .is_err());
    }

    #[test]
    fn one_that_takes_too_long_ends_with_all_it_started() {
        let begin = Instant::now();
        let mark = std::env::temp_dir().join(format!("network-run-{}", std::process::id()));
        let text = format!(
            "(sleep 1; touch {}) & while :; do echo x; done",
            mark.display()
        );
        assert!(
            run(&mut sh(&text), Duration::from_millis(300), &Stop::default())
                .unwrap()
                .is_err()
        );
        assert!(begin.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(1200));
        assert!(!mark.exists());
    }

    #[test]
    fn a_stop_ends_it_at_once() {
        let stop = Stop::default();
        let other = stop.clone();
        let begin = Instant::now();
        let waits = thread::spawn(move || run(&mut sh("sleep 60"), SOON * 6, &other).is_err());
        thread::sleep(Duration::from_millis(100));
        stop.set();
        assert!(waits.join().unwrap() && begin.elapsed() < Duration::from_secs(5));
        assert!(
            run(&mut sh("true"), SOON, &stop).is_err(),
            "nothing new starts"
        );
    }

    #[test]
    fn a_daemon_ends_also_when_it_does_not_want_to() {
        let mut daemon =
            Daemon::start("sh", &mut sh("trap '' TERM; while :; do sleep 0.1; done")).unwrap();
        thread::sleep(Duration::from_millis(100));
        assert!(daemon.check().is_ok());
        let begin = Instant::now();
        drop(daemon);
        assert!(begin.elapsed() >= TERM && begin.elapsed() < TERM * 5);
        let mut short = Daemon::start("sh", &mut sh("exit 1")).unwrap();
        thread::sleep(Duration::from_millis(300));
        assert!(short.check().is_err());
    }
}
