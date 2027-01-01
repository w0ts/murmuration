//! The user's aircraft and what was used last. One text file, written whole or not at all:
//!
//! ```text
//! resume=<0|1>
//! hold=<1|3>                             how long Back is held to stop the receiver, in seconds; without it 2
//! last=<source>|<channel>|<name>
//! receiver=<source>|<channel>|<used>     the channel last used without an aircraft; "used": it has been
//! order=<source>,<source>,...            the receivers on the screen; without it as Home has them
//! hidden=<source>                        this one is not on the first page. Never DJI: that is the way to its picture
//! record=<video|armed>                   "Auto-record" of all receivers; without it off (auto_record.rs)
//! record.<source>=<off|video|armed>      the same of one receiver only
//! start.<source>=scan                    "Start on" of this receiver: its channels with a scan. Without it its last channel (start_on.rs)
//! menu=1                                 the user has found what holding the joystick on a tile does
//! craft=<source>|<channel>|<name>        in the order of the screen
//! paired=<0|1>|<until>|<id>              about the craft above it: connect by itself, do not ask before, which device
//! picture=<16 digits>                    about the craft above it: the user's own photo (photo.rs)
//! radio=<20 digits>                      about the craft above it: its name on the radio, each byte as two digits (offers.rs)
//! own_name=<text>                        about the craft above it: its craft name in Betaflight, 16 letters (own_name.rs)
//! own=<number>                           about the craft above it: it has values of its own, in the file beside this one (own_set.rs)
//! ```

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use home_ui::tg;

use crate::auto_record::Choice;
use crate::back;
use crate::call::{hex, unhex, Name};
use crate::channels::Source;
use crate::notes::{self, OnDisk};
use crate::own_name::OwnName;
use crate::own_set::{self, Own};
use crate::photo;
use crate::scan::{cut, number};
use crate::start_on;

pub const MOST: usize = 12;
pub const NAME: usize = 24;
/// The longest id of a device
const ID: usize = 23;
const CHANNEL: usize = 7;
const LINE: usize = 127;
/// The file is smaller than this
const FILE: usize = 4096;
/// In the place of a name, in a receiver's line
const USED: &str = "used";
/// "Not now", in seconds
const LATER: i64 = 3600;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Craft {
    pub source: Source,
    pub channel: String,
    /// Empty: a receiver without an aircraft
    pub name: String,
    /// Which device it is, once it was recognised
    pub id: String,
    /// Connect by itself when it is switched on
    pub by_itself: bool,
    /// Not to be asked about before then, in seconds of the clock
    pub later: i64,
    /// Not saved: it is on, and the user has answered that
    pub here: bool,
    pub answered: bool,
    /// Not saved: the user said that it is not this device
    pub not_id: String,
    /// Which file has the user's photo of it. Empty: none
    pub picture: String,
    /// Its name on the radio
    pub radio: Option<Name>,
    /// The name that it has in itself
    pub own_name: Option<OwnName>,
    /// The settings that it keeps for itself
    pub own: Own,
}

/// By which a drone of the list is known when it says that it is on
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Radio(Name),
    Own(OwnName),
}

impl Craft {
    pub fn mark(&self) -> Option<Mark> {
        self.radio.map(Mark::Radio).or(self.own_name.map(Mark::Own))
    }
}

