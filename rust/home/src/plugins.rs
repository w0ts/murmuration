//! Settings, General, Plugins: On/Off for each plugin that has a folder of its own on /data (tgd/modules.h).
//!
//! tgd starts those that the file `set` names. `known`, beside it, names every one that is there: tgd does not read it. So one that is off,
//! or that tgd has taken out of the set after a failed start, can be switched on again. It is written first: a break between the two leaves
//! the plugins as they were. What is chosen counts from the next start; a set that fails falls back to the last good one, as ever.
//!
//! What always.txt names is part of Murmuration itself: it has no row here and is never switched off. A version before this one could do
//! that: such a one comes back into the set when Home starts, or with the next change. Only when it is whole and has all that it needs, and
//! once for each version of it (`brought`, beside the set): tgd may take it out again after a failed start. Status tells of one that does
//! not run.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use home_ui::contract::{PATH_DATA_ROOT, PATH_RUN, PATH_STATE};
use home_ui::{tg, Key};
use sha2::{Digest, Sha256};

use crate::home::{Home, Wish};
use crate::kit::WARN;
use crate::notes;
use crate::parts::name_of;
use crate::power::Do;
use crate::rows::{Page, Row};

/// As tgd: SET_MAX, less its end
const SET_MOST: u64 = 8191;
const LIST_MOST: u64 = 65_535;
const HEAD: &str = "tinkerglass-set 1";
const ALWAYS: &str = include_str!("always.txt");
const ALWAYS_WORD: &str = "Always included";
/// The network and the web page
pub const SERVICES: &str = "screencast";
/// What others need is loaded first
const FIRST: [&str; 3] = ["core", "home", SERVICES];
/// Shorter than their authors' names, or none of a part
const NAMES: [(&str, &str); 6] = [
    ("core", "Core"),
    ("home", "Home"),
    (SERVICES, "Network and web page"),
    ("listener", "Drone search"),
    ("backpack", "ELRS Backpack"),
    ("realview_wide", "Camera view"),
];
const DAMAGED: &str = "List damaged. Repair from computer";
/// Beside the set, in its form: those that came back by themselves
const BROUGHT: &str = "brought";
const APPLY: i32 = 1;
const PLUGIN: i32 = 10;

/// A line of the set: `module <name> v<version>-<id> <SHA-256 of its list>`
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    name: String,
    folder: String,
    sha: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Offer {
    name: String,
    oldest: u32,
    newest: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Plugin {
    line: Line,
    name: String,
    on: bool,
    /// Its files are there
    is_there: bool,
    needs: Vec<(String, u32)>,
    offers: Vec<Offer>,
}

/// Those of these goggles. Empty: a version with its parts inside, or a set that cannot be read
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plugins {
    list: Vec<Plugin>,
    /// All of them, in the order in which they are loaded
    order: Vec<Line>,
    base: Vec<Offer>,
    /// `set` and `known` as they were read: others meanwhile are not written over
    set: String,
    known: Option<String>,
    /// `known` is there and cannot be read: written anew it would forget those that are off
    is_damaged: bool,
    /// What this start took: name and folder, and whether it runs
    ran: Vec<(String, String, bool)>,
    /// This start took the last good set instead of the chosen one
    fell_back: bool,
}

fn always() -> impl Iterator<Item = &'static str> {
    ALWAYS.lines().filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// One that is always included and does not run
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    /// Its place in always.txt
    pub nth: usize,
    pub name: String,
    pub word: &'static str,
    /// Nothing is wrong: the next start has it
    pub comes: bool,
}

fn is_token(text: &str) -> bool {
    let fine = |c: char| c.is_ascii_alphanumeric() || "._-+".contains(c);
    !text.is_empty() && !text.starts_with(['.', '-', '+']) && text.chars().all(fine)
}

/// `None`: it is not whole
fn lines_of(text: &str) -> Option<Vec<Line>> {
    let body = text.strip_prefix(HEAD)?.strip_prefix('\n')?.strip_suffix("end\n")?;
    let mut all: Vec<Line> = Vec::new();
    for line in body.lines() {
        let words: Vec<_> = line.split(' ').collect();
        let ["module", name, folder, sha] = words[..] else { return None };
        let is_sha = sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit());
        if !is_token(name) || !is_token(folder) || !folder.starts_with('v') || !is_sha || all.iter().any(|l| l.name == name) {
            return None;
        }
        all.push(Line { name: name.into(), folder: folder.into(), sha: sha.into() });
    }
    Some(all)
}

