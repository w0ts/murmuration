//! The user's aircraft and what was used last. One text file, written whole or not at all:
//!
//! ```text
//! resume=<0|1>
//! hold=<1|3>                             how long Back is held to stop the receiver, in seconds; without it 2
//! analog=raven                           Raven receives analog video; without it Analog does
//! last=<source>|<channel>|<name>
//! receiver=<source>|<channel>|<used>     the channel last used without an aircraft; "used": it has been
//! order=<source>,<source>,...            the receivers on the screen; without it as Home has them
//! hidden=<source>                        this one is not on the first page. Never DJI: that is the way to its picture
//! record=<video|armed>                   "Auto-record" of all receivers; without it off (auto_record.rs)
//! record.<source>=<off|video|armed>      the same of one receiver only
//! menu=1                                 the user has found what holding the joystick on a tile does
//! craft=<source>|<channel>|<name>        in the order of the screen
//! paired=<0|1>|<until>|<id>              about the craft above it: connect by itself, do not ask before, which device
//! picture=<16 digits>                    about the craft above it: the user's own photo (photo.rs)
//! radio=<20 digits>                      about the craft above it: its name on the radio, each byte as two digits (offers.rs)
//! ```

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use home_ui::tg;

use crate::auto_record::Choice;
use crate::back;
use crate::call::{hex, unhex, Name};
use crate::channels::{Source, RAVEN};
use crate::photo;
use crate::scan::{cut, number};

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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fleet {
    pub crafts: Vec<Craft>,
    pub last: Option<Craft>,
    pub resume: bool,
    /// Seconds (back.rs)
    pub hold: u8,
    pub raven: bool,
    /// For each source
    pub receivers: [String; 4],
    /// It has been on that channel: a press starts it there
    pub used: [bool; 4],
    pub order: [Source; 4],
    pub hidden: [bool; 4],
    pub menu: bool,
    pub record: Choice,
}

