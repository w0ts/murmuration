//! The receiver's own way back, started as its part in DJI's interface starts it, and what the next guard has to know.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use rustix::fs::{flock, FlockOperation};

use super::decide::{Case, Note};
use super::look::{field, Known, Places, N, RECEIVERS};

/// The first word of a guard that becomes a way back.
pub const WAY_BACK: &str = "guard-way-back";
const CURRENT: &str = "vendor/tinkerglass/current";
/// Of the core for a service's programs. It would end a way back in the middle.
const MARK: &str = tg_plugin::wire::MARK;

/// It outlives the guard: `way_back()` puts it into a session of its own.
pub fn give_back(places: &Places, r: &Known) -> io::Result<Child> {
    // a receiver that is a module on /data: its program and its asset from the same folder
    let of_module = module_file(places, r.program).filter(|p| p.try_exists().unwrap_or(false));
    let is_module = of_module.is_some();
    let mods = places.root.join(CURRENT).join("mods");
    let program = of_module.unwrap_or_else(|| mods.join(r.program));
    if !program.try_exists()? {
        return Err(io::Error::new(
            ErrorKind::NotFound,
            format!("{} is not there", program.display()),
        ));
    }
    if r.source == "analog" {
        no_wish(&places.of(r, "analog.cmd"))?;
    }
    let mut command = Command::new(std::env::current_exe()?);
    command.arg(WAY_BACK).arg(program).args(r.words);
    if let Some(asset) = r.asset {
        let file = module_file(places, asset).filter(|_| is_module);
        command.arg(file.unwrap_or_else(|| mods.join(asset)));
    }
    let of_tinkerglass = std::env::vars_os()
        .map(|(k, _)| k)
        .filter(|k| k.as_encoded_bytes().starts_with(b"TG_"));
    for name in of_tinkerglass.chain([MARK.into(), "LD_PRELOAD".into()]) {
        command.env_remove(name);
    }
    command
        .env("TG_CURRENT_DIR", places.root.join(CURRENT))
        .env("TG_RUN_DIR", places.data.join(r.folder))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

/// `<name>/<rest>` in the folder of the module `name`, while that runs: a line `module <name> <version> runs` in `run/modules`, which
/// tgd writes (`tgc_installed` in tinkerglass' `tgc.c`, the same conditions).
fn module_file(places: &Places, file: &str) -> Option<PathBuf> {
    let (name, rest) = file.split_once('/')?;
    let text = fs::read_to_string(places.data.join("run/modules")).ok()?;
    let version = text.lines().find_map(|line| {
        let words: Vec<_> = line.split_ascii_whitespace().collect();
        match words[..] {
            ["module", n, version, "runs"] if n == name && is_token(version) => Some(version),
            _ => None,
        }
    })?;
    let folder = places.data.join("modules").join(name).join(version);
    Some(folder.join(rest))
}

/// No way out of the folder.
fn is_token(word: &str) -> bool {
    let fine = |c: char| c.is_ascii_alphanumeric() || "._-+".contains(c);
    !word.starts_with('.') && word.len() < 80 && word.chars().all(fine)
}

/// In the new process. Comes back only with an error.
pub fn way_back(args: &[std::ffi::OsString]) -> io::Error {
    let Some((program, words)) = args.split_first() else {
        return ErrorKind::InvalidInput.into();
    };
    if let Err(e) = rustix::process::setsid() {
        return e.into();
    }
    Command::new(program).args(words).exec()
}

/// Analog's service would serve a wish that waits, and load. The last wish counts, so this one is added.
fn no_wish(commands: &Path) -> io::Result<()> {
    if !commands.try_exists()? {
        return Ok(());
    }
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(commands.with_file_name("files.lock"))?;
    flock(&lock, FlockOperation::NonBlockingLockExclusive)?;
    // taken away meanwhile: then it is served, or was
    match OpenOptions::new().append(true).open(commands) {
        Ok(mut file) => file.write_all(b"set-mode digital\n"),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// `run/core/guard.known`: one line for each note, or a guard that is started again would try for ever.
pub struct Book(PathBuf);

impl Book {
    pub fn new(places: &Places) -> Self {
        Book(places.data.join("run/core/guard.known"))
    }

    pub fn load(&self, boot: &str, now: Duration) -> [Option<Case>; N] {
        let text = fs::read_to_string(&self.0).unwrap_or_default();
        let ours = field(&text, "boot") == Some(boot);
        std::array::from_fn(|i| {
            let (note, took_it, tries) = field(&text, RECEIVERS[i].source)
                .filter(|_| ours)
                .and_then(case)?;
            Some(Case::known(note, took_it, tries, now))
        })
    }

    pub fn keep(&self, boot: &str, cases: &[Option<Case>; N]) -> io::Result<()> {
        let lines = RECEIVERS.iter().zip(cases).filter_map(|(r, c)| {
            let c = c.as_ref()?;
            Some(format!(
                "{}={} {} {} {}\n",
                r.source,
                c.note.inode,
                c.note.at,
                u8::from(c.took_it),
                c.tries
            ))
        });
        let text = lines.fold(format!("boot={boot}\n"), |all, line| all + &line);
        let new = self.0.with_extension("new");
        let mut file = File::create(&new)?;
        file.write_all(text.as_bytes())?;
        fs::rename(new, &self.0)
    }
}

fn case(line: &str) -> Option<(Note, bool, u8)> {
    let mut words = line.split(' ');
    let note = Note {
        inode: words.next()?.parse().ok()?,
        at: words.next()?.parse().ok()?,
    };
    let took_it = words.next()? == "1";
    Some((note, took_it, words.next()?.parse().ok()?))
}