fn text_of<'l>(lines: impl IntoIterator<Item = &'l Line>) -> String {
    let body: String = lines.into_iter().map(|l| format!("module {} {} {}\n", l.name, l.folder, l.sha)).collect();
    format!("{HEAD}\n{body}end\n")
}

fn offers_of(text: &str) -> Vec<Offer> {
    let offer = |line: &str| {
        let words: Vec<_> = line.split(' ').collect();
        let ["offers", name, oldest, newest] = words[..] else { return None };
        Some(Offer { name: name.into(), oldest: oldest.parse().ok()?, newest: newest.parse().ok()? })
    };
    text.lines().filter_map(offer).collect()
}

fn needs_of(text: &str) -> Vec<(String, u32)> {
    let need = |line: &str| {
        let words: Vec<_> = line.split(' ').collect();
        let ["needs", name, number] = words[..] else { return None };
        Some((name.to_owned(), number.parse().ok()?))
    };
    text.lines().filter_map(need).collect()
}

fn place_of(name: &str) -> usize {
    FIRST.iter().position(|f| *f == name).unwrap_or(FIRST.len())
}

/// The plugin's own word for itself is in its settings: `mod <id> <name>`
fn called(id: &str, folder: &Path) -> String {
    if let Some((_, name)) = NAMES.iter().find(|(of, _)| *of == id) {
        return (*name).into();
    }
    let settings = notes::beginning(&folder.join("settings"), LIST_MOST).unwrap_or_default();
    let theirs = settings.lines().find_map(|l| l.strip_prefix("mod\t")?.strip_prefix(id)?.strip_prefix('\t')?.split('\t').next());
    name_of(id, theirs.unwrap_or(id))
}

impl Plugin {
    fn read(line: Line, on: bool, folders: &Path) -> Self {
        let folder = folders.join(&line.name).join(&line.folder);
        let list = notes::read(&folder.join("list"), LIST_MOST);
        let (needs, offers) = list.as_deref().map(|l| (needs_of(l), offers_of(l))).unwrap_or_default();
        Self { name: called(&line.name, &folder), line, on, is_there: list.is_some(), needs, offers }
    }

    fn is_always(&self) -> bool {
        always().any(|name| name == self.line.name)
    }

    fn gives(&self, need: &(String, u32)) -> bool {
        has(&self.offers, need)
    }
}

fn has(offers: &[Offer], (name, number): &(String, u32)) -> bool {
    offers.iter().any(|o| o.name == *name && (o.oldest..=o.newest).contains(number))
}

/// Every file as its list says, as tgd will look at it: "file <path> <mode> <label> <SHA-256> <size>"
fn is_whole(line: &Line, folders: &Path) -> bool {
    let folder = folders.join(&line.name).join(&line.folder);
    let Some(list) = notes::read(&folder.join("list"), LIST_MOST).filter(|list| sum_of(list) == line.sha) else { return false };
    list.lines().filter(|l| l.starts_with("file ")).all(|l| {
        let words: Vec<_> = l.split(' ').collect();
        let ["file", path, mode, _, sha, size] = words[..] else { return false };
        let file = folder.join(path);
        let Ok(is) = fs::symlink_metadata(&file) else { return false };
        let same = is.is_file() && size.parse() == Ok(is.len()) && u32::from_str_radix(mode, 8) == Ok(is.permissions().mode() & 0o777);
        same && fs::read(&file).is_ok_and(|bytes| sum_of(bytes) == sha)
    })
}

fn folder() -> PathBuf {
    tg::path(&format!("{PATH_DATA_ROOT}/modules"))
}

impl Plugins {
    pub fn load() -> Self {
        let report = notes::read(&tg::path(&format!("{PATH_RUN}/modules")), LIST_MOST).unwrap_or_default();
        let api = notes::read(&tg::installed("api"), LIST_MOST).unwrap_or_default();
        Self::read(&folder(), &api, &report)
    }

