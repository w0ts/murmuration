//! What starts by itself. At power-on: what has Auto-start, but not when it seems to have taken the goggles down the last time. At another
//! start of the core in the same power-on (a load, another version, Restart screen, plugins switched on or off): what was on before.
//! After a crash of the core or of the screen program that happens once in a power-on, and only when the core had run for a minute.
//! There is no loop: the crash is counted on the storage before anything starts, and the second one starts nothing.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{fs, io};

use serde::{Deserialize, Serialize};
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
const CRASHED: &str = "Not started: crash";
const FULL: &str = "Not started: storage full";
/// Until what could not be written is tried again
const AGAIN: Duration = Duration::from_secs(2);

/// How the services stand, for the next start of the core in the same power-on.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Now {
    boot: String,
    /// The core was told to end. Else it crashed, or runs.
    ended: bool,
    /// Of the core and the screen program, since power-on.
    crashes: u32,
    /// What tinkerglass wrote about the last crash of the screen program.
    screen: String,
    /// Those the user has on, and those of them that are not installed just now.
    on: BTreeSet<String>,
    network_off: bool,
    installed: BTreeSet<String>,
    /// Those and all that were at an earlier start of the core in this power-on.
    seen: BTreeSet<String>,
}

pub struct PowerOn {
    file: PathBuf,
    boot: String,
    since: Option<Instant>,
    waits: Option<Waits>,
    now: Now,
    now_file: PathBuf,
    /// The last one could not be written.
    unsaved: Option<Instant>,
}

