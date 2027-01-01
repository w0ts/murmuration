//! What a drone keeps for itself: Bandwidth, Picture, OSD, a switch for each (aircraft.rs). Off: the values that all drones share.
//!
//! The values are in a file beside the list, `<list>.own`: a version from before it reads the list as ever.
//!
//! ```text
//! own=3                    the number in the list's line "own=3" below the drone
//! of=analog|Kestrel 5      its receiver and name, for a list that an older version has written: it leaves that line out
//! bandwidth=1              the switch is on
//! bandwidth.bandwidth=20 MHz
//! picture=1
//! picture.tones=0 2 -1     brightness, contrast, colour
//! picture.sharpness=3      as in the receiver's own settings
//! osd=1
//! osd.battery=change       as in Home's OSD settings (drone_osd.rs)
//! ```
//!
//! Whoever uses a value looks whether it can be one. One that cannot counts as missing, alone, and the common one is used. Lines that are
//! not known here stay in the file.

use std::path::{Path, PathBuf};

use crate::channels::Source;
use crate::fleet::{Craft, MOST};
use crate::notes::{self, OnDisk};
use crate::scan::cut;

/// The file is no longer than this
pub(crate) const FILE: u64 = 16_383;
const LINE: usize = 127;
/// Of one drone, in each of the three, and lines that are not known
const VALUES: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum What {
    Bandwidth,
    Picture,
    Osd,
}

/// Where a receiver has its bandwidth. One that is not here has none that could be kept. fpvOS does not read run/radio/drone yet
const BANDWIDTH: [(Source, &str); 1] = [(Source::Analog, "bandwidth")];
/// What makes Analog's picture, besides brightness, contrast and colour. All of it changes without a gap
pub const PICTURE: [&str; 6] = ["temporal_filter", "noise_level", "sharpness", "grain_filter", "grain_level", "cross_colour"];
/// Brightness, contrast, colour
pub const TONES: &str = "tones";

impl What {
    pub const ALL: [What; 3] = [What::Bandwidth, What::Picture, What::Osd];

    fn key(self) -> &'static str {
        ["bandwidth", "picture", "osd"][self as usize]
    }

    pub fn label(self) -> &'static str {
        ["Bandwidth", "Picture", "OSD"][self as usize]
    }

    /// Of a new drone. The first two have to fit its VTX and its camera; the OSD is the pilot's taste, and the same for all
    pub fn usual(self) -> bool {
        self != What::Osd
    }
}

pub fn bandwidth_key(source: Source) -> Option<&'static str> {
    BANDWIDTH.iter().find(|b| b.0 == source).map(|b| b.1)
}

/// The settings of the receiver's own that belong to it
pub fn keys(source: Source, what: What) -> Vec<&'static str> {
    match what {
        What::Bandwidth => bandwidth_key(source).into_iter().collect(),
        What::Picture if source == Source::Analog => PICTURE.to_vec(),
        _ => vec![],
    }
}

/// Keys with their values, in the file's order
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Values(Vec<(String, String)>);

impl Values {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| &**v)
    }

    /// Text that would not come back as it is stays out
    pub fn with(&self, key: &str, value: &str) -> Self {
        let fits = !key.is_empty() && key.len() + value.len() < LINE - 12 && !key.contains('=') && !key.chars().chain(value.chars()).any(char::is_control);
        let mut all = self.0.clone();
        match all.iter().position(|(k, _)| k == key) {
            _ if !fits => {}
            Some(i) => value.clone_into(&mut all[i].1),
            None if all.len() < VALUES => all.push((key.into(), value.into())),
            None => {}
        }
        Self(all)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (&**k, &**v))
    }

    /// The other's values over these. Keys that only these have stay
    pub fn over(&self, new: &Self) -> Self {
        new.iter().fold(self.clone(), |all, (k, v)| all.with(k, v))
    }
}