    /// `report`: what tgd says of this start. Without modules in it, whatever lies on /data is not what runs
    fn read(folders: &Path, api: &str, report: &str) -> Self {
        let ran: Vec<_> = report
            .lines()
            .filter_map(|l| {
                let (name, rest) = l.strip_prefix("module ")?.split_once(' ')?;
                let (folder, how) = rest.split_once(' ')?;
                Some((name.to_owned(), folder.to_owned(), how == "runs"))
            })
            .collect();
        let set = notes::read(&folders.join("set"), SET_MOST).unwrap_or_default();
        let Some(on) = lines_of(&set).filter(|_| !ran.is_empty()) else { return Self::default() };
        let text = notes::read(&folders.join("known"), SET_MOST);
        let lines = text.as_deref().and_then(lines_of);
        let is_damaged = lines.is_none() && fs::symlink_metadata(folders.join("known")).is_ok();
        let known = lines.unwrap_or_default();
        // of one that is in both, the set has the version that counts
        let is_on = |name: &str| on.iter().find(|l| l.name == name);
        let mut order: Vec<_> = known.iter().map(|k| is_on(&k.name).unwrap_or(k).clone()).collect();
        order.extend(on.iter().filter(|l| !known.iter().any(|k| k.name == l.name)).cloned());
        order.sort_by_key(|l| place_of(&l.name));
        let mut list: Vec<_> = order.iter().map(|l| Plugin::read(l.clone(), is_on(&l.name).is_some(), folders)).collect();
        // on or off, each has its row where it was
        list.sort_by_key(|p| (place_of(&p.line.name), p.name.to_lowercase()));
        Self { list, order, base: offers_of(api), set, known: text, is_damaged, ran, fell_back: report.lines().any(|l| l == "ran good") }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Another start would run others than this one
    pub fn is_changed(&self) -> bool {
        let on: Vec<_> = self.list.iter().filter(|p| p.on).collect();
        on.len() != self.ran.len() || !on.iter().all(|p| self.took(p).is_some())
    }

    /// Whether this start took it; and then, whether it runs
    fn took(&self, p: &Plugin) -> Option<bool> {
        self.ran.iter().find(|(name, folder, _)| *name == p.line.name && *folder == p.line.folder).map(|(.., runs)| *runs)
    }

    fn unmet<'p>(&self, p: &'p Plugin, without: Option<&Plugin>) -> Option<&'p (String, u32)> {
        let is_met = |need: &(String, u32)| {
            has(&self.base, need) || self.list.iter().any(|o| o.on && o.line.name != p.line.name && without.is_none_or(|w| w != o) && o.gives(need))
        };
        p.needs.iter().find(|need| !is_met(need))
    }

    /// Why it stays as it is
    fn refused(&self, p: &Plugin) -> Option<String> {
        if p.is_always() && p.on {
            return Some(ALWAYS_WORD.into());
        }
        if self.is_damaged {
            return Some("List damaged".into());
        }
        if !p.on {
            if !p.is_there {
                return Some("Files missing".into());
            }
            let need = self.unmet(p, None)?;
            let giver = self.list.iter().find(|o| o.gives(need));
            return Some(format!("Needs {}", giver.map_or(&*need.0, |g| &*g.name)));
        }
        // one that lacks something already is no reason
        let needing = |o: &&Plugin| o.on && *o != p && self.unmet(o, None).is_none() && self.unmet(o, Some(p)).is_some();
        let by: Vec<_> = self.list.iter().filter(needing).map(|o| &*o.name).collect();
        match by[..] {
            [] => None,
            [one] => Some(format!("Needed by {one}")),
            [one, ..] => Some(format!("Needed by {one} +{}", by.len() - 1)),
        }
    }

    /// Those that are always included and off, and that the next start can take
    fn back(&self, folders: &Path) -> Vec<Line> {
        if self.is_damaged {
            return vec![];
        }
        let brought = notes::read(&folders.join(BROUGHT), SET_MOST).and_then(|t| lines_of(&t)).unwrap_or_default();
        let mut back: Vec<&Plugin> = vec![];
        for p in always().filter_map(|name| self.list.iter().find(|p| p.line.name == name && !p.on)) {
            let is_met = |need| has(&self.base, need) || self.list.iter().any(|o| (o.on || back.contains(&o)) && o.gives(need));
            if !brought.contains(&p.line) && p.needs.iter().all(is_met) && is_whole(&p.line, folders) {
                back.push(p);
            }
        }
        back.into_iter().map(|p| p.line.clone()).collect()
    }

    /// When Home starts: what is always included and was switched off is in the set again. Whether there was one
    pub fn bring_back(&self) -> Result<bool, String> {
        self.bring(&folder(), &tries())
    }

    fn bring(&self, folders: &Path, tries: &Path) -> Result<bool, String> {
        // the chosen set has failed, and tgd is about to put the good one in its place: written now, the failed one would be tried again
        if self.fell_back {
            return Ok(false);
        }
        let back = self.back(folders);
        if back.is_empty() {
            return Ok(false);
        }
        let is_on = |l: &&Line| self.list.iter().any(|p| p.on && p.line == **l) || back.contains(l);
        let (set, known) = (text_of(self.order.iter().filter(is_on)), text_of(&self.order));
        self.write((folders, tries), (&set, &known), &back).map(|()| true)
    }

    /// Status: one that is off, and did not come back by itself or not for long, can be switched on by hand. There is no other way on the goggles
    pub fn can_come(&self, nth: usize) -> Option<&str> {
        let name = always().nth(nth)?;
        let p = self.list.iter().find(|p| p.line.name == name && !p.on)?;
        self.refused(p).is_none().then_some(name)
    }

    /// Those that are always included and do not run in this start
    pub fn missing(&self) -> Vec<Missing> {
        if self.is_empty() {
            return vec![];
        }
        let word = |name: &str| {
            let Some(p) = self.list.iter().find(|p| p.line.name == name) else { return Some(("Missing", false)) };
            match (p.on, self.took(p)) {
                (_, Some(true)) => None,
                (true, None) => Some(("After restart", true)),
                (true, Some(false)) => Some(("Not running", false)),
                (false, _) => Some(("Off", false)),
            }
        };
        let of = |(nth, name): (usize, &str)| word(name).map(|(word, comes)| Missing { nth, name: called(name, &folder().join(name)), word, comes });
        always().enumerate().filter_map(of).collect()
    }

    /// The set and `known` with this one on or off, and those of `back` on. `Err`: why not
    fn with(&self, id: &str, on: bool, back: &[Line]) -> Result<(String, String), String> {
        let p = self.list.iter().find(|p| p.line.name == id).ok_or("Not available")?;
        if self.is_damaged {
            return Err(DAMAGED.into());
        }
        if p.on == on {
            return Err("Changed meanwhile. Try again".into());
        }
        if let Some(why) = self.refused(p) {
            return Err(why);
        }
        let will_be_on = |l: &&Line| if l.name == id { on } else { back.contains(l) || self.list.iter().any(|p| p.on && p.line == **l) };
        Ok((text_of(self.order.iter().filter(will_be_on)), text_of(&self.order)))
    }

    /// Switches it, on the disk. `Err`: why not, for the user
    pub fn switch(&self, id: &str, on: bool) -> Result<(), String> {
        self.store(&folder(), &tries(), id, on)
    }

    fn store(&self, folders: &Path, tries: &Path, id: &str, on: bool) -> Result<(), String> {
        if self.fell_back && has_failed(&self.set, tries) {
            return Err("Changed meanwhile. Try again".into());
        }
        let back = self.back(folders);
        let (set, known) = self.with(id, on, &back)?;
        self.write((folders, tries), (&set, &known), &back)
    }

    /// `back`: those that come back with it
    fn write(&self, (folders, tries): (&Path, &Path), (set, known): (&str, &str), back: &[Line]) -> Result<(), String> {
        let now = |file: &str| notes::read(&folders.join(file), SET_MOST);
        if now("set").as_deref() != Some(&*self.set) || now("known") != self.known {
            return Err("Changed meanwhile. Try again".into());
        }
        let write = || {
            if !back.is_empty() {
                let brought = notes::read(&folders.join(BROUGHT), SET_MOST).and_then(|t| lines_of(&t)).unwrap_or_default();
                let others = brought.iter().filter(|l| !back.iter().any(|b| b.name == l.name));
                notes::store_for_good(&folders.join(BROUGHT), &text_of(others.chain(back)))?;
            }
            notes::store_for_good(&folders.join("known"), known)?;
            notes::store_for_good(&folders.join("set"), set)?;
            // the count of failed starts is of one set: this one may have failed before, and is wanted again
            match fs::remove_file(tries) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        };
        write().map_err(|why| {
            tg::log('E', &format!("cannot write the plugins: {why}"));
            "Not saved: storage error".into()
        })
    }
}

