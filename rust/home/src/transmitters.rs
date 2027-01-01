//! The radios that are paired: each has its number, its key, and the last counter that was heard from it. One file that only we can read
//! (`data/home/radios`), whole or not at all. Its lines are in no log and on no page:
//!
//! ```text
//! radio=<1-255>|<last counter>|<64 digits>
//! ```

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use home_ui::tg;

use crate::call::{self, Heard, Secret};
use crate::notes::{self, OnDisk};

pub const MOST: usize = 4;
const FILE: u64 = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Transmitter {
    number: u8,
    counter: u32,
    secret: Secret,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Transmitters {
    list: Vec<Transmitter>,
    /// A counter that the file does not have
    is_new: bool,
    /// The file could not be read, and nobody writes over it
    is_unread: bool,
}

fn transmitter(line: &str) -> Option<Transmitter> {
    let mut parts = line.strip_prefix("radio=")?.split('|');
    let (number, counter, secret) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, Secret::parse(parts.next()?)?);
    (number > 0 && parts.next().is_none()).then_some(Transmitter { number, counter, secret })
}

impl Transmitters {
    pub fn parse(text: &str) -> Self {
        let mut list: Vec<Transmitter> = Vec::new();
        for one in text.lines().filter_map(transmitter) {
            if list.len() < MOST && list.iter().all(|t| t.number != one.number) {
                list.push(one);
            }
        }
        Self { list, ..Self::default() }
    }

    pub(crate) fn on_disk(path: &Path) -> OnDisk {
        notes::on_disk(path, FILE, |key| key == "radio")
    }

    pub fn load(path: &Path) -> Self {
        Self::on_disk(path).text().map_or_else(|| Self { is_unread: true, ..Self::default() }, |text| Self::parse(&text))
    }

    pub fn is_unread(&self) -> bool {
        self.is_unread
    }

    fn text(&self) -> String {
        self.list.iter().map(|t| format!("radio={}|{}|{}\n", t.number, t.counter, t.secret.hex())).collect()
    }

