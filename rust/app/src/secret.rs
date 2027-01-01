//! `run/home/secret` is there while the picture has the user name, a password, a link or the wearer's room in it. Sharing
//! (os/plugins/share) and the web server show such a picture only to who has logged in, or is on the cable.

use std::path::Path;
use std::{fs, io};

use home_pages::behind::ROOM;
use home_pages::home::{Place, Typed};
use home_pages::services::FOLDER;
use home_ui::tg;

use crate::App;

/// The picture before, and DJI's video of it, are still on their way
const LINGERS_MS: i64 = 1500;

#[derive(Default)]
pub(crate) struct Secret {
    /// The file is there. `None`: not known, an earlier run may have left it
    said: Option<bool>,
    last: i64,
    /// Since when what an earlier Home has left on the screen is gone
    covered: Option<i64>,
    is_told: bool,
    /// Which service's page, and the row of it that the user wants to see
    uncovered: Option<(usize, String)>,
}

/// It may not be there at all
fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(why) if why.kind() != io::ErrorKind::NotFound => Err(why),
        _ => Ok(()),
    }
}

impl App {
    fn shows_secret(&self) -> bool {
        // the front camera for a photo. Without the setting it is open for that only, and closes a moment after the page
        if self.room.is_shown() && self.own_setting(ROOM) != "on" {
            return true;
        }
        match self.place {
            Place::System | Place::Shoot | Place::Crop => true,
            // only names are for everybody: a new kind of text is hidden until it is written here
            Place::Name => self.typing.secret || !matches!(self.typed, Some((Typed::Name | Typed::RadioName | Typed::Goggles, _))),
            // a folder has the user name; the others have stars in place of a password or link
            Place::Service => self.uncovered().is_some() || self.core.now.list.get(self.at).is_some_and(|s| s.id == FOLDER),
            _ => false,
        }
    }

    /// The row of this page whose password or link is not covered
    pub(crate) fn uncovered(&self) -> Option<&str> {
        let here = self.secret.uncovered.as_ref().filter(|(at, _)| self.place == Place::Service && *at == self.at);
        here.map(|(_, row)| &**row)
    }

    /// Pressed again it is covered again
    pub(crate) fn uncover(&mut self, row: String) {
        let is_open = self.uncovered() == Some(&row);
        self.secret.uncovered = (!is_open).then_some((self.at, row));
        self.dirty = true;
    }

    /// An earlier Home may have ended with a password on the screen. Its file stays until our first picture is out, and the one before has
    /// gone everywhere. Without the screen we draw nothing, maybe for hours: then another program's picture is there
    fn may_be_left(&mut self) -> bool {
        if self.screen.is_some() && !self.drew {
            self.secret.covered = None;
            return true;
        }
        self.now - *self.secret.covered.get_or_insert(self.now) < LINGERS_MS
    }

    /// Before each picture, and every round
    pub(crate) fn secret_step(&mut self) {
        // who comes back finds stars
        if self.uncovered().is_none() {
            self.secret.uncovered = None;
        }
        let shows = self.shows_secret();
        if !shows && self.secret.said.is_none() && self.may_be_left() {
            return;
        }
        if shows {
            self.secret.last = self.now;
        }
        let wanted = shows || self.secret.said == Some(true) && self.now - self.secret.last < LINGERS_MS;
        if self.secret.said == Some(wanted) {
            return;
        }
        let path = self.places.root.join("run/home/secret");
        let done = if wanted { fs::write(&path, "") } else { remove(&path) };
        match done {
            Ok(()) => self.secret.said = Some(wanted),
            // it is tried again each round
            Err(why) if !std::mem::replace(&mut self.secret.is_told, true) => tg::log('W', &format!("run/home/secret: {why}")),
            Err(_) => {}
        }
    }
}