/// SHA-256, as text
fn sum_of(text: impl AsRef<[u8]>) -> String {
    Sha256::digest(text).iter().map(|b| format!("{b:02x}")).collect()
}

/// tgd counts only a start at power-on, and takes the count back once the screen is healthy (tgd/modules.c: "<digit> <sum of the set>").
/// Counted here, a set that does not come up after "Restart screen" has one try left, not two
fn count_try(set: &Path, tries: &Path) -> io::Result<()> {
    let set = notes::read(set, SET_MOST).ok_or(io::ErrorKind::InvalidData)?;
    notes::store_for_good(tries, &format!("1 {}\n", sum_of(&set)))
}

/// The last good set runs, and this one is still in `set` until the health check: with a change it would have all its tries again
fn has_failed(set: &str, tries: &Path) -> bool {
    let tries = notes::read(tries, SET_MOST).unwrap_or_default();
    tries.trim_end().split_once(' ').is_some_and(|(count, of)| count != "0" && of == sum_of(set))
}

fn tries() -> PathBuf {
    tg::path(&format!("{PATH_STATE}/module_tries"))
}

/// Before the restart is asked for
pub fn begins() -> bool {
    count_try(&folder().join("set"), &tries()).inspect_err(|why| tg::log('E', &format!("cannot count the restart: {why}"))).is_ok()
}

