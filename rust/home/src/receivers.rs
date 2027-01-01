//! receiver.txt: what a receiver's package says of its name, help and channels. The format is in no-vtx/INTERFACE.md. It comes
//! from a package, so all of it is checked, and a file with a fault is not used at all: then its receiver cannot be started.
//! Where the receiver runs, and what tells that an aircraft is armed, is not taken from here: those are Home's own.

use std::fs;
use std::path::Path;

use home_ui::tg::Module;

use crate::channels::{Channel, Source};

const MOST_BYTES: u64 = 4096;
const MOST_CHANNELS: usize = 64;
const MOST_PACKAGES: usize = 64;
const LABEL: usize = 7;
const NAME: usize = 23;
const HELP: usize = 90;
/// What the radio's program of each of the three receivers accepts; it checks that again
const RADIO: std::ops::RangeInclusive<i32> = 5470..=5969;
const ENGINES: [&str; 3] = ["analog", "fpvos", "open_ofdm"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    pub source: String,
    pub name: String,
    pub help: String,
    pub usual: String,
    pub rows: Vec<Vec<(String, i32)>>,
}

/// What a package brought for one of the three receivers
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brought {
    pub engine: &'static str,
    pub what: Result<File, String>,
}

fn words(key: &str, text: &str, most: usize) -> Result<String, String> {
    let fits = !text.trim().is_empty() && text.len() <= most && !text.chars().any(|c| c.is_control() || (c == '|' && key != "help"));
    fits.then(|| text.into()).ok_or_else(|| format!("{key} is empty, too long or has a wrong letter"))
}

fn channel(text: &str) -> Result<(String, i32), String> {
    let wrong = || format!("a wrong channel: {:.20}", text.escape_debug().to_string());
    let (label, mhz) = text.rsplit_once(' ').ok_or_else(wrong)?;
    let mhz = Some(mhz).filter(|m| m.bytes().all(|b| b.is_ascii_digit())).and_then(|m| m.parse().ok());
    let label = words("channel", label, LABEL).map_err(|_| wrong())?;
    mhz.filter(|m| RADIO.contains(m)).map(|m| (label, m)).ok_or_else(wrong)
}

impl File {
    pub fn parse(text: &str) -> Result<Self, String> {
        let (mut f, mut format, mut seen) = (Self { rows: vec![vec![]], ..Self::default() }, "", Vec::new());
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let once = ["receiver", "source", "name", "help", "usual"].contains(&key);
            if once && seen.contains(&key) {
                return Err(format!("{key}: duplicate"));
            }
            seen.push(key);
            match key {
                "receiver" => format = value,
                "source" => f.source = words(key, value, NAME)?,
                "name" => f.name = words(key, value, NAME)?,
                "help" => f.help = words(key, value, HELP)?,
                "usual" => f.usual = words(key, value, LABEL)?,
                "row" => f.rows.push(vec![]),
                "channel" => f.add(channel(value)?)?,
                _ => {}
            }
        }
        match ["source", "name", "help", "usual"].into_iter().find(|key| !seen.contains(key)) {
            _ if format != "1" => Err("another format".into()),
            Some(key) => Err(format!("{key} is missing")),
            None if f.rows.iter().any(Vec::is_empty) => Err("a row without channels".into()),
            None if f.mhz(&f.usual).is_none() => Err("usual: unknown channel".into()),
            None => Ok(f),
        }
    }

    fn add(&mut self, new: (String, i32)) -> Result<(), String> {
        if self.mhz(&new.0).is_some() {
            return Err(format!("{}: duplicate", new.0));
        }
        if self.rows.iter().map(Vec::len).sum::<usize>() == MOST_CHANNELS {
            return Err("too many channels".into());
        }
        self.rows.last_mut().into_iter().for_each(|row| row.push(new.clone()));
        Ok(())
    }

    pub fn mhz(&self, label: &str) -> Option<i32> {
        self.rows.iter().flatten().find(|(l, _)| l == label).map(|(_, mhz)| *mhz)
    }

    /// For as long as Home runs. Only for the files of its start
    pub fn kept(&self) -> &'static [&'static [Channel]] {
        let row = |row: &Vec<(String, i32)>| -> &'static [Channel] {
            row.iter().map(|(label, mhz)| Channel { label: kept(label), mhz: *mhz }).collect::<Vec<_>>().leak()
        };
        self.rows.iter().map(row).collect::<Vec<_>>().leak()
    }
}

