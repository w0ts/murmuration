//! What the region allows a fpvOS air unit: DJI's country in the goggles, or the region that the pilot chose here and answered for. The
//! receiver has the same limits and asks for no more (forks/fpvos, fpvos_region.h), so the settings show no more either. What was saved of
//! them stays as it is. The goggles' own transmitter always follows DJI's file.

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::channels::Source;
use crate::field::Field;
use crate::fpvos::power::{POWER, WIDTH};
use crate::notes;

/// 1 W into the antenna
const ONE_WATT: [&str; 3] = ["US", "CA", "PR"];
/// 25 mW, up to 5875 MHz. All others, and when it is not known: 25 mW, up to 5850
const EUROPE: &str = "AT BE BG HR CY CZ DK EE FI FR DE GR HU IE IT LV LT LU MT NL PL PT RO SK SI ES SE IS LI NO CH GB";
const LIMITED: &str = "Region limit";
const WIDEST: i32 = 40;

/// DJI's calibration file with the country
pub const FILE: &str = "/cali/sdr/nvram/cp_nvram.bin";
/// The one chosen by hand, in fpvOS's data
pub const CHOSEN: &str = "/data/tinkerglass/data/fpvos/region";
/// The file was written in the second that it says, or a moment later. One brought back from a copy was not
const SLACK_S: i64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Europe,
    Usa,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub mw: u32,
    pub from: i32,
    pub to: i32,
}

impl Zone {
    pub const ALL: [Zone; 3] = [Zone::Europe, Zone::Usa, Zone::Other];

    pub fn name(self) -> &'static str {
        ["Europe", "USA and Canada", "Other"][self as usize]
    }

    pub fn limits(self) -> Limits {
        let (mw, to) = [(25, 5875), (1000, 5850), (25, 5850)][self as usize];
        Limits { mw, from: 5725, to }
    }

    fn of(country: &str) -> Self {
        match country {
            c if ONE_WATT.contains(&c) => Zone::Usa,
            c if EUROPE.split(' ').any(|e| e == c) => Zone::Europe,
            _ => Zone::Other,
        }
    }
}

impl Limits {
    /// "25 mW, 5725-5850 MHz"
    pub fn say(self) -> String {
        let power = if self.mw < 1000 { format!("{} mW", self.mw) } else { format!("{} W", self.mw / 1000) };
        format!("{power}, {}-{} MHz", self.from, self.to)
    }

    /// The widest signal that stays between the ends
    pub fn width(self, mhz: i32) -> i32 {
        let fits = |w: &i32| 2 * mhz - w >= 2 * self.from && 2 * mhz + w <= 2 * self.to;
        [WIDEST, 20, 10].into_iter().find(fits).unwrap_or(5)
    }
}

/// What counts now
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Here {
    /// DJI's country. Empty: not known
    pub djis: String,
    pub hand: Option<Zone>,
    /// There is a file for that, but not as it was written here: the lowest limits count, as DJI's may be looser than what was chosen
    pub is_invalid: bool,
}

fn country(file: &Path) -> Option<String> {
    let f = File::open(file).ok()?;
    let (mut head, mut at) = ([0u8; 4], [0u8; 2]);
    f.read_exact_at(&mut head, 0).ok()?;
    f.read_exact_at(&mut at, 0x52).ok()?;
    let good = head == *b"SDRH" && at.iter().all(u8::is_ascii_alphabetic);
    good.then(|| at.iter().map(|b| char::from(b.to_ascii_uppercase())).collect())
}

/// `None`: there is none. Also for a file that is damaged, or that was brought back from a copy: nobody was warned then
fn chosen(file: &Path) -> Option<Zone> {
    let is = fs::metadata(file).ok().filter(fs::Metadata::is_file)?;
    let text = notes::read(file, 95)?;
    let (name, own) = text.split_once('\n')?;
    let (number, at) = own.trim_end().split_once(' ')?;
    let (number, at): (u64, i64) = (number.parse().ok()?, at.parse().ok()?);
    let is_its = number == is.ino() && (-1..=SLACK_S).contains(&is.ctime().saturating_sub(at));
    Zone::ALL.into_iter().find(|z| is_its && z.name() == name)
}

/// What was done to the file's name outlasts a power cut, too
fn sync_folder(file: &Path) -> io::Result<()> {
    file.parent().map_or(Ok(()), |folder| File::open(folder)?.sync_all())
}