/// It was not asked for after all
pub fn stays() {
    if let Err(why) = fs::remove_file(tries()) {
        tg::log('W', &format!("the restart that did not come counts as a try: {why}"));
    }
}

fn row<'a>(all: &'a Plugins, i: usize, p: &'a Plugin) -> Row<'a> {
    let row = Row::new(PLUGIN + i as i32, &p.name).value(if p.on { "On" } else { "Off" });
    let took = all.took(p);
    if let Some(why) = all.refused(p) {
        return row.off(why);
    }
    let row = row.turns(true);
    match (p.on, took) {
        (true, Some(false)) => row.state("Not running").color(WARN),
        (true, None) | (false, Some(_)) => row.state("After restart"),
        _ => row,
    }
}

pub fn page<'a>(h: &'a Home) -> Page<'a> {
    let all = &h.plugins;
    if all.is_empty() {
        return Page::new("Not available", "");
    }
    let note = match () {
        () if all.is_damaged => DAMAGED,
        () if all.fell_back => "Start failed: last good plugins loaded.",
        () => "",
    };
    let mut page = Page::new("Plugins", note);
    if all.is_changed() {
        let row = Row::new(APPLY, "Restart screen").help("Loads the changed plugins");
        page.rows.push(if h.receiver.busy { row.off("Receiver on") } else { row });
    }
    page.rows.extend(all.list.iter().enumerate().filter(|(_, p)| !p.is_always()).map(|(i, p)| row(all, i, p)));
    page
}

pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    let all = &h.plugins;
    if id == APPLY {
        let may = key == Key::Ok && all.is_changed() && !h.receiver.busy;
        return if may { vec![Wish::Power(Do::Plugins)] } else { vec![] };
    }
    let p = usize::try_from(id - PLUGIN).ok().and_then(|i| all.list.get(i));
    p.filter(|p| !p.is_always() && all.refused(p).is_none()).map_or(vec![], |p| vec![Wish::Plugin(p.line.name.clone(), !p.on)])
}

#[cfg(test)]
#[path = "plugins_test.rs"]
pub(crate) mod tests;