impl<'a> FromIterator<(&'a str, String)> for Values {
    fn from_iter<I: IntoIterator<Item = (&'a str, String)>>(all: I) -> Self {
        all.into_iter().fold(Self::default(), |out, (k, v)| out.with(k, &v))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Own {
    /// Which entry of the file. 0: none yet
    pub number: u32,
    /// `None`: the switch is off
    kept: [Option<Values>; 3],
    /// Of a later version
    rest: Vec<String>,
}

impl Own {
    pub fn get(&self, what: What) -> Option<&Values> {
        self.kept[what as usize].as_ref()
    }

    pub fn with(&self, what: What, values: Option<Values>) -> Self {
        let mut out = self.clone();
        out.kept[what as usize] = values;
        out
    }

    /// Only which entry it is
    pub(crate) fn number_only(&self) -> Self {
        Self { number: self.number, ..Self::default() }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.kept.iter().all(Option::is_none) && self.rest.is_empty()
    }

    fn line(&mut self, line: &str) {
        let Some((key, value)) = line.split_once('=') else { return };
        let (name, inner) = key.split_once('.').map_or((key, None), |(name, inner)| (name, Some(inner)));
        match (What::ALL.into_iter().find(|w| w.key() == name), inner) {
            (Some(w), None) if value == "1" => self.kept[w as usize] = self.kept[w as usize].take().or(Some(Values::default())),
            // without its switch it counts for nothing
            (Some(w), Some(inner)) => {
                if let Some(values) = &mut self.kept[w as usize] {
                    *values = values.with(inner, value);
                }
            }
            (None, _) if self.rest.len() < VALUES => self.rest.push(line.into()),
            _ => {}
        }
    }

    fn text(&self, craft: &Craft) -> String {
        let mut s = format!("own={}\nof={}|{}\n", self.number, craft.source.about().id, craft.name);
        for (what, values) in What::ALL.iter().zip(&self.kept) {
            let Some(values) = values else { continue };
            s += &format!("{}=1\n", what.key());
            values.iter().for_each(|(k, v)| s += &format!("{}.{k}={v}\n", what.key()));
        }
        self.rest.iter().for_each(|line| s += &format!("{line}\n"));
        s
    }
}

pub(crate) fn file(list: &Path) -> PathBuf {
    let mut name = list.as_os_str().to_owned();
    name.push(".own");
    name.into()
}

/// An empty one is whole: no drone keeps anything
pub(crate) fn read(list: &Path) -> OnDisk {
    match notes::on_disk(&file(list), FILE, |key| key == "own") {
        OnDisk::Damaged(text) if text.is_empty() => OnDisk::Text(text),
        OnDisk::Text(text) | OnDisk::Damaged(text) if entries(&text).is_empty() => OnDisk::Spoilt,
        // not cut off, but no text: nobody can say what else is wrong in it
        OnDisk::Damaged(text) if text.contains(char::REPLACEMENT_CHARACTER) => OnDisk::Spoilt,
        other => other,
    }
}

/// Of all drones; empty when none keeps anything
pub(crate) fn text(crafts: &[Craft]) -> String {
    crafts.iter().filter(|c| c.own.number != 0).map(|c| c.own.text(c)).collect()
}

/// An entry of the file, and whose it was
struct Entry {
    own: Own,
    of: String,
}

fn entries(text: &str) -> Vec<Entry> {
    let mut all: Vec<Entry> = Vec::new();
    // what follows a line that cannot be a number belongs to nobody
    let mut is_known = false;
    for line in text.split('\n').filter(|l| l.len() <= LINE) {
        if let Some(number) = line.strip_prefix("own=") {
            let number = number.parse().ok().filter(|n| *n != 0 && all.len() < MOST && all.iter().all(|e| e.own.number != *n));
            is_known = number.is_some();
            all.extend(number.map(|number| Entry { own: Own { number, ..Own::default() }, of: String::new() }));
        } else if let Some(last) = all.last_mut().filter(|_| is_known) {
            match line.strip_prefix("of=") {
                Some(of) => last.of = cut(of, LINE).into(),
                None => last.own.line(line),
            }
        }
    }
    all
}

fn is_of(entry: &Entry, c: &Craft) -> bool {
    entry.of.split_once('|') == Some((c.source.about().id, &c.name))
}

/// The drones of the list, each with what it keeps. By the number, once for each entry. Drones without a number, as an older version writes
/// them: by receiver and name, when that fits one drone and one entry
pub(crate) fn joined(crafts: Vec<Craft>, text: &str) -> Vec<Craft> {
    let all = entries(text);
    let mut taken: Vec<u32> = Vec::new();
    let mut out: Vec<Craft> = Vec::new();
    for c in crafts {
        let own = all.iter().find(|e| e.own.number == c.own.number && !taken.contains(&e.own.number) && is_receivers(e, &c));
        let own = own.map(|e| e.own.clone()).unwrap_or_default();
        taken.push(own.number);
        out.push(Craft { own, ..c });
    }
    let free: Vec<&Entry> = all.iter().filter(|e| !taken.contains(&e.own.number)).collect();
    let is_free = |c: &Craft| c.own.number == 0;
    let found: Vec<(usize, Own)> = free
        .iter()
        .filter(|e| free.iter().filter(|o| o.of == e.of).count() == 1)
        .filter_map(|e| {
            // a namesake that has its own already makes it unclear, too
            let mut same = out.iter().enumerate().filter(|(_, c)| is_of(e, c));
            let (i, c) = same.next()?;
            (same.next().is_none() && is_free(c)).then(|| (i, e.own.clone()))
        })
        .collect();
    found.into_iter().for_each(|(i, own)| out[i].own = own);
    out
}

fn is_receivers(e: &Entry, c: &Craft) -> bool {
    e.of.split_once('|').is_some_and(|(id, _)| id == c.source.about().id)
}

/// Each drone that keeps something has a number of its own, and no other has one. New ones are above `after`
pub(crate) fn numbered(crafts: &[Craft], after: u32) -> Vec<Craft> {
    let mut next = crafts.iter().map(|c| c.own.number).max().unwrap_or(0).max(after);
    let mut used: Vec<u32> = Vec::new();
    crafts
        .iter()
        .map(|c| {
            let number = match c.own.number {
                _ if c.own.is_empty() => 0,
                n if n != 0 && !used.contains(&n) => n,
                _ => {
                    next = next.checked_add(1).unwrap_or(1);
                    next
                }
            };
            used.push(number);
            Craft { own: Own { number, ..c.own.clone() }, ..c.clone() }
        })
        .collect()
}

#[cfg(test)]
#[path = "own_set_test.rs"]
mod tests;
