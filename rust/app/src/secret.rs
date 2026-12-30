//! `run/home/secret` is there while the picture has the user name or a password in it. The web server (os/plugins/airdrop/src/serve.rs)
//! shows such a picture only to who has logged in.

use std::path::Path;
use std::{fs, io};

use home_pages::home::{Place, Typed};
use home_pages::services::{Service, FOLDER, NETWORK, SHARE};
use home_pages::web::LINKS;
use home_ui::tg;

use crate::App;

/// The picture before, and DJI's video of it, are still on their way
const LINGERS_MS: i64 = 1500;
/// The hotspot's own password, as Wi-Fi's page has it
const PASSWORD_ROW: &str = "password";

#[derive(Default)]
pub(crate) struct Secret {
    /// The file is there. `None`: not known, an earlier run may have left it
    said: Option<bool>,
    last: i64,
    is_told: bool,
}

/// It may not be there at all
fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(why) if why.kind() != io::ErrorKind::NotFound => Err(why),
        _ => Ok(()),
    }
}

fn is_secret(s: &Service) -> bool {
    let has = |row: &str| s.rows.iter().any(|r| r.id == row);
    match &*s.id {
        FOLDER => true,
        NETWORK => has(PASSWORD_ROW),
        SHARE => LINKS.iter().any(|(link, _)| has(link)),
        _ => false,
    }
}

impl App {
    fn shows_secret(&self) -> bool {
        match self.place {
            Place::System => true,
            Place::Name => self.typing.secret || matches!(self.typed, Some((Typed::User | Typed::Password, _))),
            Place::Service => self.core.now.list.get(self.at).is_some_and(is_secret),
            _ => false,
        }
    }

    /// Before each picture, and every round
    pub(crate) fn secret_step(&mut self) {
        let shows = self.shows_secret();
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

#[cfg(test)]
mod tests {
    use super::*;
    use home_pages::services::ServiceRow;

    #[test]
    fn a_page_with_a_password_or_the_link() {
        let of = |id: &str, row: &str| Service { id: id.into(), rows: vec![ServiceRow { id: row.into(), ..ServiceRow::default() }], ..Service::default() };
        for (id, row, is) in [
            (NETWORK, PASSWORD_ROW, true),
            (NETWORK, "signal", false),
            (SHARE, "link", true),
            (SHARE, "link-feed", true),
            (SHARE, "address", false),
            (FOLDER, "", true),
            ("airplay", "link", false),
        ] {
            assert_eq!(is_secret(&of(id, row)), is, "{id} {row}");
        }
    }
}
