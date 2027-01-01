//! The files with what the user has typed or chosen, while one of them cannot be read (home_pages::afresh): what the pages hear of it, the next
//! look, and "Start afresh".

use std::path::Path;

use home_pages::afresh::{File, Files, Is};
use home_pages::fleet::OwnFile;
use home_pages::notes::OnDisk;
use home_pages::osd_set::OsdSet;
use home_ui::tg;

use crate::web_slides::Kept;
use crate::{App, NOT_SAVED};

/// The next look at one that could not be read
const AGAIN_MS: i64 = 2000;

#[derive(Debug, Default)]
pub(crate) struct Trouble {
    again: i64,
    /// In the order of `File::ALL`, as of the last look
    spoilt: [bool; File::ALL.len()],
    /// The drones' own values are here, and could not be written: their file cannot be read any more
    pub(crate) own_waits: bool,
    /// The highest number that a drone's own values have had
    pub(crate) highest: u32,
}

impl App {
    /// Those that are not known here, whatever is on the disk by now
    fn is_unread(&self, file: File) -> bool {
        match file {
            File::Drones => self.fleet.is_unread(),
            File::Own => self.files.own_waits || self.fleet.own_file == OwnFile::Unreadable,
            File::Osd => self.osd.is_unread,
            File::Picture => self.bar.tones.is_unread,
            File::Look => self.bar.own_unread,
            File::Radios => self.calls.is_unread(),
        }
    }

    pub(crate) fn files_now(&self) -> Files {
        Files(File::ALL.map(|file| match self.is_unread(file) {
            false => Is::Known,
            true if self.files.spoilt[file as usize] => Is::Spoilt,
            true => Is::Unread,
        }))
    }

    /// Every round
    pub(crate) fn files_step(&mut self) {
        if self.now < self.files.again || !File::ALL.into_iter().any(|file| self.is_unread(file)) {
            return;
        }
        self.files.again = self.now + AGAIN_MS;
        let was = self.files_now();
        for file in File::ALL.into_iter().filter(|file| self.is_unread(*file)).collect::<Vec<_>>() {
            let on_disk = file.on_disk(&self.places.root);
            self.files.spoilt[file as usize] = on_disk == OnDisk::Spoilt;
            if !on_disk.is_shut() {
                self.read_file(file);
            }
        }
        self.dirty |= self.files_now() != was;
    }

    /// It can be read again. What was changed here meanwhile and could not be saved goes, but for the drones' own values that wait
    fn read_file(&mut self, file: File) {
        self.dirty = true;
        match file {
            File::Own if self.files.own_waits => self.keeps(Kept::Fleet),
            File::Drones | File::Own => {
                if let Some(fleet) = self.fleet.read_again(&self.places.fleet()) {
                    self.fleet = fleet;
                }
            }
            File::Osd => self.osd = OsdSet::load(&self.places.osd()),
            File::Picture | File::Look => self.look_at_picture(),
            File::Radios => self.calls.read_again(&self.places),
        }
    }

    /// Why something is not saved that is in this file
    pub(crate) fn why_not_saved(&mut self, file: File, why: &std::io::Error) -> String {
        if why.kind() == std::io::ErrorKind::WouldBlock {
            return "Not saved: file in use".into();
        }
        if why.kind() != std::io::ErrorKind::InvalidData {
            return NOT_SAVED.into();
        }
        let is_spoilt = file.on_disk(&self.places.root) == OnDisk::Spoilt;
        self.files.spoilt[file as usize] = is_spoilt;
        file.not_saved(if is_spoilt { Is::Spoilt } else { Is::Unread })
    }

    /// The storage did not take it, a moment after it was changed
    pub(crate) fn was_not_kept(&mut self, path: &Path, why: &std::io::Error) {
        tg::log('E', &format!("cannot save {}: {why}", path.display()));
        let Some(file) = File::at(path, &self.places.root) else { return };
        if file == File::Picture {
            self.bar.tones.is_not_saved();
        }
        let said = self.why_not_saved(file, why);
        self.say(said);
    }

    pub(crate) fn start_afresh(&mut self, file: File) {
        self.dirty = true;
        if let Err(why) = file.start_afresh(&self.places.root) {
            tg::log('E', &format!("{file:?}: the damaged file is not moved aside: {why}"));
            let is_taken = why.kind() == std::io::ErrorKind::WouldBlock;
            return self.say(if is_taken { "Not possible: file in use" } else { "Not possible: storage error" });
        }
        tg::log('I', &format!("{file:?}: a new file begins ({})", self.by()));
        self.read_file(file);
    }
}