fn remove(file: &Path) -> io::Result<()> {
    let is_none = |e: &io::Error| e.kind() == io::ErrorKind::NotFound;
    // the folder may not be there either
    fs::remove_file(file).or_else(|e| if is_none(&e) { Ok(()) } else { Err(e) })?;
    sync_folder(file).or_else(|e| if is_none(&e) { Ok(()) } else { Err(e) })
}

/// Written beside the old one, which counts until the new one is whole and takes its name
fn write(file: &Path, new: &Path, zone: Zone) -> io::Result<()> {
    let folder = file.parent().unwrap_or(Path::new("/"));
    fs::create_dir_all(folder)?;
    // it says its own number, so it is there first
    notes::store(new, "")?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_secs();
    fs::write(new, format!("{}\n{} {now}\n", zone.name(), fs::metadata(new)?.ino()))?;
    File::open(new)?.sync_all()?;
    if chosen(new) != Some(zone) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // opened before the rename: if the folder cannot be synced, the old one stays
    let folder = File::open(folder)?;
    fs::rename(new, file)?;
    folder.sync_all()
}

/// After the warning, and only then. `None`: DJI's file counts again. After an error `look` tells what does
pub fn choose(file: &Path, zone: Option<Zone>) -> io::Result<()> {
    let Some(zone) = zone else { return remove(file) };
    let new = file.with_extension("new");
    write(file, &new, zone).inspect_err(|_| {
        // it may not be there at all
        let _ = fs::remove_file(&new);
    })
}

impl Here {
    pub fn limits(&self) -> Limits {
        let zone = if self.is_invalid { Some(Zone::Other) } else { self.hand };
        zone.map_or(self.djis_limits(), Zone::limits)
    }

    /// For the log
    pub fn counts(&self) -> &'static str {
        match self.hand {
            _ if self.is_invalid => "lowest limits",
            Some(zone) => zone.name(),
            None => "DJI region file",
        }
    }

    /// Without the one set by hand
    pub fn djis_limits(&self) -> Limits {
        Zone::of(&self.djis).limits()
    }

    /// Of DJI's file: "CN", or that it says nothing
    pub fn country(&self) -> &str {
        if self.djis.is_empty() {
            "unknown"
        } else {
            &self.djis
        }
    }

    /// The setting without what is not allowed
    pub(crate) fn cut(&self, f: &Field) -> Field {
        if f.key == POWER {
            fit(f, self.limits().mw)
        } else {
            f.clone()
        }
    }

    /// The channels that are narrower, when the widest is chosen: "CH 23, CH 15: 20 MHz". Empty: none, or it is none of them
    pub fn narrows(&self, f: &Field) -> String {
        let limits = self.limits();
        let all = Source::Fpvos.about().channels.iter().copied().flatten();
        let narrow: Vec<_> = all.filter(|c| f.key == WIDTH && f.value == "40 MHz" && limits.width(c.mhz) < WIDEST).map(|c| c.label).collect();
        if narrow.is_empty() {
            String::new()
        } else {
            format!("{}: 20 MHz", narrow.join(", "))
        }
    }

    /// Said of a channel where it is chosen. Empty: it has the full width
    pub fn note(&self, mhz: i32) -> &'static str {
        match self.limits().width(mhz) {
            WIDEST => "",
            20 => "Region limit: 20 MHz wide",
            _ => "Outside region band",
        }
    }
}

/// Reads both files
pub fn look(djis: &Path, hand: &Path) -> Here {
    let hand_is = chosen(hand);
    let is_invalid = hand_is.is_none() && !fs::metadata(hand).is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
    Here { djis: country(djis).unwrap_or_default(), hand: hand_is, is_invalid }
}

/// "Up to 200 mW": 200
fn milliwatts(choice: &str) -> Option<u32> {
    choice.trim_start_matches("Up to ").strip_suffix(" mW")?.parse().ok()
}

/// The power as it is really asked for: without the choices above the limit, and the highest one left in place of one of those
fn fit(f: &Field, most: u32) -> Field {
    let allowed = |c: &String| milliwatts(c).is_none_or(|mw| mw <= most);
    let choices: Vec<String> = f.choices.iter().filter(|c| allowed(c)).cloned().collect();
    let Some(highest) = choices.last().filter(|_| choices.len() < f.choices.len() || !allowed(&f.value)) else { return f.clone() };
    let value = if allowed(&f.value) { f.value.clone() } else { highest.clone() };
    Field { value, help: LIMITED.into(), choices, ..f.clone() }
}

#[cfg(test)]
#[path = "region/tests.rs"]
pub(crate) mod tests;
