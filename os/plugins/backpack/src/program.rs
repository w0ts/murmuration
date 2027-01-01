//! The part's program: it runs as long as this holds it. Ended in order it gives the Wi-Fi back itself; after an end by force its
//! own command does.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};
use std::{fs, thread};

use rustix::process::{kill_process, Pid, Signal};

/// It unloads the changed driver and loads DJI's. The core waits 20 s for us.
const ENDS_IN: Duration = Duration::from_secs(13);
const DOWN_IN: Duration = Duration::from_secs(4);
const LOOK: Duration = Duration::from_millis(20);
/// Its exit code for "the Wi-Fi is not given back".
const NOT_BACK: i32 = 3;
const LINES: usize = 256;

#[derive(Clone)]
pub struct Files {
    pub program: PathBuf,
    /// Its lock, its log. What is in `run` goes into tinkerglass's report.
    pub run: PathBuf,
    /// The bind phrase is in here while it runs.
    pub data: PathBuf,
}

impl Files {
    pub fn settings(&self) -> PathBuf {
        self.data.join("settings")
    }

    fn command(&self, what: &str) -> Command {
        let mut command = Command::new(&self.program);
        command
            .arg(what)
            .env("TG_RUN_DIR", &self.run)
            .env("TG_DATA_DIR", &self.data)
            .env("TG_CONFIG_FILE", self.settings())
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// After a run that did not end in order: DJI's driver back, no phrase left.
    pub fn clear_up(&self) -> Result<(), String> {
        // the second is there when the power went while it was written
        let phrase = remove(&self.settings()).and(remove(&self.settings().with_extension("new")));
        if self.program.exists() {
            let child = self.command("down").stdout(Stdio::null()).spawn();
            let mut child = child.map_err(|e| format!("down: {e}"))?;
            match wait(&mut child, DOWN_IN) {
                None => return Err("down: takes too long".into()),
                Some(status) if status.code() == Some(NOT_BACK) => {
                    return Err("down: the Wi-Fi is not given back".into())
                }
                Some(_) => {}
            }
        }
        phrase
    }
}

pub fn remove(file: &Path) -> Result<(), String> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("settings file: {e}")),
        _ => Ok(()),
    }
}

fn wait(child: &mut Child, longest: Duration) -> Option<ExitStatus> {
    let end = Instant::now() + longest;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status);
        }
        if Instant::now() >= end {
            return None;
        }
        thread::sleep(LOOK);
    }
}

pub struct Program {
    files: Files,
    child: Child,
    lines: Receiver<String>,
}

#[derive(Debug, PartialEq)]
pub enum Next {
    Line(String),
    Nothing,
    /// It has ended without being told to.
    Ended,
}

impl Program {
    /// Its end follows the end of the thread that calls this.
    pub fn start(files: Files) -> Result<Self, String> {
        let child = files.command("serve").stdout(Stdio::piped()).spawn();
        let mut child = child.map_err(|e| format!("Start failed: {e}"))?;
        let (tell, lines) = mpsc::sync_channel(LINES);
        if let Some(out) = child.stdout.take() {
            thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if tell.send(line).is_err() {
                        return;
                    }
                }
            });
        }
        Ok(Program {
            files,
            child,
            lines,
        })
    }

    pub fn next(&self) -> Next {
        match self.lines.try_recv() {
            Ok(line) => Next::Line(line),
            Err(TryRecvError::Empty) => Next::Nothing,
            Err(TryRecvError::Disconnected) => Next::Ended,
        }
    }

    fn signal(&self, signal: Signal) {
        if let Some(pid) = i32::try_from(self.child.id()).ok().and_then(Pid::from_raw) {
            if let Err(e) = kill_process(pid, signal) {
                eprintln!("a signal to the program: {e}");
            }
        }
    }

    pub fn recenter(&mut self) {
        // a number that was collected may belong to another program by now
        if matches!(self.child.try_wait(), Ok(None)) {
            self.signal(Signal::USR1);
        }
    }

    /// `Err`: the Wi-Fi is not as it was.
    pub fn end(mut self) -> Result<(), String> {
        // nobody reads any more, and the program does not wait for a reader
        if matches!(self.child.try_wait(), Ok(None)) {
            self.signal(Signal::TERM);
        }
        let status = wait(&mut self.child, ENDS_IN);
        if status.is_none() {
            self.child
                .kill()
                .and_then(|()| self.child.wait())
                .map_err(|e| format!("Stop failed: {e}"))?;
        }
        let in_order = status.is_some_and(|s| s.code().is_some());
        let rest = if in_order {
            remove(&self.files.settings())
        } else {
            self.files.clear_up()
        };
        if status.is_some_and(|s| s.code() == Some(NOT_BACK)) {
            return Err("the program could not give the Wi-Fi back".into());
        }
        rest
    }
}
