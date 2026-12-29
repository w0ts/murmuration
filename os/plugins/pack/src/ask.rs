//! `<id> --ask`: tinkerglass starts this when a PC wants a plugin. It asks the core, and ends when the PC can go on.
//! Screen mirroring to PC is switched off and on; the PC's side then finds the new process: it looks for one that runs this file.
//! PC display is switched on and told to show the picture; there `mods/pcdisplay/bridge/owner.h` starts this.

use std::env;
use std::io::{BufRead, BufReader, Lines, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

const RUN: &str = "/data/tinkerglass/run";
/// The PC's side waits 30 s at most.
const LIMIT: Duration = Duration::from_secs(25);
/// There is no core, or it does not have the plugin: the caller may do it itself.
const NOBODY: u8 = 3;

enum No {
    Nobody(String),
    Refused(String),
}

impl From<String> for No {
    fn from(why: String) -> Self {
        No::Refused(why)
    }
}

pub fn main(id: &str, args: &[String]) -> ExitCode {
    let run = env::var_os("TG_RUN_ROOT").map_or_else(|| RUN.into(), PathBuf::from);
    let fits = fits(id).map_err(No::Refused);
    let done = fits
        .and_then(|()| Core::connect(&run))
        .and_then(|core| ask(core, id, args, &run));
    let (why, code) = match done {
        Ok(()) => return ExitCode::SUCCESS,
        Err(No::Nobody(why)) => (why, NOBODY),
        Err(No::Refused(why)) => (why, 1),
    };
    eprintln!("{id}: {why}");
    code.into()
}

/// PC display's program says which service it was made for.
#[cfg(feature = "pcdisplay")]
fn fits(id: &str) -> Result<(), String> {
    let (ours, theirs) = (
        plugin_pcdisplay::PAIR,
        env::var("TG_PAIR").unwrap_or_default(),
    );
    match id != "pcdisplay" || theirs == ours {
        true => Ok(()),
        false => Err(format!(
            "this bridge is of another version ({theirs:?}), not {ours}"
        )),
    }
}

#[cfg(not(feature = "pcdisplay"))]
fn fits(_: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(feature = "pcdisplay")]
fn ask(core: Core, id: &str, args: &[String], run: &Path) -> Result<(), No> {
    match id {
        "pcdisplay" => show(core, args, run),
        _ => off_and_on(core, id),
    }
}

/// How the PC called it does not matter to Screen mirroring to PC.
#[cfg(not(feature = "pcdisplay"))]
fn ask(core: Core, id: &str, _: &[String], _: &Path) -> Result<(), No> {
    match id {
        "pcdisplay" => Err(No::Nobody("this is not a service here".into())),
        _ => off_and_on(core, id),
    }
}

/// What the core says about one plugin.
#[derive(Default)]
struct Service {
    here: bool,
    phase: String,
    why: String,
    text: String,
    detail: String,
}

struct Core {
    stream: UnixStream,
    lines: Lines<BufReader<UnixStream>>,
    end: Instant,
    number: u32,
}

impl Core {
    fn connect(run: &Path) -> Result<Self, No> {
        let failed = |e: std::io::Error| No::Refused(e.to_string());
        let stream = UnixStream::connect(run.join("core/core.sock"))
            .map_err(|e| No::Nobody(format!("the core does not run: {e}")))?;
        stream.set_read_timeout(Some(LIMIT)).map_err(failed)?;
        let lines = BufReader::new(stream.try_clone().map_err(failed)?).lines();
        let mut core = Core {
            stream,
            lines,
            end: Instant::now() + LIMIT,
            number: 0,
        };
        match core.next()? == "tg-core\t1" {
            true => Ok(core),
            false => Err(No::Refused("another version of the core".into())),
        }
    }

    fn next(&mut self) -> Result<String, String> {
        match self.lines.next() {
            _ if Instant::now() > self.end => Err("it took too long".into()),
            Some(line) => line.map_err(|e| e.to_string()),
            None => Err("the core is gone".into()),
        }
    }

    /// Comes back with the answer. What comes before it is from before.
    fn request(&mut self, fields: &[&str]) -> Result<(), String> {
        self.number += 1;
        let number = self.number.to_string();
        writeln!(self.stream, "{number}\t{}", fields.join("\t")).map_err(|e| e.to_string())?;
        loop {
            match self.next()?.split('\t').collect::<Vec<_>>()[..] {
                ["ok", n] if n == number => return Ok(()),
                ["no", n, why] if n == number => return Err(why.into()),
                _ => {}
            }
        }
    }

    /// The next whole state.
    fn service(&mut self, id: &str) -> Result<Service, String> {
        let (mut service, mut here) = (Service::default(), false);
        loop {
            let line = self.next()?;
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["state"] => service = Service::default(),
                ["service", other, ..] => {
                    here = other == id;
                    service.here |= here;
                }
                ["phase", now] if here => service.phase = now.into(),
                ["why", why] if here => service.why = why.into(),
                ["status", _, text, detail, ..] if here => {
                    (service.text, service.detail) = (text.into(), detail.into());
                }
                ["end"] => return Ok(service),
                _ => {}
            }
        }
    }

    fn until_on(&mut self, id: &str) -> Result<(), String> {
        loop {
            let now = self.service(id)?;
            match now.phase.as_str() {
                "on" => return Ok(()),
                "failed" => return Err(now.why),
                _ => {}
            }
        }
    }
}

fn off_and_on(mut core: Core, id: &str) -> Result<(), No> {
    core.request(&["off", id])?;
    while !matches!(core.service(id)?.phase.as_str(), "off" | "failed") {}
    core.request(&["on", id])?;
    Ok(core.until_on(id)?)
}

/// Until the program of this request takes connections. A PC then finds it by its file `ready`.
#[cfg(feature = "pcdisplay")]
fn show(mut core: Core, args: &[String], run: &Path) -> Result<(), No> {
    const ID: &str = "pcdisplay";
    let request = plugin_pcdisplay::Request::new(args.iter().map(String::as_str))?;
    let first = core.service(ID)?;
    if !first.here {
        return Err(No::Nobody("this is not a service here".into()));
    }
    if first.phase != "on" {
        core.request(&["on", ID])?;
        core.until_on(ID)?;
    }
    let ready = || std::fs::read_to_string(run.join(ID).join("ready")).unwrap_or_default();
    let before = ready();
    core.request(&["press", ID, &request.to_row()])?;
    let mut began = false;
    loop {
        let now = core.service(ID)?;
        let new = ready();
        if now.phase != "on" {
            return Err(No::Refused(format!("it was switched off. {}", now.why)));
        }
        if now.text == plugin_pcdisplay::NOT_NOW || (began && now.text == plugin_pcdisplay::READY) {
            return Err(No::Refused(now.detail));
        }
        if !new.is_empty() && new != before {
            return Ok(());
        }
        began |= now.text == plugin_pcdisplay::STARTING;
    }
}
