use std::fs::{self, File, OpenOptions};
use std::io::BufReader;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Once;
use std::time::{Duration, Instant};

use crate::wire::{self, ToCore, ToPlugin};
use crate::{Core, Plugin, Result};

const OWN_SCORE: &str = "/proc/self/oom_score_adj";

/// The whole of a plugin's `main`.
pub fn run<P: Plugin>() -> ExitCode {
    if std::env::args().any(|a| a == "--info") {
        return match serde_json::to_string_pretty(&P::info()) {
            Ok(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e.to_string()),
        };
    }
    let done = if std::env::var_os(wire::CALLED).is_some() {
        P::called(&std::env::args().skip(1).collect::<Vec<_>>())
    } else if let Some(folder) = std::env::var_os(wire::CLEAR) {
        raise_score();
        P::clear(folder.as_ref())
    } else {
        serve::<P>()
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e.to_string()),
    }
}

/// A plugin's id, and [`run`] for it.
pub type Packed = (&'static str, fn() -> ExitCode);

/// Several plugins in one file: `<file> <id>` is that plugin. They still run apart; only the file is shared.
pub fn pack(plugins: &[Packed]) -> ExitCode {
    let id = std::env::var(wire::CALLED)
        .ok()
        .or_else(|| std::env::args().nth(1))
        .unwrap_or_default();
    match plugins.iter().find(|(name, _)| *name == id) {
        Some((_, run)) => run(),
        None => fail("no such plugin in this file"),
    }
}

/// This plugin's file, for a program that wants a file to run, as a DHCP client wants a script. When `command` is that
/// program, running the file calls [`Plugin::called`].
pub fn own_file(command: &mut Command) -> std::io::Result<PathBuf> {
    // a file with one plugin has no id, and does not look at it
    command.env(wire::CALLED, std::env::args().nth(1).unwrap_or_default());
    std::env::current_exe()
}

fn fail(why: &str) -> ExitCode {
    eprintln!("{why}");
    ExitCode::FAILURE
}

/// This program ends earlier than others when memory runs out. A score only goes up, and one that cannot goes on as it is.
fn raise_score() {
    let Ok(score) = std::env::var(wire::SCORE) else {
        return;
    };
    if let Err(e) = raise_to(&score) {
        eprintln!("out of memory, order: score {score} not set: {e}");
    }
}

fn raise_to(score: &str) -> Result<()> {
    let now: i32 = fs::read_to_string(OWN_SCORE)?.trim().parse()?;
    if now < score.parse()? {
        fs::write(OWN_SCORE, score)?;
    }
    Ok(())
}

/// The core is gone, and with it the one who took our errors: printing one would end the thread that does it.
fn errors_without_the_core() {
    static DONE: Once = Once::new();
    DONE.call_once(|| {
        let Some(file) = std::env::var_os(wire::LOG) else {
            return;
        };
        let log = OpenOptions::new().create(true).append(true).open(file);
        // nowhere is better than to a side that is closed; there is nobody to tell when even that fails
        if let Ok(to) = log.or_else(|_| OpenOptions::new().write(true).open("/dev/null")) {
            let _ = rustix::stdio::dup2_stderr(to);
        }
    });
}

fn serve<P: Plugin>() -> Result<()> {
    raise_score();
    let stream = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned()?);
    stream
        .peer_addr()
        .map_err(|_| "This is a plugin: the core starts it")?;
    // else a program that it starts would hold the core's socket too
    rustix::stdio::dup2_stdin(File::open("/dev/null")?)?;
    let mut from = BufReader::new(stream.try_clone()?);
    let mut out = wire::Out {
        stream,
        gone: false,
    };
    let Some(ToPlugin::Start {
        settings,
        network,
        folder,
    }) = wire::read(&mut from)?
    else {
        return Err("the core did not say start".into());
    };
    let (tell, told) = mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(Some(message)) = wire::read::<ToPlugin>(&mut from) {
            if tell.send(message).is_err() {
                return;
            }
        }
        // before the plugin hears of it: `tell` ends after this
        errors_without_the_core();
    });
    let to_core = wire::Out {
        stream: out.stream.try_clone()?,
        gone: false,
    };
    let mut core = Core {
        out: to_core,
        settings,
        network,
        folder,
        failed: false,
        rests: false,
    };
    let mut plugin = match P::start(&mut core) {
        Ok(plugin) => plugin,
        Err(e) => {
            out.send(&ToCore::Failed(e.to_string()));
            return Ok(());
        }
    };
    out.send(&ToCore::Started);
    turn(&mut plugin, &mut core, &told, P::info().tick);
    if core.out.gone {
        errors_without_the_core();
    }
    if let Err(e) = plugin.end() {
        out.send(&ToCore::NotGivenBack(e.to_string()));
    }
    Ok(())
}

/// Until it is told to stop, cannot go on, or the core is gone
fn turn<P: Plugin>(
    plugin: &mut P,
    core: &mut Core,
    told: &mpsc::Receiver<ToPlugin>,
    tick: Duration,
) {
    let tick = tick.max(Duration::from_millis(10));
    let (mut next_tick, mut next_alive) = (Instant::now() + tick, Instant::now());
    // of how many presses it has heard, and at which number it last said that it rests
    let (mut pressed, mut rested) = (0, None);
    while !core.out.gone && !core.failed {
        let now = Instant::now();
        if now >= next_alive {
            core.out.send(&ToCore::Alive);
            next_alive = now + wire::ALIVE;
        }
        if now >= next_tick {
            plugin.tick(core);
            next_tick = Instant::now() + tick;
        }
        if std::mem::take(&mut core.rests) && rested != Some(pressed) {
            core.out.send(&ToCore::Rest { pressed });
            rested = Some(pressed);
        }
        let wait = next_tick
            .min(next_alive)
            .saturating_duration_since(Instant::now());
        match told.recv_timeout(wait) {
            Ok(ToPlugin::Setting { key, value }) => {
                core.settings.insert(key.clone(), value);
                plugin.setting(core, &key);
            }
            Ok(ToPlugin::Network(network)) => {
                core.network = network;
                plugin.network(core);
            }
            Ok(ToPlugin::Pressed(row)) => {
                pressed += 1;
                core.rests = false;
                plugin.pressed(core, &row);
            }
            Ok(ToPlugin::Start { .. }) | Err(RecvTimeoutError::Timeout) => {}
            Ok(ToPlugin::Stop) | Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