/// Whether the values that the drones keep for themselves are known. If not, their file stays as it is and nothing is saved with a drone
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OwnFile {
    #[default]
    Known,
    Unreadable,
    /// The list itself could not be read: whose they are is not known, either. Neither of the two files is written
    NoList,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fleet {
    pub crafts: Vec<Craft>,
    pub last: Option<Craft>,
    pub resume: bool,
    /// Seconds (back.rs)
    pub hold: u8,
    /// For each source
    pub receivers: [String; 4],
    /// It has been on that channel: a press starts it there
    pub used: [bool; 4],
    pub order: [Source; 4],
    pub hidden: [bool; 4],
    pub menu: bool,
    pub record: Choice,
    /// "Start on": a scan (start_on.rs)
    pub scans: [bool; 4],
    /// Not saved
    pub own_file: OwnFile,
    /// Not saved: the list on the disk was cut off, or empty. It is until the next one is written
    pub is_damaged: bool,
}

/// What `Fleet::store` has written
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saved {
    All,
    /// The file with the drones' own values cannot be read by now, and stays: theirs are only here
    ListOnly,
}

impl Default for Fleet {
    fn default() -> Self {
        let receivers = Source::ALL.map(|s| s.about().usual.into());
        Self {
            crafts: Vec::new(),
            last: None,
            resume: false,
            hold: back::USUAL,
            receivers,
            used: [false; 4],
            order: Source::ALL,
            hidden: [false; 4],
            menu: false,
            record: Choice::default(),
            scans: [false; 4],
            own_file: OwnFile::Known,
            is_damaged: false,
        }
    }
}

/// The name that earlier versions gave to a DJI drone
const OLD_DJI: &str = "DJI aircraft";

/// "<source>|<channel>|<name>"
fn craft(text: &str) -> Option<Craft> {
    let mut parts = text.splitn(3, '|');
    let (id, channel, name) = (parts.next()?, parts.next()?, parts.next()?);
    let source = Source::from_id(id)?;
    let fits = channel.len() <= CHANNEL && name.len() <= NAME && !name.bytes().any(|b| b < 32);
    let known = source == Source::Dji || source.knows(channel);
    let name = if source == Source::Dji && name == OLD_DJI { "DJI drone" } else { name };
    (fits && known).then(|| Craft { source, channel: channel.into(), name: name.into(), ..Craft::default() })
}

/// "<0|1>|<until>|<id>"
fn paired(text: &str, craft: &Craft) -> Option<Craft> {
    let (by_itself, rest) = number(text)?;
    let (later, rest) = number(rest.strip_prefix('|')?)?;
    let id = rest.strip_prefix('|').and_then(|r| r.split('|').next()).unwrap_or_default();
    Some(Craft { by_itself: by_itself == 1, later, id: cut(id, ID).into(), ..craft.clone() })
}

/// Each of them once, whatever the file says
fn order(text: &str) -> [Source; 4] {
    let named: Vec<Source> = text.split(',').filter_map(Source::from_id).collect();
    let mut out: Vec<Source> = Vec::new();
    for s in named.iter().chain(&Source::ALL) {
        if !out.contains(s) {
            out.push(*s);
        }
    }
    out.try_into().unwrap_or(Source::ALL)
}

/// Lines that make no sense are left out
pub fn parse(text: &str) -> Fleet {
    let mut f = Fleet::default();
    for line in text.split('\n').filter(|l| l.len() <= LINE) {
        let Some((key, value)) = line.split_once('=') else { continue };
        match key {
            "resume" if value == "1" => f.resume = true,
            "hold" => f.hold = value.parse().ok().filter(|s| back::TAKES.contains(s)).unwrap_or(back::USUAL),
            "order" => f.order = order(value),
            "hidden" => Source::from_id(value).filter(|s| *s != Source::Dji).into_iter().for_each(|s| f.hidden[s as usize] = true),
            "menu" => f.menu = value == "1",
            _ if key == "record" || key.starts_with("record.") => f.record = f.record.read(key, value),
            _ if key.starts_with("start.") => f.scans = start_on::read(f.scans, key, value),
            "last" => f.last = craft(value).or(f.last),
            "craft" if f.crafts.len() < MOST => f.crafts.extend(craft(value).filter(|c| !c.name.is_empty())),
            "paired" => {
                if let Some(last) = f.crafts.last_mut() {
                    *last = paired(value, last).unwrap_or_else(|| last.clone());
                }
            }
            "picture" if photo::is_key(value) => {
                if let Some(last) = f.crafts.last_mut() {
                    value.clone_into(&mut last.picture);
                }
            }
            "radio" => {
                if let Some(last) = f.crafts.last_mut() {
                    last.radio = unhex(value).filter(|name| *name != Name::default());
                }
            }
            "own_name" => {
                if let Some(last) = f.crafts.last_mut() {
                    last.own_name = OwnName::new(value.as_bytes());
                }
            }
            "own" => {
                if let Some(last) = f.crafts.last_mut() {
                    last.own.number = value.parse().unwrap_or(0);
                }
            }
            "receiver" => {
                if let Some(c) = craft(value) {
                    // from before this word: another channel than the usual one
                    f.used[c.source as usize] = c.name == USED || c.channel != c.source.about().usual;
                    f.receivers[c.source as usize] = c.channel;
                }
            }
            _ => {}
        }
    }
    f
}

/// What a line of the list begins with
fn is_key(key: &str) -> bool {
    const KEYS: [&str; 14] =
        ["resume", "hold", "order", "hidden", "menu", "record", "last", "craft", "paired", "picture", "radio", "own_name", "own", "receiver"];
    KEYS.contains(&key) || key.starts_with("record.") || key.starts_with("start.")
}

pub(crate) fn on_disk(path: &Path) -> OnDisk {
    notes::on_disk(path, FILE as u64 - 1, is_key)
}

/// Without a file: nothing in it
pub fn load(path: &Path) -> Fleet {
    let was = on_disk(path);
    let is_damaged = matches!(was, OnDisk::Damaged(_));
    match was {
        OnDisk::Missing => Fleet::default(),
        was => {
            was.text().map_or_else(|| Fleet { own_file: OwnFile::NoList, ..Fleet::default() }, |text| Fleet { is_damaged, ..parse(&text).with_own_of(path) })
        }
    }
}

/// The name of a new one
pub fn unnamed(source: Source) -> String {
    format!("{} drone", source.about().name)
}

impl Craft {
    /// "Analog"
    pub fn receiver(&self) -> &'static str {
        self.source.about().name
    }

    /// The receiver's when there is no aircraft
    pub fn said(&self) -> &str {
        if self.name.is_empty() {
            self.receiver()
        } else {
            &self.name
        }
    }

    /// Without a name: as it calls itself, or after its receiver
    pub fn called(&self, name: &str) -> Craft {
        let own = self.own_name.map(|own| own.to_string()).unwrap_or_default();
        let name = [name, &self.name, &own].into_iter().find(|n| !n.is_empty()).map_or_else(|| unnamed(self.source), |n| cut(n, NAME).into());
        Craft { name, ..self.clone() }
    }

    /// "Analog, R5"
    pub fn sub(&self) -> String {
        match self.source {
            Source::Dji => "DJI link".into(),
            _ => format!("{}, {}", self.receiver(), self.channel),
        }
    }

    pub fn is_same(&self, other: &Craft) -> bool {
        (self.source, &self.channel, &self.name) == (other.source, &other.channel, &other.name)
    }

    /// The user is not to be asked about it now. A clock that was set back does not make it longer
    pub fn waits(&self, wall: i64) -> bool {
        self.later > wall && self.later - wall <= LATER
    }
}