pub fn kept(text: &str) -> &'static str {
    String::from(text).leak()
}

fn read(file: &Path) -> Option<Result<File, String>> {
    let about = match fs::metadata(file) {
        Ok(about) => about,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => return Some(Err(format!("cannot be read: {e}"))),
    };
    if !about.is_file() || about.len() > MOST_BYTES {
        return Some(Err("too large".into()));
    }
    let text = fs::read(file).map_err(|e| format!("cannot be read: {e}"));
    Some(text.and_then(|t| String::from_utf8(t).map_err(|_| "is not text".into())).and_then(|t| File::parse(&t)))
}

/// `mods`: the folder of the installed packages; `modules`: those with a folder of their own on /data. Also lines for the log
pub fn look(mods: &Path, modules: &[Module]) -> (Vec<Brought>, Vec<String>) {
    let (mut all, mut log) = (Vec::<Brought>::new(), Vec::new());
    let inside = fs::read_dir(mods).into_iter().flatten().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()));
    let mut packages: Vec<_> = inside.chain(modules.iter().map(|m| (m.name.clone(), m.folder.clone()))).collect();
    packages.sort();
    for (name, folder) in packages.iter().take(MOST_PACKAGES) {
        let Some(what) = read(&folder.join("assets/receiver.txt")) else { continue };
        // a file with a fault does not say reliably whose it is: its folder does
        let owner = ENGINES.into_iter().find(|e| *e == name.as_str());
        let engine = what.as_ref().map_or(owner, |f| ENGINES.into_iter().find(|e| *e == f.source));
        if let Err(why) = &what {
            log.push(format!("{name}: receiver.txt: {why}"));
        }
        let Some(engine) = engine else {
            log.push(format!("{name}: receiver.txt is of a receiver that Home does not know"));
            continue;
        };
        if let Some(first) = all.iter_mut().find(|b| b.engine == engine) {
            log.push(format!("{name}: receiver.txt: {engine} is there twice"));
            first.what = Err("duplicate package".into());
        } else {
            all.push(Brought { engine, what });
        }
    }
    (all, log)
}