/// Where it reads and writes.
pub struct Files<'a> {
    pub note: &'a Path,
    pub now: &'a Path,
    /// tinkerglass writes there why the screen program ended, and takes it away when that is healthy again.
    pub crash: &'a Path,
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
    pub fn begin(files: &Files, core: &mut Supervisor, late: Option<&Path>) -> Self {
        let boot = fs::read_to_string(BOOT).unwrap_or_default();
        let boot = boot.trim().to_string();
        let kept = fs::read(files.now).ok();
        let kept: Option<Now> = kept.and_then(|text| serde_json::from_slice(&text).ok());
        let last = fs::read_to_string(files.note).unwrap_or_default();
        let (last_boot, how) = last.trim().split_once(' ').unwrap_or_default();
        let kept = kept.filter(|k| !boot.is_empty() && k.boot == boot);
        // while the services waited for Home there was no note yet
        let is_same = !boot.is_empty() && last_boot == boot || kept.is_some();
        let how = if last_boot.is_empty() { FINE } else { how };
        let installed: BTreeSet<String> = core.view().map(|v| v.id.to_string()).collect();
        let mut this = PowerOn {
            file: files.note.into(),
            now: Now {
                boot: boot.clone(),
                screen: fs::read_to_string(files.crash).unwrap_or_default(),
                seen: installed.clone(),
                installed,
                ..Now::default()
            },
            now_file: files.now.into(),
            boot,
            since: None,
            waits: None,
            unsaved: None,
        };
        let (on, why) = if is_same {
            this.once_more(kept, how, core)
        } else {
            let lasted = how == FINE;
            let on = core.at_power_on().clone();
            let say = if lasted {
                "power-on"
            } else {
                "power-on, and the last one did not last"
            };
            eprintln!("start: {say}");
            (on, (!lasted).then_some(WHY))
        };
        this.now.on = on.clone();
        this.log(&on, why, core, is_same);
        // first the count, then the starts
        if !this.save() {
            core.not_started(&on, why.unwrap_or(FULL));
            return this;
        }
        let there = core.view().any(|v| on.contains(v.id));
        if why.is_some() || !there {
            core.not_started(&on, why.unwrap_or_default());
            this.note(FINE);
        } else {
            core.queue(&on);
            if let Some(run) = late {
                this.waits = Some(Waits::new(run));
            } else {
                this.start(core);
            }
        }
        this
    }

    /// Another start in the same power-on: which of them, and why not
    fn once_more(
        &mut self,
        kept: Option<Now>,
        how: &str,
        core: &mut Supervisor,
    ) -> (BTreeSet<String>, Option<&'static str>) {
        let auto = core.at_power_on();
        let Some(kept) = kept else {
            // a version from before this file ran until now
            let crashed = how != FINE;
            self.now.crashes = crashed.into();
            eprintln!("start: again in this power-on, what was on is not known: Auto-start counts");
            return (auto.clone(), crashed.then_some(CRASHED));
        };
        let screen = !self.now.screen.is_empty() && self.now.screen != kept.screen;
        let crashed = !kept.ended || screen;
        self.now.crashes = kept.crashes + u32::from(crashed);
        let mut on = kept.on;
        if core.was_damaged() {
            // who had what on is of before, too
            on = auto.clone();
        }
        // one that was not installed until now
        let new = |id: &&String| !kept.seen.contains(*id);
        on.extend(auto.iter().filter(new).cloned());
        self.now.seen.extend(kept.seen);
        let once = kept.crashes == 0 && how == FINE;
        let what = match (kept.ended, screen) {
            (false, _) => "after a crash of the services",
            (true, true) => "after a crash of the screen",
            (true, false) => "after an end in good order",
        };
        eprintln!("start: again in this power-on, {what}");
        core.were_off(&on, kept.network_off);
        self.now.network_off = kept.network_off;
        (on, (crashed && !once).then_some(CRASHED))
    }

    fn log(&self, on: &BTreeSet<String>, why: Option<&str>, core: &Supervisor, again: bool) {
        let list = |all: Vec<&str>| {
            if all.is_empty() {
                "none".to_string()
            } else {
                all.join(", ")
            }
        };
        let (starts, off): (Vec<_>, Vec<_>) = core
            .view()
            .filter(|v| v.info.follows.is_empty())
            .map(|v| v.id)
            .partition(|id| on.contains(*id));
        match why {
            Some(why) => eprintln!("does not start: {} ({why})", list(starts)),
            None => eprintln!("starts: {}", list(starts)),
        }
        eprintln!("was off, stays off: {}", list(off));
        let gone = on.iter().filter(|id| !self.now.installed.contains(*id));
        let gone: Vec<_> = gone.map(String::as_str).collect();
        // at power-on it may be of a version long gone
        if again && !gone.is_empty() {
            eprintln!("on, but not installed: {}", list(gone));
        }
    }

    fn start(&mut self, core: &mut Supervisor) {
        if self.note("trying") {
            self.since = Some(Instant::now());
            core.start_queued();
        } else {
            let on = self.now.on.clone();
            core.not_started(&on, FULL);
        }
    }

    /// What the user has on now is written when it changes.
    fn follow(&mut self, core: &Supervisor) {
        if self.unsaved.is_some_and(|at| at.elapsed() < AGAIN) {
            return;
        }
        let installed = |id: &&String| self.now.installed.contains(*id);
        let is_same = core
            .wanted()
            .eq(self.now.on.iter().filter(installed).map(String::as_str));
        if is_same && core.is_network_off() == self.now.network_off && self.unsaved.is_none() {
            return;
        }
        self.take(core);
        self.save();
    }

    fn take(&mut self, core: &Supervisor) {
        let installed = &self.now.installed;
        self.now.on.retain(|id| !installed.contains(id));
        self.now.on.extend(core.wanted().map(String::from));
        self.now.network_off = core.is_network_off();
    }

    /// The core was told to end. Before the services stop: they are on until then.
    pub fn ending(&mut self, core: &Supervisor) {
        self.take(core);
        self.now.ended = true;
        self.save();
    }

    fn save(&mut self) -> bool {
        let kept = serde_json::to_string(&self.now)
            .map_err(io::Error::from)
            .and_then(|text| {
                spare::save(&self.now_file, text.len(), || write(&self.now_file, &text))
            });
        if let (Err(e), None) = (&kept, self.unsaved) {
            eprintln!("{}: {e}", self.now_file.display());
        }
        self.unsaved = kept.is_err().then(Instant::now);
        kept.is_ok()
    }

    pub fn step(&mut self, core: &mut Supervisor) {
        self.follow(core);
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
