//! What a receiver is told of the drone that is on: the values that the drone keeps for itself, in run/radio/drone, over those of the
//! receiver's own settings file. That one is never written with them.
//!
//! ```text
//! boot=<boot id>  source=<name in run/radio/want>  channel=<label>  drone=<its number, own_set.rs>       a line each
//! bandwidth=20 MHz                                     as in the receiver's own settings
//! tones=0 2 -1                                         Analog's brightness, contrast, colour
//! end=1                                                the last line: without it the file does not count
//! ```
//!
//! Written or taken away before each request for a receiver (Receive::ask_for), and taken away when none runs. radio_drone.h reads it.

use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::channels::Source;
use crate::fleet::Craft;
use crate::notes::{self, field, of_boot};
use crate::own_set::{bandwidth_key, keys, Values, What, TONES};
use crate::parts::{Part, Parts};
use crate::tones;

/// RADIO_DRONE_MAX
pub(crate) const FILE: u64 = 1023;

/// The values that count for this run
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// Its number, 0: none that keeps something
    pub drone: u32,
    /// As in the receiver's settings. `None`: the common one
    pub band: Option<String>,
    pub picture: Values,
}

/// The run that it is for
#[derive(Clone, Copy, Debug)]
pub struct Run<'a> {
    pub boot: &'a str,
    pub engine: &'a str,
    pub channel: &'a str,
}

/// Those of the drone's values that this receiver can have
fn right(part: &Part, craft: &Craft, what: What) -> Values {
    let Some(values) = craft.own.get(what) else { return Values::default() };
    let known = keys(craft.source, what);
    let of_part = known.iter().filter_map(|k| Some((*k, part.field(k)?.kept_if_right(values.get(k)?)?)));
    let tones = values.get(TONES).filter(|_| what == What::Picture).and_then(tones::three).map(|t| (TONES, tones::said(t)));
    of_part.chain(tones).collect()
}

impl Said {
    /// For a start with this drone on
    pub fn of(craft: &Craft, parts: &Parts) -> Self {
        let Some(part) = parts.find(craft.source.about().id) else { return Self::default() };
        let band = bandwidth_key(craft.source).and_then(|k| right(part, craft, What::Bandwidth).get(k).map(str::to_owned));
        Self { drone: craft.own.number, band, picture: right(part, craft, What::Picture) }
    }

    pub fn text(&self, source: Source, run: Run) -> String {
        let mut s = format!("boot={}\nsource={}\nchannel={}\ndrone={}\n", run.boot, run.engine, run.channel, self.drone);
        if let Some((key, band)) = bandwidth_key(source).zip(self.band.as_ref()) {
            s += &format!("{key}={band}\n");
        }
        self.picture.iter().for_each(|(k, v)| s += &format!("{k}={v}\n"));
        s + "end=1\n"
    }
}

pub fn path(root: &Path) -> PathBuf {
    root.join("run/radio/drone")
}

pub fn store(root: &Path, source: Source, run: Run, said: &Said) -> io::Result<()> {
    let text = said.text(source, run);
    if run.boot.is_empty() || text.len() as u64 > FILE {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    notes::store(&path(root), &text)
}

pub fn clear(root: &Path) -> io::Result<()> {
    match fs::remove_file(path(root)) {
        Err(why) if why.kind() != io::ErrorKind::NotFound => Err(why),
        _ => Ok(()),
    }
}

/// What the receiver of this run was told, read as it reads the file
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    pub drone: u32,
    pub band: Option<String>,
    pub text: String,
}

/// `None`: no file, or one that is not for this run
pub fn told(root: &Path, source: Source, run: Run) -> Option<Told> {
    let text = notes::read(&path(root), FILE)?;
    let is_for = |key: &str, value: &str| field(&text, key) == Some(value);
    let is_whole = of_boot(&text, run.boot)?.ends_with("\nend=1\n") && is_for("source", run.engine) && is_for("channel", run.channel);
    let band = bandwidth_key(source).and_then(|key| field(&text, key)).map(str::to_owned);
    let drone = field(&text, "drone").and_then(|n| n.parse().ok()).unwrap_or(0);
    is_whole.then_some(Told { drone, band, text })
}

#[cfg(test)]
#[path = "drone_file_test.rs"]
mod tests;