    /// It outlasts a power cut in the next moment. The file before it stands when this fails
    pub fn store(&mut self, path: &Path) -> io::Result<()> {
        if self.is_unread {
            return Err(io::ErrorKind::InvalidData.into());
        }
        notes::make_way(path, &Self::on_disk(path))?;
        let (text, new) = (self.text(), path.with_extension("new"));
        let whole = || {
            // one that is left there may be open to others
            match fs::remove_file(&new) {
                Err(why) if why.kind() != io::ErrorKind::NotFound => return Err(why),
                _ => {}
            }
            let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&new)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            fs::rename(&new, path)
        };
        tg::save(path, text.len(), whole).inspect_err(|_| {
            // it may not be there at all
            let _ = fs::remove_file(&new);
        })?;
        self.is_new = false;
        path.parent().map_or(Ok(()), |folder| File::open(folder)?.sync_all())
    }

    pub fn is_unsaved(&self) -> bool {
        self.is_new
    }

    pub fn numbers(&self) -> Vec<u8> {
        self.list.iter().map(|t| t.number).collect()
    }

    /// The number of the next one. `None`: there is no room
    pub fn next(&self) -> Option<u8> {
        (1..=u8::MAX).find(|n| self.list.iter().all(|t| t.number != *n)).filter(|_| self.list.len() < MOST)
    }

    /// A new key begins to count at 0
    pub fn with(&self, number: u8, secret: Secret) -> Self {
        let new = Transmitter { number, counter: 0, secret };
        let mut out = self.clone();
        match out.list.iter_mut().find(|t| t.number == number) {
            Some(old) => *old = new,
            None if self.list.len() < MOST => out.list.push(new),
            None => {}
        }
        out
    }

    pub fn without(&self, number: u8) -> Self {
        Self { list: self.list.iter().filter(|t| t.number != number).cloned().collect(), ..*self }
    }

    /// What was heard, over whichever way. A counter counts once
    pub fn hear(&mut self, data: &[u8]) -> Heard {
        let heard = call::hear(data, |radio| self.list.iter().find(|t| t.number == radio).map(|t| (&t.secret, t.counter)));
        if let Heard::Call(call) = &heard {
            self.list.iter_mut().filter(|t| t.number == call.radio).for_each(|t| t.counter = call.counter);
            self.is_new = true;
        }
        heard
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::call::tests::{bluetooth, espnow, linked, secret};
    use crate::testing::Folder;

    #[test]
    fn a_counter_counts_once_on_both_ways() {
        let mut all = Transmitters::default().with(1, secret());
        let call = linked(1, 5, "a");
        assert!(!all.is_unsaved());
        assert_eq!(all.hear(&bluetooth(&secret(), &call)), Heard::Call(call));
        assert!(all.is_unsaved());
        assert_eq!([all.hear(&espnow(&secret(), &call)), all.hear(&bluetooth(&secret(), &linked(1, 4, "a")))], [Heard::Old; 2]);
        assert_eq!(all.hear(&espnow(&secret(), &linked(1, 6, "a"))), Heard::Call(linked(1, 6, "a")));
        // another radio with that key is not this one, and one with another key is false
        assert_eq!(all.hear(&bluetooth(&secret(), &linked(2, 9, "a"))), Heard::NotOurs);
        let other = Secret::new([7; 32]).unwrap();
        assert_eq!((all.hear(&bluetooth(&other, &linked(1, 9, "a"))), all.numbers()), (Heard::False(1), vec![1]));
        // a new key begins anew, and the old one is worth nothing
        let mut all = all.with(1, other.clone());
        assert_eq!(all.hear(&bluetooth(&secret(), &linked(1, 99, "a"))), Heard::False(1));
        assert_eq!(all.hear(&bluetooth(&other, &linked(1, 1, "a"))), Heard::Call(linked(1, 1, "a")));
        assert_eq!(all.without(1).hear(&bluetooth(&other, &linked(1, 2, "a"))), Heard::NotOurs);
    }

    #[test]
    fn the_file_is_ours_alone_and_keeps_the_counter() {
        let d = Folder::new("radios");
        let path = d.path("radios");
        assert_eq!(Transmitters::load(&path), Transmitters::default());
        d.put("radios.new", "left behind, and open to all", 1);
        let mut all = Transmitters::default().with(1, secret()).with(2, secret());
        all.hear(&bluetooth(&secret(), &linked(2, 70_000, "a")));
        all.store(&path).unwrap();
        assert_eq!((fs::metadata(&path).unwrap().permissions().mode() & 0o777, all.is_unsaved()), (0o600, false));
        let mut again = Transmitters::load(&path);
        assert_eq!(again, all);
        assert_eq!(again.hear(&bluetooth(&secret(), &linked(2, 70_000, "a"))), Heard::Old);
        assert_eq!(fs::read_dir(d.path("")).unwrap().count(), 1);
        again.hear(&bluetooth(&secret(), &linked(2, 70_001, "a")));
        assert!(again.store(&d.path("nowhere/radios")).is_err() && again.is_unsaved());
        assert!(!format!("{again:?}").contains("5a"));
    }

    #[test]
    fn lines_that_make_no_sense() {
        let key = secret().hex();
        let text = format!("radio=0|1|{key}\nradio=256|1|{key}\nradio=3|-1|{key}\nradio=4|1|{key}|x\nradio=5|1|5a\nx\nradio=7|1|{key}\nradio=7|0|{key}\n");
        assert_eq!(Transmitters::parse(&text).text(), format!("radio=7|1|{key}\n"));
        let many: String = (1..9).map(|n| format!("radio={n}|0|{key}\n")).collect();
        let full = Transmitters::parse(&many);
        assert_eq!((full.numbers(), full.next(), full.without(2).next()), (vec![1, 2, 3, 4], None, Some(2)));
        assert_eq!((full.with(9, secret()).numbers().len(), Transmitters::default().next()), (MOST, Some(1)));
    }
}