impl Default for Fleet {
    fn default() -> Self {
        let receivers = Source::ALL.map(|s| s.about().usual.into());
        Self {
            crafts: Vec::new(),
            last: None,
            resume: false,
            hold: back::USUAL,
            raven: false,
            receivers,
            used: [false; 4],
            order: Source::ALL,
            hidden: [false; 4],
            menu: false,
            record: Choice::default(),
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
            "analog" if value == RAVEN => f.raven = true,
            "order" => f.order = order(value),
            "hidden" => Source::from_id(value).filter(|s| *s != Source::Dji).into_iter().for_each(|s| f.hidden[s as usize] = true),
            "menu" => f.menu = value == "1",
            _ if key == "record" || key.starts_with("record.") => f.record = f.record.read(key, value),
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

/// Without a file, or with one that is no list of aircraft: nothing in it
pub fn load(path: &Path) -> Fleet {
    let mut bytes = Vec::new();
    let read = fs::File::open(path).and_then(|f| f.take(FILE as u64).read_to_end(&mut bytes));
    match read {
        Ok(n) if n < FILE => parse(&String::from_utf8_lossy(&bytes)),
        _ => Fleet::default(),
    }
}

/// The name of a new one
pub fn unnamed(source: Source) -> String {
    format!("{} drone", source.about().name)
}

impl Craft {
    /// The receiver's when there is no aircraft
    pub fn said(&self) -> &str {
        if self.name.is_empty() {
            self.source.about().name
        } else {
            &self.name
        }
    }

    /// Without a name: after its receiver
    pub fn called(&self, name: &str) -> Craft {
        let name = [name, &self.name].into_iter().find(|n| !n.is_empty()).map_or_else(|| unnamed(self.source), |n| cut(n, NAME).into());
        Craft { name, ..self.clone() }
    }

    /// "Analog, R5"
    pub fn sub(&self) -> String {
        match self.source {
            Source::Dji => "DJI link".into(),
            s => format!("{}, {}", s.about().name, self.channel),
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
        let mut s = format!("resume={}\n{}", i32::from(self.resume), if self.raven { "analog=raven\n" } else { "" });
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
        }
        s
    }

    /// The file before it stands when this fails
    pub fn store(&self, path: &Path) -> io::Result<()> {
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
        Ok(())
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

    /// Moved to the front
    pub fn first(&self, i: usize) -> Fleet {
        self.moved(i, 0)
    }

    pub fn moved(&self, from: usize, to: usize) -> Fleet {
        let mut out = self.clone();
        if from < out.crafts.len() && to < out.crafts.len() {
            let craft = out.crafts.remove(from);
            out.crafts.insert(to, craft);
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

    /// Who receives it: the name in run/radio/want
    pub fn engine(&self, source: Source) -> &'static str {
        if source == Source::Analog && self.raven {
            RAVEN
        } else {
            source.about().id
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    const TEXT: &str = "resume=1\nanalog=raven\nlast=analog|R5|robin 65\nreceiver=analog|F4|used\nreceiver=fpvos|CH 15|\nreceiver=open_ofdm|F4|used\n\
                        craft=none||mini\npaired=0|1766860000|a1\ncraft=analog|R5|robin 65\ncraft=fpvos|CH 15|crux|3\npaired=1|0|b2\n";

    #[test]
    fn there_and_back() {
        let f = parse(TEXT);
        assert_eq!((f.crafts.len(), f.resume, f.raven), (3, true, true));
        assert!(f.last.as_ref().unwrap().is_same(&f.crafts[1]));
        assert_eq!((&*f.crafts[2].name, &*f.crafts[2].id, f.crafts[2].by_itself), ("crux|3", "b2", true));
        assert_eq!((&*f.receivers[3], f.engine(Source::Analog), f.engine(Source::Hdzero)), ("F4", "raven", "open_ofdm"));
        assert_eq!(f.text(), TEXT);
        // from a Home that did not write the word: another channel than the usual one was chosen by somebody
        assert_eq!(parse(&TEXT.replace(USED, "")).text(), TEXT);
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
        assert_eq!(load(&d.path("large")), Fleet::default());
    }

    #[test]
    fn changes() {
        let f = parse(TEXT);
        let names = |f: &Fleet| f.crafts.iter().map(|c| c.name.clone()).collect::<Vec<_>>().join(",");
        assert_eq!(names(&f.first(2)), "crux|3,mini,robin 65");
        assert_eq!((names(&f.without(0)), names(&f.without(9)), names(&f.first(9))), ("robin 65,crux|3".into(), names(&f), names(&f)));
        let new = Craft { name: "new".into(), ..Craft::default() };
        assert_eq!((names(&f.with(3, new.clone())), names(&f.with(4, new.clone()))), ("mini,robin 65,crux|3,new".into(), names(&f)));
        assert_eq!(names(&f.with(1, new)), "mini,new,crux|3");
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
        assert_eq!([last(&new(&twins, 3, "x", "E1")), last(&twins.without(3)), last(&new(&f, 2, "x", "E1"))], ["robin 65 R5"; 3]);
        assert_eq!((last(&f.without(1)), last(&f.without(2))), (" R5".into(), "robin 65 R5".into()));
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
        assert_eq!([names(&f.moved(0, 2)), names(&f.moved(2, 1)), names(&f.moved(0, 3))], ["bca", "acb", "abc"]);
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
            "craft=analog|R5|a name with 24 letters..\npaired=1|1766860000|an id with 23 letters...\npicture=0123456789abcdef\nradio=7c0aff00000000000000\n";
        let full = parse(&craft.repeat(MOST));
        assert!(full.crafts.len() == MOST && full.text().len() < FILE * 3 / 4);
    }

    #[test]
    fn asked_later() {
        let c = Craft { later: 5000, ..Craft::default() };
        assert_eq!((c.waits(4999), c.waits(5000), c.waits(1400), c.waits(1399)), (true, false, true, false));
    }
}