/// Why `engine` cannot be started on this channel
pub fn refusal(all: &[Brought], engine: &str, source: Source, label: &str) -> Option<String> {
    let name = source.about().name;
    match all.iter().find(|b| b.engine == engine).map(|b| &b.what) {
        Some(Err(why)) => Some(format!("{name} not available: package error: {why}")),
        Some(Ok(f)) if f.mhz(label).is_none() => Some(format!("{name}: channel {label} not available. Select another")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    const GOOD: &str = "receiver=1\nsource=fpvos\nname=fpvOS\nhelp=Digital | link\nusual=CH 15\nnew=x\nchannel=CH 23 5740\nrow=\nchannel=CH 15 5839\n";

    #[test]
    fn a_good_one() {
        let f = File::parse(GOOD).unwrap();
        assert_eq!((&*f.source, &*f.name, &*f.help, &*f.usual), ("fpvos", "fpvOS", "Digital | link", "CH 15"));
        assert_eq!(f.rows, [[("CH 23".to_string(), 5740)], [("CH 15".to_string(), 5839)]]);
        assert_eq!((f.kept()[1][0].label, f.kept()[1][0].mhz), ("CH 15", 5839));
    }

    #[test]
    fn a_fault_and_none_of_it_is_used() {
        let long = "x".repeat(24);
        for (from, to, why) in [
            ("receiver=1", "receiver=2", "another format"),
            ("receiver=1\n", "", "another format"),
            ("name=fpvOS\n", "", "name is missing"),
            ("name=fpvOS", "name=a|b", "wrong letter"),
            ("name=fpvOS", "name=a\u{7}", "wrong letter"),
            ("name=fpvOS", &format!("name={long}"), "too long"),
            ("name=fpvOS", "name=a\nname=b", "name: duplicate"),
            ("usual=CH 15", "usual=CH 16", "usual: unknown"),
            ("CH 23 5740", "CH 23 5469", "wrong channel"),
            ("CH 23 5740", "CH 23 5970", "wrong channel"),
            ("CH 23 5740", "CH 23 +5740", "wrong channel"),
            ("CH 23 5740", "CH 23 99999999999", "wrong channel"),
            ("CH 23 5740", "CH230000 5740", "wrong channel"),
            ("CH 23 5740", "5740", "wrong channel"),
            ("CH 23 5740", " 5740", "wrong channel"),
            ("CH 23 5740", "CH 15 5740", "CH 15: duplicate"),
            ("row=\n", "row=\nrow=\n", "a row without"),
        ] {
            assert!(GOOD.contains(from));
            let said = File::parse(&GOOD.replace(from, to)).unwrap_err();
            assert!(said.contains(why), "{to}: {said}");
        }
        let many: String = (0..65).map(|i| format!("channel=X{i} 5800\n")).collect();
        assert_eq!(File::parse(&GOOD.replace("row=\n", &format!("row=\n{many}"))), Err("too many channels".into()));
        for cut in 0..GOOD.len() {
            let _ = File::parse(&GOOD[..cut]);
        }
    }

    #[test]
    fn of_the_packages() {
        let root = Folder::new("receivers");
        let put = |package: &str, text: &str| {
            fs::create_dir_all(root.path(package).join("assets")).unwrap();
            fs::write(root.path(package).join("assets/receiver.txt"), text).unwrap();
        };
        fs::create_dir_all(root.path("airdrop")).unwrap();
        put("fpvos", GOOD);
        put("analog", "receiver=1\n");
        // left on /data by a version before
        put("twotoz_analog", &GOOD.replace("fpvos", "raven"));
        put("wifi", &GOOD.replace("fpvos", "wifi"));
        put("open_ofdm", &"x".repeat(5000));
        let (all, log) = look(root.as_ref(), &[]);
        assert_eq!(all.iter().map(|b| (b.engine, b.what.is_ok())).collect::<Vec<_>>(), [("analog", false), ("fpvos", true), ("open_ofdm", false)]);
        assert_eq!(log.len(), 4, "{log:?}");
        let no = |engine, source, label| refusal(&all, engine, source, label);
        assert_eq!(no("fpvos", Source::Fpvos, "CH 15"), None);
        assert_eq!(no("fpvos", Source::Fpvos, "CH 24").unwrap(), "fpvOS: channel CH 24 not available. Select another");
        assert_eq!(no("open_ofdm", Source::Hdzero, "R1").unwrap(), "HDZero not available: package error: too large");
        assert!(no("analog", Source::Analog, "R5").unwrap().contains("source is missing"));
        put("wifi", GOOD);
        let (all, _) = look(root.as_ref(), &[]);
        assert!(refusal(&all, "fpvos", Source::Fpvos, "CH 15").unwrap().ends_with("duplicate package"));
        assert_eq!(look(&root.path("nowhere"), &[]), (vec![], vec![]));
        let module = |name: &str| Module { name: name.into(), version: "1".into(), folder: root.path("fpvos") };
        let (all, log) = look(&root.path("nowhere"), &[module("home"), module("fpvos")]);
        assert_eq!((all.len(), log.len()), (1, 1), "a module brings its own; the same receiver twice is told: {log:?}");
    }

    /// Until the packages bring them there are two lists
    #[test]
    fn the_packages_say_what_home_says() {
        for (text, source) in [
            (include_str!("../testdata/receivers/analog.txt"), Source::Analog),
            (include_str!("../testdata/receivers/fpvos.txt"), Source::Fpvos),
            (include_str!("../testdata/receivers/hdzero.txt"), Source::Hdzero),
        ] {
            let (f, a) = (File::parse(text).unwrap(), source.about());
            assert_eq!((f.kept(), &*f.usual, &*f.help), (a.channels, a.usual, a.help));
            assert_eq!((&*f.source, &*f.name), (a.id, a.name));
        }
    }
}
