//! What a receiver says of itself. Only what matters here is read; the rest is for Home.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::Path;

use crate::{HOMES, NONE, NO_RECEIVER};

const LONGEST: u64 = 4096;
const NAME_MAX: usize = 23;
const FORMAT: &str = "1";
/// Name, Home's name for it, folder and lock (`RX` in mods/home/radio/radio.c).
const BUILT_IN: [[&str; 4]; 4] = [
    ["Analog", "analog", "data/analog", "service.lock"],
    ["Raven", "raven", "run/twotoz_analog", "view.lock"],
    ["fpvOS", "fpvos", "run/fpvos", "view.lock"],
    ["HDZero", "open_ofdm", "run/open_ofdm", "view.lock"],
];

#[derive(Clone, Debug, PartialEq)]
pub struct Receiver {
    /// As the user reads it.
    pub name: String,
    /// `source` in Home's `want`.
    pub id: String,
    /// Below tinkerglass' data folder.
    pub folder: String,
    /// In its folder; it holds it as long as it runs.
    pub lock: String,
}

impl Receiver {
    pub fn built_in() -> Vec<Self> {
        let new = |[name, id, folder, lock]: [&str; 4]| Receiver {
            name: name.into(),
            id: id.into(),
            folder: folder.into(),
            lock: lock.into(),
        };
        BUILT_IN.map(new).into()
    }

    /// Name and id, when it is one of Home's own.
    pub fn as_built_in(&self) -> Option<(&'static str, &'static str)> {
        let ours = BUILT_IN.iter().find(|[_, id, ..]| *id == self.id)?;
        Some((ours[0], ours[1]))
    }
}

/// `None`: there is none, so this is no receiver, or one that says nothing.
pub fn read(file: &Path) -> Result<Option<Receiver>, String> {
    let file = match File::open(file) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        file => file.map_err(|e| e.to_string())?,
    };
    let mut text = String::new();
    let mut part = file.take(LONGEST + 1);
    let size = part.read_to_string(&mut text).map_err(|e| e.to_string())?;
    if size as u64 > LONGEST {
        return Err("file too long".into());
    }
    parse(&text).map(Some)
}

fn parse(text: &str) -> Result<Receiver, String> {
    let field = |key: &str| {
        let lines = text.lines().filter_map(|l| l.split_once('='));
        let mut all = lines.filter(|(k, _)| *k == key).map(|(_, v)| v);
        match (all.next(), all.next()) {
            (Some(value), None) if !value.is_empty() => Ok(value.to_string()),
            _ => Err(format!("missing line {key}=")),
        }
    };
    if field("receiver")? != FORMAT {
        return Err("Murmuration update required".into());
    }
    let it = Receiver {
        name: field("name")?,
        id: field("source")?,
        folder: field("dir")?,
        lock: field("lock")?,
    };
    if it.id == NONE || [HOMES, NO_RECEIVER].contains(&it.folder.as_str()) {
        return Err("source or folder already in use".into());
    }
    let is_text =
        |s: &str| s.len() <= NAME_MAX && !s.contains(|c: char| c == '|' || c.is_control());
    // one level: only there it is still seen when its mod is gone
    let folder = it.folder.split_once('/');
    let inside =
        folder.is_some_and(|(above, name)| matches!(above, "data" | "run") && is_step(name));
    match (
        is_text(&it.name) && is_text(&it.id),
        inside && is_step(&it.lock),
    ) {
        (true, true) => Ok(it),
        (false, _) => Err("invalid name".into()),
        (_, false) => Err("invalid folder or lock".into()),
    }
}

fn is_step(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(|c: char| c == '/' || c.is_control())
}
