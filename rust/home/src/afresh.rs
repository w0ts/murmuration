//! Home's files with what the user has typed or chosen, when one of them cannot be read: the pages say so, and nobody writes over it. What the
//! storage does not give is read again. One that is damaged for good, such as only zeros after a power cut, stays so for ever: then its page
//! has a row "Start afresh". It asks once, moves the file aside under another name, and begins with an empty one.

use std::io;
use std::path::{Path, PathBuf};

use home_ui::Key;

use crate::channels::Source;
use crate::fleet;
use crate::home::{Home, Nav, Place, Wish};
use crate::look::{self, Look};
use crate::notes::{self, OnDisk};
use crate::osd_set::OsdSet;
use crate::own_set;
use crate::receiver_pages::source_of;
use crate::rows::{Page, Row};
use crate::services::BACKPACK;
use crate::tones::{self, Tones};
use crate::transmitters::Transmitters;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum File {
    Drones,
    /// What the drones keep for themselves
    Own,
    Osd,
    /// Analog's
    Picture,
    /// HDZero's
    Look,
    Radios,
}

/// How a file stands
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Is {
    #[default]
    Known,
    Unread,
    /// For good
    Spoilt,
}

/// Of each file, in the order of `File::ALL`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Files(pub [Is; File::ALL.len()]);

impl File {
    pub const ALL: [File; 6] = [File::Drones, File::Own, File::Osd, File::Picture, File::Look, File::Radios];

    /// Which one is at that place
    pub fn at(path: &Path, root: &Path) -> Option<Self> {
        File::ALL.into_iter().find(|file| file.path(root) == path)
    }

    fn path(self, root: &Path) -> PathBuf {
        let list = root.join("data/home/aircraft");
        match self {
            File::Drones => list,
            File::Own => own_set::file(&list),
            File::Osd => root.join("data/home/osd"),
            File::Picture => root.join(tones::CONF),
            File::Look => root.join(look::CONF),
            File::Radios => root.join("data/home/radios"),
        }
    }

    pub fn on_disk(self, root: &Path) -> OnDisk {
        let path = self.path(root);
        match self {
            File::Drones => fleet::on_disk(&path),
            File::Own => own_set::read(&root.join("data/home/aircraft")),
            File::Osd => OsdSet::on_disk(&path),
            File::Picture => Tones::on_disk(&path),
            File::Look => Look::on_disk(&path),
            File::Radios => Transmitters::on_disk(&path),
        }
    }

    /// Moved aside, never removed. Nothing for one that can be read by now
    pub fn start_afresh(self, root: &Path) -> io::Result<()> {
        // nobody writes it meanwhile
        let _lock = if self == File::Picture { Some(tones::lock(root)?) } else { None };
        match self.on_disk(root) {
            OnDisk::Spoilt => {}
            OnDisk::Unreadable => return Err(io::ErrorKind::InvalidData.into()),
            _ => return Ok(()),
        }
        if self == File::Drones {
            // without the list nobody knows whose they are, and the next list is written without them
            notes::copy_beside(&File::Own.path(root))?;
        }
        notes::move_aside(&self.path(root))
    }

    /// Empty: there is nothing to say
    pub fn said(self, is: Is) -> &'static str {
        let [unread, spoilt] = match self {
            File::Drones => ["Drones not readable", "Drone list damaged"],
            File::Own => ["Drone settings not readable", "Drone settings damaged"],
            File::Osd => ["OSD settings not readable", "OSD settings damaged"],
            File::Picture | File::Look => ["Picture settings not readable", "Picture settings damaged"],
            File::Radios => ["Radios not readable", "Radio list damaged"],
        };
        match is {
            Is::Known => "",
            Is::Unread => unread,
            Is::Spoilt => spoilt,
        }
    }

    /// After something was changed that is in this file
    pub fn not_saved(self, is: Is) -> String {
        let why = self.said(is);
        // "OSD" stays as it is
        let small = if self == File::Osd { why.to_owned() } else { why.to_lowercase() };
        format!("Not saved: {small}")
    }
}

impl Files {
    pub fn is(&self, file: File) -> Is {
        self.0[file as usize]
    }

    pub fn said(&self, file: File) -> &'static str {
        file.said(self.is(file))
    }
}

// ---- on the pages ----

/// Behind all rows of the pages themselves, also those of a service and its radios
const ROW: i32 = 9000;
const CANCEL: i32 = 1;
const YES: i32 = 2;
const AFRESH: &str = "Start afresh";

