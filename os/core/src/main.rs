//! The program tinkerglass starts, and starts again when it ends. `tinkerglass_core [root]`: another root is for tests and the
//! simulator. The plugins are beside it: `tinkerglass_plugins`, and `../assets/<id>.json` for each.

mod log;
mod power_on;

use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{env, fs, io, thread};

use rustix::fs::{flock, FlockOperation};
use tg_core::channel::Channel;
use tg_core::guard::{self, Keeper};
use tg_core::{
    old_network, product, GogglesName, Limits, Memory, MemoryWatch, Needs, Places, Supervisor,
};
use tg_sys::spare;

use power_on::{Files, PowerOn};

const HOME: &str = "data/tinkerglass";
const TURN: Duration = Duration::from_millis(50);
/// Until what could not be written is tried again
const AGAIN: Duration = Duration::from_secs(2);
/// Between two looks at the memory, and at the room that is kept back for the settings. The first one comes when the start is over
const SPARE: Duration = Duration::from_secs(60);
/// The longest stop of a service is Network's, 3.5 s: a question to hostapd without an answer (1 s), hostapd and dnsmasq that
/// ignore their end (0.7 s each), and the interface given back (2 x 0.5 s). tinkerglass ends us after 5 s; the second between
/// is for noticing the signal and for ending by force what is left.
const SHUT_DOWN: Duration = Duration::from_secs(4);

fn main() -> ExitCode {
    if let Some(code) = guard::run(&env::args_os().skip(1).collect::<Vec<_>>()) {
        return code;
    }
    let root = env::args_os().nth(1).unwrap_or_else(|| "/".into());
    let home = Path::new(&root).join(HOME);
    let log = home.join("log/tinkerglass.log");
    if let Err(e) = log::here(&log) {
        eprintln!("{}: {e}", log.display());
    }
    match run(Path::new(&root), &home, log) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            log::finish();
            ExitCode::FAILURE
        }
    }
}

fn run(root: &Path, home: &Path, log: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let end = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT] {
        signal_hook::flag::register(signal, end.clone())?;
    }
    let (own_run, data) = (home.join("run/core"), home.join("data/core"));
    folder(&own_run)?;
    if let Err(e) = folder(&data) {
        eprintln!("{}: {e}", data.display());
    }
    let lock = fs::File::create(own_run.join("core.lock"))?;
    flock(&lock, FlockOperation::NonBlockingLockExclusive)
        .map_err(|e| format!("another core is running ({e})"))?;

    let mut core = Supervisor::open(places(home, &data, log)?, Limits::default())?;
    core.watch_memory(Memory::new(home));
    core.watch_needs(Needs::new(root));
    let mut new = core.is_new();
    if new {
        match begin(&mut core, home, &data) {
            Ok(()) => new = false,
            Err(e) => eprintln!("nothing can be saved yet: {e}"),
        }
    }
    let mut tried = Instant::now();
    let mut spared = Instant::now();
    let product = product::line(&env::current_exe()?);
    let mut channel = Channel::open(&own_run.join("core.sock"))?.introduced(&product);
    let run = home.join("run");
    let late = power_on::fast(&home.join("config/home.conf")).then_some(run.as_path());
    let files = Files {
        note: &data.join("power_on"),
        now: &data.join("now.json"),
        crash: &home.join("state/last_crash"),
    };
    // what starts by itself is in the choices, so it waits until they can be read
    let mut power_on = (!core.is_unreadable()).then(|| PowerOn::begin(&files, &mut core, late));
    let mut keeper = Keeper::new(root, home);
    let mut goggles_name = GogglesName::new(&data);
    let mut memory = MemoryWatch::new(root);
    eprintln!("ready: {} services", core.view().count());

    let mut changed = true;
    while !end.load(Ordering::Relaxed) {
        if new && tried.elapsed() >= AGAIN {
            new = begin(&mut core, home, &data).is_err();
            tried = Instant::now();
        }
        if spared.elapsed() >= SPARE {
            if let Err(e) = spare::keep(home) {
                eprintln!("no room is kept back for the settings: {e}");
            }
            memory.look().iter().for_each(|line| eprintln!("{line}"));
            spared = Instant::now();
        }
        channel.step(&mut core, changed);
        if !core.is_unreadable() {
            power_on
                .get_or_insert_with(|| PowerOn::begin(&files, &mut core, late))
                .step(&mut core);
            goggles_name.step(&core);
        }
        keeper.step();
        thread::sleep(TURN);
        changed = core.step();
    }
    if let Some(power_on) = &mut power_on {
        power_on.ending(&core);
    }
    core.shut_down(SHUT_DOWN);
    if let Some(mut power_on) = power_on {
        power_on.fine();
    }
    eprintln!("stopped");
    log::finish();
    Ok(())
}

/// Only we get in
fn folder(path: &Path) -> io::Result<()> {
    let mut folder = fs::DirBuilder::new();
    folder.recursive(true).mode(0o700);
    spare::save(path, 0, || folder.create(path))
}

/// The first start: it is noted that we were here, and the old settings are taken over. With a full storage neither can be; then
/// all runs with the defaults until there is room.
fn begin(core: &mut Supervisor, home: &Path, data: &Path) -> io::Result<()> {
    folder(data)?;
    core.keep_all()?;
    old_network::take(core, &home.join("config/network.conf"));
    Ok(())
}

fn places(home: &Path, data: &Path, log: PathBuf) -> io::Result<Places> {
    let bin = env::current_exe()?;
    let bin = bin.parent().unwrap_or(Path::new("/"));
    Ok(Places {
        plugins: bin.with_file_name("assets"),
        pack: bin.join("tinkerglass_plugins"),
        choices: data.join("choices.json"),
        folders: home.join("run"),
        errors: Some(log),
    })
}
