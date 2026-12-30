//! Network, Web page and what else the core runs, as it tells them (os/CHANNEL.md).

use crate::field::{Field, Kind};
use crate::home::{Typed, Wish};
use crate::kit::{BAD, DIM, ON, WARN};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Off,
    Waiting,
    Starting,
    On,
    Stopping,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tone {
    #[default]
    Quiet,
    Good,
    Warning,
    Bad,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServiceRow {
    /// A text only
    pub note: bool,
    pub id: String,
    pub label: String,
    pub value: String,
    pub help: String,
    pub state: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Service {
    pub id: String,
    pub name: String,
    pub help: String,
    pub why: String,
    pub text: String,
    pub detail: String,
    pub phase: Phase,
    pub tone: Tone,
    /// `None`: the core does not say
    pub power_on: Option<bool>,
    /// It has no switch: it runs with those that it works for
    pub follows: bool,
    pub fields: Vec<Field>,
    pub rows: Vec<ServiceRow>,
}

/// One for the whole device, for everybody who wants to come in. The core tells whether there is a password, not which
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Login {
    pub user: String,
    pub has_password: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Services {
    pub list: Vec<Service>,
    /// `None`: a core from before there was one
    pub login: Option<Login>,
    /// The core was there once since Home started, and is there now
    pub seen: bool,
    pub there: bool,
}

/// Two that show the recordings to others: one name each wherever it can be read, and none that fits both
pub const BROWSER: &str = "airdrop";
pub const FOLDER: &str = "smbshare";

pub fn shown_name(id: &str, told: String) -> String {
    match id {
        BROWSER => "Web page".into(),
        FOLDER => "SMB share".into(),
        _ => told,
    }
}

/// Who may see the goggles' picture. Its link opens the video without a password
pub const SHARE: &str = "share";

/// It gives the goggles their name
pub const NETWORK: &str = "network";
const NAME: &str = "name";
/// The longest one, as Network keeps it
const NAME_MOST: usize = 20;

/// How the core calls the user name and the password, and whose they are
pub const GOGGLES: &str = "goggles";
pub const USER: &str = "user";
pub const PASSWORD: &str = "password";
const USER_MOST: usize = 20;
/// What a Wi-Fi password takes: the hotspot has it too
const PASSWORD_MOST: usize = 63;

/// The keyboards for them. The password that is set is not known here
pub fn user_name(login: &Login) -> Wish {
    Wish::Type { title: "User name".into(), text: login.user.clone(), key: USER.into(), most: USER_MOST, typed: Typed::User }
}

pub fn password() -> Wish {
    Wish::Type { title: "Password".into(), text: String::new(), key: PASSWORD.into(), most: PASSWORD_MOST, typed: Typed::Password }
}

/// The keyboard for it
pub fn rename(f: &Field) -> Wish {
    Wish::Type { title: f.label.clone(), text: f.value.clone(), key: f.key.clone(), most: NAME_MOST, typed: Typed::Goggles }
}

impl Service {
    /// Of Network: the goggles' name
    pub fn goggles_name(&self) -> Option<&Field> {
        self.fields.iter().find(|f| self.id == NETWORK && f.key == NAME)
    }

    /// A Mac or TV shows a code now. The setting that takes it
    pub fn wants_code(&self) -> Option<&Field> {
        self.fields.iter().find(|f| self.phase == Phase::On && self.text == "Enter code" && f.key == "code" && f.kind == Kind::Text)
    }

    pub fn word(&self) -> &str {
        match self.phase {
            // what is set counts, whether or not it runs now
            phase if self.follows && phase != Phase::Failed => self.fields.first().map_or("", |f| &f.value),
            Phase::On if !self.text.is_empty() => &self.text,
            Phase::Off => "Off",
            // for the card, USB, the screen
            Phase::Waiting if !self.text.is_empty() => &self.text,
            Phase::Waiting => "No network",
            Phase::Starting => "Starting",
            Phase::On => "On",
            Phase::Stopping => "Stopping",
            Phase::Failed => "Failed",
        }
    }

    pub fn color(&self) -> u32 {
        match (self.phase, self.tone) {
            (Phase::Failed, _) | (Phase::On, Tone::Bad) => BAD,
            _ if self.follows => DIM,
            (Phase::Off, _) => DIM,
            (Phase::On, Tone::Quiet | Tone::Good) => ON,
            _ => WARN,
        }
    }

    /// Beside its name: why it failed, or what it does now
    pub fn about(&self) -> &str {
        match self.phase {
            Phase::Failed => &self.why,
            _ => &self.detail,
        }
    }

    /// It sends the goggles' picture to somebody, or begins to: with a row that ends it, or, Screen mirroring to PC, while a PC watches.
    /// DJI's video service makes that picture, and it makes none while the front cameras are open (measured 2026-12-28)
    pub fn sends_picture(&self) -> bool {
        self.is_on()
            && match &*self.id {
                "airplaytv" => self.rows.iter().any(|r| r.id == "stop"),
                "screencast" => self.tone == Tone::Good,
                _ => false,
            }
    }

    /// As its switch is shown
    pub fn is_on(&self) -> bool {
        !matches!(self.phase, Phase::Off | Phase::Stopping | Phase::Failed)
    }
}

/// It says that a drone is linked (offers.rs)
pub const BACKPACK: &str = "backpack";

/// They send the goggles' whole screen to others
const SCREEN: [&str; 3] = [BROWSER, "screencast", "airplaytv"];

impl Services {
    /// Which of them others may see the screen with, now or in the next moment. When the services do not answer nobody knows
    pub fn shows_screen(&self) -> Option<&str> {
        let ends = |s: &&Service| matches!(s.phase, Phase::Off | Phase::Failed);
        let shares = self.list.iter().filter(|s| SCREEN.contains(&&*s.id)).find(|s| !ends(s)).map(|s| &*s.name);
        shares.or(self.is_gone().then_some("Network"))
    }

    pub fn goggles_name(&self) -> Option<&Field> {
        self.list.iter().find_map(Service::goggles_name)
    }

    pub fn has(&self, id: &str) -> bool {
        self.list.iter().any(|s| s.id == id)
    }

    pub fn runs(&self, id: &str) -> bool {
        self.list.iter().any(|s| s.id == id && s.is_on())
    }

    /// Its program was there, and has stopped
    pub fn is_gone(&self) -> bool {
        self.seen && !self.there
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_a_word() {
        let s = |phase, tone, text: &str| Service { phase, tone, text: text.into(), why: "why".into(), help: "help".into(), ..Service::default() };
        let on = s(Phase::On, Tone::Warning, "Press Allow");
        assert_eq!((on.word(), on.color(), on.about(), on.is_on()), ("Press Allow", WARN, "", true));
        let failed = s(Phase::Failed, Tone::Good, "x");
        assert_eq!((failed.word(), failed.color(), failed.about(), failed.is_on()), ("Failed", BAD, "why", false));
        assert_eq!(s(Phase::On, Tone::Quiet, "").word(), "On");
        let view = crate::field::tests::choice("view", "Open", &["Off", "Open"]);
        let follows = |phase| Service { follows: true, fields: vec![view.clone()], ..s(phase, Tone::Quiet, "x") };
        assert_eq!((follows(Phase::Off).word(), follows(Phase::On).word(), follows(Phase::On).color()), ("Open", "Open", DIM));
        assert_eq!((follows(Phase::Failed).word(), follows(Phase::Failed).color()), ("Failed", BAD));
    }

    #[test]
    fn who_sends_the_picture() {
        let row = |id: &str| ServiceRow { id: id.into(), ..ServiceRow::default() };
        let s = |id: &str, phase, tone, rows| Service { id: id.into(), phase, tone, rows, ..Service::default() };
        assert!(s("airplaytv", Phase::On, Tone::Quiet, vec![row("stop"), row("tv:1")]).sends_picture());
        assert!(!s("airplaytv", Phase::On, Tone::Good, vec![row("tv:1")]).sends_picture());
        assert!(s("screencast", Phase::On, Tone::Good, vec![]).sends_picture());
        assert!(!s("screencast", Phase::On, Tone::Quiet, vec![]).sends_picture());
        assert!(!s("screencast", Phase::Off, Tone::Good, vec![]).sends_picture());
        assert!(!s("airplay", Phase::On, Tone::Good, vec![row("stop")]).sends_picture());
    }
}