/// Whose file a page is about
fn of(h: &Home, place: Place, at: usize) -> Option<File> {
    match place {
        Place::New => Some(File::Drones),
        Place::Craft if h.edited().is_some() => Some(File::Own),
        Place::Osd => Some(File::Osd),
        Place::Part => match h.parts.list.get(at).and_then(source_of)? {
            Source::Analog => Some(File::Picture),
            Source::Hdzero => Some(File::Look),
            _ => None,
        },
        Place::Service => h.services.list.get(at).filter(|s| s.id == BACKPACK && s.is_on()).map(|_| File::Radios),
        _ => None,
    }
}

/// What the list of drones has to say of itself, for each page that shows them. Empty: nothing
pub fn of_drones(h: &Home) -> &'static str {
    let is = if h.fleet.is_damaged { Is::Spoilt } else { h.files.is(File::Drones) };
    File::Drones.said(is)
}

/// Whether the page is about a file that has something to say
pub(crate) fn is_told(h: &Home, nav: &Nav) -> bool {
    of(h, nav.place, nav.at).is_some_and(|file| h.files.is(file) != Is::Known)
}

pub(crate) fn complete(h: &Home, nav: &Nav, page: &mut Page) {
    let Some(file) = of(h, nav.place, nav.at) else { return };
    let said = if file == File::Drones { of_drones(h) } else { h.files.said(file) };
    if said.is_empty() {
        return;
    }
    page.note = if page.note.is_empty() { said.into() } else { format!("{said}. {}", page.note).into() };
    if h.files.is(file) == Is::Spoilt {
        page.rows.push(Row::new(ROW, AFRESH).help("Damaged file is kept"));
    }
}

/// `None`: the row is the page's own
pub(crate) fn press(h: &Home, nav: &Nav, id: i32, key: Key) -> Option<Vec<Wish>> {
    if id != ROW {
        return None;
    }
    let file = of(h, nav.place, nav.at).filter(|file| key == Key::Ok && h.files.is(*file) == Is::Spoilt);
    Some(file.map(|file| Wish::Enter(Place::Afresh, file as usize)).into_iter().collect())
}

fn spoilt(h: &Home, at: usize) -> Option<File> {
    File::ALL.get(at).copied().filter(|file| h.files.is(*file) == Is::Spoilt)
}

/// The first answer is the one that changes nothing
pub fn ask<'a>(h: &Home, at: usize) -> Page<'a> {
    let Some(file) = spoilt(h, at) else { return crate::list::gone() };
    let goes = match file {
        File::Drones => "Drone list is empty then",
        // those that are known are written again
        File::Own if h.fleet.own_file == fleet::OwnFile::Known => "Known drone settings are saved again",
        File::Own => "Bandwidth, picture and OSD of each drone: all off",
        File::Osd | File::Picture | File::Look => "Default values",
        File::Radios => "Radios have to be paired again",
    };
    let mut page = Page::new(format!("{AFRESH}?"), format!("{}. {goes}. Damaged file is kept.", file.said(Is::Spoilt)));
    page.rows = vec![Row::new(CANCEL, "Cancel"), Row::new(YES, AFRESH)];
    page
}

pub fn press_ask(h: &Home, at: usize, id: i32, key: Key) -> Vec<Wish> {
    match (key, id, spoilt(h, at)) {
        (Key::Ok, YES, Some(file)) => vec![Wish::Afresh(file), Wish::Leave],
        (Key::Ok, YES, None) => vec![],
        (Key::Ok, ..) => vec![Wish::Leave],
        _ => vec![],
    }
}

/// The page that the question was asked on, for a browser. Of a drone: the first page
pub(crate) fn above(h: &Home, at: usize) -> Vec<(Place, usize)> {
    let part = |source: Source| h.parts.list.iter().position(|p| source_of(p) == Some(source)).map(|i| (Place::Part, i));
    let page = match File::ALL.get(at) {
        Some(File::Drones) => Some((Place::New, 0)),
        Some(File::Osd) => Some((Place::Osd, 0)),
        Some(File::Picture) => part(Source::Analog),
        Some(File::Look) => part(Source::Hdzero),
        Some(File::Radios) => h.services.list.iter().position(|s| s.id == BACKPACK).map(|i| (Place::Service, i)),
        Some(File::Own) | None => None,
    };
    page.into_iter().collect()
}
