//! A program of the goggles that we run. Each has a limit: a stop of the service may take 4 s in all, whatever hangs.

use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

pub type Done<T> = Result<T, String>;

/// `ip` and the gate's guard. They need some ms.
pub const LONGEST: Duration = Duration::from_millis(700);
pub const TOO_LONG: &str = "it took too long";
pub const STOPPED: &str = "the service stops";
/// For one that was ended by force, and for the last words of one that has ended.
const REST: Duration = Duration::from_millis(100);
const LOOK: Duration = Duration::from_millis(1);

/// What it said, or why it did not work. `is_over`: nobody needs it any more.
pub fn run(
    command: &mut Command,
    input: &str,
    limit: Duration,
    is_over: impl Fn() -> bool,
) -> Done<String> {
    let by = Instant::now() + limit;
    let piped = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = piped.spawn().map_err(|e| e.to_string())?;
    let sent = child.stdin.take().map(|to| writer(to, input.into()));
    let said = child.stdout.take().map(reader);
    let error = child.stderr.take().map(reader);
    let Some(status) = wait(&mut child, by, is_over)? else {
        end(&mut child);
        let is_late = Instant::now() >= by;
        return Err(if is_late { TOO_LONG } else { STOPPED }.into());
    };
    if !status.success() {
        return Err(last(error).unwrap_or_default().trim().into());
    }
    last(sent).ok_or("it did not read all")?;
    last(said).ok_or_else(|| "it does not end what it says".into())
}

/// `None`: it still runs.
pub fn wait(
    child: &mut Child,
    by: Instant,
    is_over: impl Fn() -> bool,
) -> Done<Option<ExitStatus>> {
    loop {
        let status = child.try_wait().map_err(|e| e.to_string())?;
        if status.is_some() || Instant::now() >= by || is_over() {
            return Ok(status);
        }
        thread::sleep(LOOK);
    }
}

/// One that hangs in the kernel does not end even then: it is left alone.
pub fn end(child: &mut Child) {
    let killed = child.kill().map_err(|e| e.to_string());
    match killed.and_then(|()| wait(child, Instant::now() + REST, || false)) {
        Ok(Some(_)) => {}
        Ok(None) => eprintln!("program {} cannot be ended", child.id()),
        Err(e) => eprintln!("program {}: {e}", child.id()),
    }
}

/// A child of the program may hold the pipe open, so nobody waits for the thread itself.
fn last(from: Option<Receiver<String>>) -> Option<String> {
    from?.recv_timeout(REST).ok()
}

fn reader(mut from: impl Read + Send + 'static) -> Receiver<String> {
    aside(move || {
        let mut all = vec![];
        from.read_to_end(&mut all)?;
        Ok(String::from_utf8_lossy(&all).into_owned())
    })
}

fn writer(mut to: impl Write + Send + 'static, input: String) -> Receiver<String> {
    aside(move || to.write_all(input.as_bytes()).map(|()| String::new()))
}

/// Nothing comes when it did not work.
fn aside(work: impl FnOnce() -> std::io::Result<String> + Send + 'static) -> Receiver<String> {
    let (tell, told) = mpsc::channel();
    thread::spawn(move || {
        if let Ok(text) = work() {
            // the other side may have given up
            tell.send(text).unwrap_or_default();
        }
    });
    told
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(text: &str, input: &str, is_over: impl Fn() -> bool) -> (Done<String>, Duration) {
        let start = Instant::now();
        let mut command = Command::new("/bin/sh");
        let limit = Duration::from_millis(400);
        let done = run(command.args(["-c", text]), input, limit, is_over);
        (done, start.elapsed())
    }

    #[test]
    fn it_says_what_the_program_said() {
        assert_eq!(sh("cat", "a\nb\n", || false).0, Ok("a\nb\n".into()));
        let bad = sh("echo no >&2; exit 2", "", || false).0;
        assert_eq!(bad, Err("no".into()));
    }

    #[test]
    fn one_that_never_ends_is_ended() {
        let (done, took) = sh("exec sleep 99", "", || false);
        assert_eq!(done, Err(TOO_LONG.into()));
        assert!(took < Duration::from_millis(700), "{took:?}");
    }

    #[test]
    fn one_that_nobody_needs_is_ended_at_once() {
        let (done, took) = sh("exec sleep 99", "", || true);
        assert_eq!(done, Err(STOPPED.into()));
        assert!(took < Duration::from_millis(300), "{took:?}");
    }

    #[test]
    fn one_that_does_not_listen_or_leaves_a_child_does_not_stop_us() {
        let much = "x".repeat(1 << 20);
        let (done, took) = sh("exec sleep 99", &much, || false);
        assert_eq!(done, Err(TOO_LONG.into()));
        assert!(took < Duration::from_millis(700), "{took:?}");
        let (done, took) = sh("sleep 2 & exit 0", "", || false);
        assert!(
            done.is_err() && took < Duration::from_millis(700),
            "{took:?}"
        );
    }
}