impl Fleet {
    pub fn text(&self) -> String {
        let line = |key: &str, source: Source, channel: &str, name: &str| format!("{key}={}|{channel}|{name}\n", source.about().id);
        let mut s = format!("resume={}\n", i32::from(self.resume));
        if self.hold != back::USUAL {
            s += &format!("hold={}\n", self.hold);
        }
        if let Some(c) = &self.last {
            s += &line("last", c.source, &c.channel, &c.name);
        }
        for source in &Source::ALL[1..] {
            let i = *source as usize;
            s += &line("receiver", *source, &self.receivers[i], if self.used[i] { USED } else { "" });
        }
        if self.order != Source::ALL {
            s += &format!("order={}\n", self.order.map(|s| s.about().id).join(","));
        }
        for source in Source::ALL.into_iter().filter(|s| self.hidden[*s as usize]) {
            s += &format!("hidden={}\n", source.about().id);
        }
        if self.menu {
            s += "menu=1\n";
        }
        s += &self.record.text();
        s += &start_on::text(self.scans);
        for c in &self.crafts {
            s += &line("craft", c.source, &c.channel, &c.name);
            if !c.id.is_empty() || c.by_itself || c.later != 0 {
                s += &format!("paired={}|{}|{}\n", i32::from(c.by_itself), c.later, c.id);
            }
            if !c.picture.is_empty() {
                s += &format!("picture={}\n", c.picture);
            }
            if let Some(name) = &c.radio {
                s += &format!("radio={}\n", hex(name));
            }
            if let Some(name) = c.own_name {
                s += &format!("own_name={name}\n");
            }
            if c.own.number != 0 {
                s += &format!("own={}\n", c.own.number);
            }
        }
        s
    }

