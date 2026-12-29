//! What starts at power-on starts once: not again after a crash of the core, and not when it seems to have taken the
//! goggles down the last time.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{fs, io};

use tg_core::Supervisor;
use tg_sys::spare;

/// New at every start of the system; a Mac has none, and there every start of the core counts.
const BOOT: &str = "/proc/sys/kernel/random/boot_id";
/// On for this long: it was not that.
const PROOF: Duration = Duration::from_secs(60);
const FINE: &str = "fine";
/// Of Home's settings: `start_fast=1`
const FAST: &str = "start_fast";
/// core.display writes it when it asks for Home, or decides that Home does not come
const HOME_ASKED: &str = "display/at_start";
/// Home's first picture took 0.6 s in the logs
const HOME_DRAWS: Duration = Duration::from_secs(1);
/// Home comes about 9 s after the core. Without Home at start, or in trouble, they start then
const LATEST: Duration = Duration::from_secs(15);
const WHY: &str = "Not started: power loss after the last start";

pub struct PowerOn {
    file: PathBuf,
    boot: String,
    since: Option<Instant>,
    waits: Option<Waits>,
}

/// With `start_fast` the services leave the processor and the storage to DJI's screen and to Home while these start.
struct Waits {
    began: Instant,
    mark: PathBuf,
    asked: Option<Instant>,
}

impl Waits {
    fn new(run: &Path) -> Self {
        Waits {
            began: Instant::now(),
            mark: run.join(HOME_ASKED),
            asked: None,
        }
    }
    fn over(&mut self, boot: &str) -> bool {
        if self.asked.is_none() && asked_in(&self.mark, boot) {
            self.asked = Some(Instant::now());
        }
        self.began.elapsed() >= LATEST || self.asked.is_some_and(|at| at.elapsed() >= HOME_DRAWS)
    }
}

/// The file has the number of the system start, a space and tgd's pid. An older start's word does not count.
fn asked_in(mark: &Path, boot: &str) -> bool {
    let text = fs::read_to_string(mark).unwrap_or_default();
    text.split_once(' ').is_some_and(|(of, _)| of == boot)
}

/// Whether the user wants the faster start
pub fn fast(home_settings: &Path) -> bool {
    let text = fs::read_to_string(home_settings).unwrap_or_default();
    let mut lines = text.lines().filter_map(|l| l.split_once('='));
    lines.any(|(key, value)| key.trim() == FAST && value.trim() == "1")
}

impl PowerOn {
    /// `late`: the folder run/, when the services wait for Home
    pub fn begin(file: &Path, core: &mut Supervisor, late: Option<&Path>) -> Self {
        let boot = fs::read_to_string(BOOT).unwrap_or_default();
        let mut this = PowerOn {
            file: file.into(),
            boot: boot.trim().into(),
            since: None,
            waits: None,
        };
        let last = fs::read_to_string(file).unwrap_or_default();
        let (last_boot, how) = last.trim().split_once(' ').unwrap_or_default();
        if !this.boot.is_empty() && last_boot == this.boot {
            return this;
        }
        if !core.view().any(|v| v.at_power_on) {
            this.note(FINE);
        } else if !last_boot.is_empty() && how != FINE {
            eprintln!("nothing starts by itself: the last power-on did not last");
            core.no_power_on(WHY);
            this.note(FINE);
        } else if let Some(run) = late {
            this.waits = Some(Waits::new(run));
        } else {
            this.start(core);
        }
        this
    }

    fn start(&mut self, core: &mut Supervisor) {
        if self.note("trying") {
            self.since = Some(Instant::now());
            core.power_on();
        }
    }

    pub fn step(&mut self, core: &mut Supervisor) {
        if self.waits.as_mut().is_some_and(|w| w.over(&self.boot)) {
            self.waits = None;
            eprintln!("what starts at power-on starts now");
            self.start(core);
        }
        if self.since.is_some_and(|since| since.elapsed() >= PROOF) {
            self.fine();
        }
    }

    /// Also at an orderly end
    pub fn fine(&mut self) {
        if self.since.take().is_some() {
            self.note(FINE);
        }
    }

    /// Without the note there is no protection, and then nothing starts.
    fn note(&self, how: &str) -> bool {
        let text = format!("{} {how}\n", self.boot);
        let kept = spare::save(&self.file, text.len(), || write(&self.file, &text));
        if let Err(e) = &kept {
            eprintln!("{}: {e}", self.file.display());
        }
        kept.is_ok()
    }
}

fn write(file: &Path, text: &str) -> io::Result<()> {
    let part = file.with_extension("new");
    fs::write(&part, text)?;
    fs::File::open(&part)?.sync_all()?;
    fs::rename(&part, file)?;
    match file.parent() {
        Some(folder) => fs::File::open(folder)?.sync_all(),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tg-power-on-{name}-{}", std::process::id()));
        fs::create_dir_all(dir.join("display")).unwrap();
        dir
    }

    #[test]
    fn only_a_one_is_fast() {
        let dir = folder("fast");
        let file = dir.join("home.conf");
        assert!(!fast(&file), "no file");
        for (text, wanted) in [
            ("", false),
            ("start_fast=0\n", false),
            ("start_fast=\n", false),
            ("not_start_fast=1\n", false),
            ("at_start=0\nstart_fast=1\n", true),
        ] {
            fs::write(&file, text).unwrap();
            assert_eq!(fast(&file), wanted, "{text:?}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn home_was_asked_for_only_in_this_start_of_the_system() {
        let dir = folder("asked");
        let mark = dir.join(HOME_ASKED);
        assert!(!asked_in(&mark, "new"));
        for (text, wanted) in [
            ("old 7\n", false),
            ("newer 7\n", false),
            ("new", false),
            ("new 7\n", true),
        ] {
            fs::write(&mark, text).unwrap();
            assert_eq!(asked_in(&mark, "new"), wanted, "{text:?}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn it_waits_for_homes_picture_and_never_for_ever() {
        let dir = folder("waits");
        let ago = |s| Instant::now().checked_sub(Duration::from_secs(s)).unwrap();
        let mut waits = Waits::new(&dir);
        assert!(!waits.over("new"));
        fs::write(dir.join(HOME_ASKED), "new 7\n").unwrap();
        assert!(!waits.over("new"), "asked for just now");
        waits.asked = Some(ago(1));
        assert!(waits.over("new"));
        let mut nobody = Waits::new(Path::new("/nowhere"));
        nobody.began = ago(14);
        assert!(!nobody.over("new"));
        nobody.began = ago(15);
        assert!(nobody.over("new"));
        fs::remove_dir_all(dir).unwrap();
    }
}