    fn joined(self, text: &str) -> Fleet {
        Fleet { crafts: own_set::joined(self.crafts, text), own_file: OwnFile::Known, ..self }
    }

    /// Unreadable: each drone still has the number of its values
    fn with_own_of(self, list: &Path) -> Fleet {
        match own_set::read(list) {
            shut if shut.is_shut() => Fleet { own_file: OwnFile::Unreadable, ..self },
            is => self.joined(&is.text().unwrap_or_default()),
        }
    }

    /// The list itself is not known: that there is no drone in it says nothing
    pub fn is_unread(&self) -> bool {
        self.own_file == OwnFile::NoList
    }

    /// The list or the values that could not be read, once they can be. `None`: nothing new
    pub fn read_again(&self, list: &Path) -> Option<Fleet> {
        match self.own_file {
            OwnFile::Known => None,
            OwnFile::Unreadable => Some(self.clone().with_own_of(list)).filter(|f| f.own_file == OwnFile::Known),
            OwnFile::NoList => Some(load(list)).filter(|f| !f.is_unread()),
        }
    }

    /// The last number that a drone's own values have
    pub fn highest(&self) -> u32 {
        self.crafts.iter().map(|c| c.own.number).max().unwrap_or(0)
    }

    /// As it is kept: each drone with settings of its own has its number for them. While those are not known nothing is added to them
    pub fn numbered(self) -> Fleet {
        self.numbered_after(0)
    }

    /// `after`: the highest one that there has been. The number of a drone that was removed may still be in a file that cannot be written
    pub fn numbered_after(self, after: u32) -> Fleet {
        if self.own_file == OwnFile::Known {
            return Fleet { crafts: own_set::numbered(&self.crafts, after), ..self };
        }
        let crafts = self.crafts.iter().map(|c| Craft { own: c.own.number_only(), ..c.clone() }).collect();
        Fleet { crafts, ..self }
    }

    /// Before the list, whose numbers lead to it. Only when it changes: most drones have none
    fn store_own(&self, list: &Path) -> io::Result<Saved> {
        let is_nothing = self.crafts.iter().all(|c| c.own.is_empty());
        let text = if is_nothing { String::new() } else { own_set::text(&self.crafts) };
        if text.len() as u64 > own_set::FILE {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let on_disk = own_set::read(list);
        if on_disk.is_shut() || self.own_file != OwnFile::Known {
            // never over what cannot be read. The list alone can be saved
            return Ok(if is_nothing { Saved::All } else { Saved::ListOnly });
        }
        if on_disk == OnDisk::Text(text.clone()) || (on_disk == OnDisk::Missing && is_nothing) {
            return Ok(Saved::All);
        }
        let file = own_set::file(list);
        notes::make_way(&file, &on_disk)?;
        notes::store_for_good(&file, &text)?;
        Ok(Saved::All)
    }

    /// The file before it stands when this fails. One that could not be read stays, also when it can be by now: it is not in here
    pub fn store(&self, path: &Path) -> io::Result<Saved> {
        let was = on_disk(path);
        if self.is_unread() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        notes::make_way(path, &was)?;
        if matches!(was, OnDisk::Damaged(_)) {
            // what the lost drones had goes with the next write, too
            notes::copy_beside(&own_set::file(path))?;
        }
        let saved = self.store_own(path)?;
        let text = self.text();
        if text.len() >= FILE {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let whole = || {
            let mut file = OpenOptions::new().write(true).create(true).truncate(true).mode(0o644).open(&tmp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            fs::rename(&tmp, path)
        };
        // The new name, too: switched off within seconds, the goggles would have the file before it again
        let name_safe = || path.parent().map_or(Ok(()), |folder| fs::File::open(folder)?.sync_all());
        tg::save(path, text.len(), whole).inspect_err(|_| {
            // it may not be there at all
            let _ = fs::remove_file(&tmp);
        })?;
        if let Err(why) = name_safe() {
            tg::log('W', &format!("the list of aircraft may not outlast a power cut: {why}"));
        }
        Ok(saved)
    }

    /// The last one is noted by its name. With two of that name nobody knows which of them it was: it stays as it is
    fn was_last(&self, i: usize) -> bool {
        let Some(last) = &self.last else { return false };
        let is = |c: &Craft| (c.source, &c.name) == (last.source, &last.name);
        self.crafts.get(i).is_some_and(is) && self.crafts.iter().filter(|c| is(c)).count() == 1
    }

    /// With this one at that place; at the end: a new one
    pub fn with(&self, i: usize, craft: Craft) -> Fleet {
        let mut out = self.clone();
        if i < out.crafts.len() {
            if self.was_last(i) {
                // it is started after power-on as it is called now, on the channel it has now, or was changed to in flight
                let was = &self.crafts[i];
                let stays = self.last.as_ref().filter(|_| (craft.source, &craft.channel) == (was.source, &was.channel));
                let channel = stays.unwrap_or(&craft).channel.clone();
                out.last = Some(Craft { channel, ..craft.clone() });
            }
            out.crafts[i] = craft;
        } else if i == out.crafts.len() && i < MOST {
            out.crafts.push(craft);
        }
        out
    }

    pub fn without(&self, i: usize) -> Fleet {
        let crafts = self.crafts.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, c)| c.clone()).collect();
        let last = self.last.clone().map(|last| if self.was_last(i) { Craft { name: String::new(), ..last } } else { last });
        Fleet { crafts, last, ..self.clone() }
    }

    /// `shown`: the numbers of the drones that the user sees. The one at the place `from` among them goes to `to`; the others of the
    /// list keep their places
    pub fn moved(&self, shown: &[usize], from: usize, to: usize) -> Fleet {
        let mut out = self.clone();
        let is_there = from < shown.len() && to < shown.len() && shown.iter().all(|i| *i < self.crafts.len());
        if is_there {
            let mut next = shown.to_vec();
            let number = next.remove(from);
            next.insert(to, number);
            shown.iter().zip(next).for_each(|(at, number)| out.crafts[*at] = self.crafts[number].clone());
        }
        out
    }

    /// `shown`: those that the user sees, as they are to be. The others keep their places
    pub fn ordered(&self, shown: &[Source]) -> Fleet {
        let mut next = shown.iter().copied();
        Fleet { order: self.order.map(|s| if shown.contains(&s) { next.next().unwrap_or(s) } else { s }), ..self.clone() }
    }

    pub fn hiding(&self, source: Source, hides: bool) -> Fleet {
        let mut out = self.clone();
        out.hidden[source as usize] = hides && source != Source::Dji;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    const TEXT: &str = "resume=1\nlast=analog|R5|Swift 75\nreceiver=analog|F4|used\nreceiver=fpvos|CH 15|\nreceiver=open_ofdm|F4|used\n\
                        craft=none||mini\npaired=0|1766860000|a1\ncraft=analog|R5|Swift 75\ncraft=fpvos|CH 15|Merlin|3\npaired=1|0|b2\n";

    #[test]
    fn there_and_back() {
        let f = parse(TEXT);
        assert_eq!((f.crafts.len(), f.resume), (3, true));
        assert!(f.last.as_ref().unwrap().is_same(&f.crafts[1]));
        assert_eq!((&*f.crafts[2].name, &*f.crafts[2].id, f.crafts[2].by_itself), ("Merlin|3", "b2", true));
        assert_eq!(&*f.receivers[3], "F4");
        assert_eq!(f.text(), TEXT);
        // from a Home that did not write the word: another channel than the usual one was chosen by somebody
        assert_eq!(parse(&TEXT.replace(USED, "")).text(), TEXT);
    }

    /// Up to 0.6.0-modules-twenty-five another program could receive analog video. Whoever had chosen it has Analog, and is told nothing
    #[test]
    fn a_choice_that_is_gone_is_analog() {
        assert_eq!(parse(&TEXT.replace("last=", "analog=raven\nlast=")), parse(TEXT));
        let named = parse("analog=raven\nlast=raven|R5|\ncraft=raven|F4|old\nreceiver=raven|F4|used\norder=raven,none\nhidden=raven\nstart.raven=scan\n");
        assert_eq!(named, parse("last=analog|R5|\ncraft=analog|F4|old\nreceiver=analog|F4|used\norder=analog,none\nhidden=analog\nstart.analog=scan\n"));
        assert!(!named.text().contains("raven"));
    }

    #[test]
    fn how_long_back_is_held() {
        assert_eq!(["hold=1\n", "hold=3\n", "", "hold=0\n", "hold=9\n", "hold=x\n"].map(|t| parse(t).hold), [1, 3, 2, 2, 2, 2]);
        assert!(Fleet { hold: 3, ..Fleet::default() }.text().contains("\nhold=3\n") && !Fleet::default().text().contains("hold"));
    }

    #[test]
    fn what_makes_no_sense_is_left_out() {
        let none = "craft=wifi|R5|x\ncraft=fpvos|R5|x\ncraft=analog|R9|x\ncraft=analog|R5|\ncraft=analog|R5\ncraft=\n\
                    craft=analog|R5|a name that is much longer than it can be\ncraft=analog|R5|a\tb\npaired=1|0|x\n";
        assert_eq!(parse(none), Fleet::default());
        assert_eq!(parse(&"craft=analog|R5|x\n".repeat(MOST + 5)).crafts.len(), MOST);
        assert_eq!(
            parse("craft=analog|R5|x\npaired=1").crafts[0],
            Craft { source: Source::Analog, channel: "R5".into(), name: "x".into(), ..Craft::default() }
        );
    }

    #[test]
    fn the_file() {
        let d = Folder::new("fleet");
        let (path, f) = (d.path("aircraft"), parse(TEXT));
        assert_eq!(load(&path), Fleet::default());
        f.store(&path).unwrap();
        assert_eq!(load(&path), f);
        assert!(f.store(&d.path("nowhere/aircraft")).is_err());
        assert_eq!(fs::read_dir(d.path("")).unwrap().count(), 1);
        d.put("large", TEXT.repeat(30), 1);
        assert_eq!(load(&d.path("large")), Fleet { own_file: OwnFile::NoList, ..Fleet::default() });
    }

    #[test]
    fn changes() {
        let f = parse(TEXT);
        let names = |f: &Fleet| f.crafts.iter().map(|c| c.name.clone()).collect::<Vec<_>>().join(",");
        assert_eq!((names(&f.without(0)), names(&f.without(9))), ("Swift 75,Merlin|3".into(), names(&f)));
        let new = Craft { name: "new".into(), ..Craft::default() };
        assert_eq!((names(&f.with(3, new.clone())), names(&f.with(4, new.clone()))), ("mini,Swift 75,Merlin|3,new".into(), names(&f)));
        assert_eq!(names(&f.with(1, new)), "mini,new,Merlin|3");
    }

    #[test]
    fn the_last_one_goes_along() {
        let f = parse(TEXT);
        let new =
            |f: &Fleet, i: usize, name: &str, channel: &str| f.with(i, Craft { name: name.into(), channel: channel.into(), ..parse(TEXT).crafts[1].clone() });
        let last = |f: &Fleet| f.last.as_ref().map(|l| format!("{} {}", l.name, l.channel)).unwrap();
        let g = new(&f, 1, "whoop", "R5");
        assert_eq!(last(&g), "whoop R5");
        let mut g = new(&g, 1, "whoop", "F4");
        assert_eq!(last(&g), "whoop F4");
        // changed in flight: that stays, until another one is chosen in Home
        g.last.as_mut().unwrap().channel = "R3".into();
        let g = new(&g, 1, "pico", "F4");
        assert_eq!((last(&g), last(&new(&g, 1, "pico", "E1"))), ("pico R3".into(), "pico E1".into()));
        // a twin, as every new one is at first
        let twins = f.with(3, f.crafts[1].clone());
        assert_eq!([last(&new(&twins, 3, "x", "E1")), last(&twins.without(3)), last(&new(&f, 2, "x", "E1"))], ["Swift 75 R5"; 3]);
        assert_eq!((last(&f.without(1)), last(&f.without(2))), (" R5".into(), "Swift 75 R5".into()));
    }

    #[test]
    fn the_order_of_the_receivers() {
        use Source::{Analog, Dji, Fpvos, Hdzero};
        let f = parse("order=fpvos,none,fpvos,x\nhidden=none\nhidden=analog\nmenu=1\n");
        assert_eq!((f.order, f.hidden, f.menu), ([Fpvos, Dji, Analog, Hdzero], [false, true, false, false], true));
        assert!(f.text().contains("order=fpvos,none,analog,open_ofdm\nhidden=analog\nmenu=1\n") && parse(&f.text()) == f);
        assert_eq!(f.ordered(&[Hdzero, Fpvos, Dji]).order, [Hdzero, Fpvos, Analog, Dji]);
        assert_eq!((f.hiding(Analog, false).hidden, f.hiding(Dji, true).hidden[0]), ([false; 4], false));
        assert_eq!(parse("order=\n"), Fleet::default());
        let names = |f: &Fleet| f.crafts.iter().map(|c| c.name.clone()).collect::<String>();
        let f = parse("craft=none||a\ncraft=none||b\ncraft=none||c\n");
        let moved = |shown: &[usize], from, to| names(&f.moved(shown, from, to));
        assert_eq!([moved(&[0, 1, 2], 0, 2), moved(&[0, 1, 2], 2, 1), moved(&[0, 1, 2], 2, 0), moved(&[0, 1, 2], 0, 3)], ["bca", "acb", "cab", "abc"]);
        // one that is not shown stays where it is; and a list that got shorter meanwhile
        assert_eq!([moved(&[0, 2], 0, 1), moved(&[1, 2], 1, 0), moved(&[0, 2], 0, 2), moved(&[0, 3], 0, 1)], ["cba", "acb", "abc", "abc"]);
    }

    #[test]
    fn the_name_on_the_radio() {
        let text =
            "resume=0\nreceiver=analog|R5|\nreceiver=fpvos|CH 15|\nreceiver=open_ofdm|R1|\ncraft=analog|R5|a\ncraft=analog|R4|b\nradio=7c0aff00000000000000\n";
        let f = parse(text);
        assert_eq!((f.crafts[0].radio, f.crafts[1].radio), (None, Some(*b"|\n\xff\0\0\0\0\0\0\0")));
        assert_eq!(f.text(), text);
        let bad = ["", "7c", "00000000000000000000", "7c0aff000000000000000", "7c0aff00000000000000 00"];
        assert!(bad.iter().all(|b| parse(&format!("craft=analog|R5|a\nradio={b}\n")).crafts[0].radio.is_none()));
        // as much as there can be fits in the file
        let craft =
            "craft=analog|R5|a name with 24 letters..\npaired=1|1766860000|an id with 23 letters...\npicture=0123456789abcdef\nradio=7c0aff00000000000000\nown_name=16 letters of it\n";
        let full = parse(&craft.repeat(MOST));
        assert!(full.crafts.len() == MOST && full.text().len() < FILE * 3 / 4);
    }

    #[test]
    fn the_name_in_the_drone() {
        let line = "craft=analog|R5|a\nradio=7c0aff00000000000000\n";
        let f = parse(&format!("{line}own_name=a=b|c 5\n"));
        assert_eq!(f.crafts[0].own_name, OwnName::new(b"a=b|c 5"));
        assert!(f.text().ends_with(&format!("{line}own_name=a=b|c 5\n")) && parse(&f.text()) == f);
        assert!(["", " ", "12345678901234567", "a\tb"].iter().all(|n| parse(&format!("{line}own_name={n}\n")) == parse(line)));
        assert_eq!(parse("own_name=x\ncraft=analog|R5|a\n").crafts[0].own_name, None);
    }

    #[test]
    fn a_photo_stays_with_its_drone() {
        let text = "craft=analog|R5|a\npaired=1|0|x\npicture=0123456789abcdef\nradio=7c0aff00000000000000\ncraft=analog|R4|b\n";
        let f = parse(text);
        assert_eq!((&*f.crafts[0].picture, &*f.crafts[1].picture, f.crafts[0].radio.is_some()), ("0123456789abcdef", "", true));
        assert_eq!(parse(&f.text()), f);
    }

    #[test]
    fn asked_later() {
        let c = Craft { later: 5000, ..Craft::default() };
        assert_eq!((c.waits(4999), c.waits(5000), c.waits(1400), c.waits(1399)), (true, false, true, false));
    }
}
