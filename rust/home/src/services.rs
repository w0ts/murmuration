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

/// What one that is on already says of itself while it still starts: Network, and Screen mirroring to Mac or TV
const STARTS: [&str; 4] = ["Joining", "Starting the hotspot", "Restarting", "Connecting"];

/// Who may see the goggles' picture. Its link opens the video without a password
pub const SHARE: &str = "share";
/// A Mac or TV that shows it
pub const TV: &str = "airplaytv";
/// A computer's program that shows it
pub const PC: &str = "screencast";

/// It gives the goggles their name
pub const NETWORK: &str = "network";
pub const FIREWALL: &str = "firewall";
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
            // why it did not start at power-on
            Phase::Off if !self.text.is_empty() => &self.text,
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
            // on, but for the Wi-Fi that the user switched off
            (Phase::Off, _) if self.trouble().is_some() => WARN,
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

    /// The user has it on, and it does not run: why, never "Off"
    pub fn trouble(&self) -> Option<&str> {
        match self.phase {
            Phase::Failed if !self.why.is_empty() => Some(&self.why),
            Phase::Failed | Phase::Waiting => Some(self.word()),
            Phase::Off if !self.text.is_empty() && !self.follows => Some(self.word()),
            _ => None,
        }
    }

    /// Off, and the user wants it so
    pub fn is_off(&self) -> bool {
        self.phase == Phase::Off && self.trouble().is_none()
    }

    /// It sends the goggles' picture to somebody, or begins to: with a row that ends it, or, Screen mirroring to PC, while a PC watches.
    /// Of all others, browsers and players such as VLC and OBS, Sharing knows (os/plugins/share).
    /// DJI's video service makes none while the front cameras are open (measured 2026-12-28); then the feed's program does (not in this source), unless it is off
    /// (`tg_panel::camera_share`)
    pub fn sends_picture(&self) -> bool {
        self.is_on()
            && match &*self.id {
                TV => self.rows.iter().any(|r| r.id == "stop"),
                "screencast" | SHARE => self.tone == Tone::Good,
                _ => false,
            }
    }

    /// Sharing's own setting of who may see the goggles' screen. Off, or not known: those who get it as they did before there was that
    /// setting, a TV or a PC over USB, get no picture of the front cameras (`Rules::has_room` of os/plugins/share)
    pub fn lets_see_goggles(&self) -> bool {
        self.id == SHARE && self.fields.iter().any(|f| f.key == "view" && !["", "Off"].contains(&&*f.value))
    }

    /// Sharing says that the front cameras' video cannot be made now, memory is low for example: then they close, as without that video
    pub fn lacks_room(&self) -> bool {
        self.id == SHARE && self.rows.iter().any(|r| r.id == "no-room")
    }

    /// It is on its way, and does not wait for anything
    pub fn starts(&self) -> bool {
        self.phase == Phase::Starting || (self.phase == Phase::On && STARTS.contains(&&*self.text))
    }

    /// As its switch is shown
    pub fn is_on(&self) -> bool {
        !matches!(self.phase, Phase::Off | Phase::Stopping | Phase::Failed)
    }
}

/// It says that a drone is linked (offers.rs)
pub const BACKPACK: &str = "backpack";

/// They send the goggles' whole screen to others
const SCREEN: [&str; 3] = [BROWSER, "screencast", TV];

impl Services {
    /// Which of them others may see the screen with, now or in the next moment. When the services do not answer nobody knows
    pub fn shows_screen(&self) -> Option<&str> {
        let ends = |s: &&Service| matches!(s.phase, Phase::Off | Phase::Failed);
        let shares = self.list.iter().filter(|s| SCREEN.contains(&&*s.id)).find(|s| !ends(s)).map(|s| &*s.name);
        shares.or(self.is_gone().then_some("Network"))
    }

    /// The network runs, and the filter that the user has on does not
    pub fn is_unfiltered(&self) -> bool {
        let filter = self.list.iter().find(|s| s.id == FIREWALL);
        self.runs(NETWORK) && filter.is_some_and(|f| f.trouble().is_some())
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
        assert_eq!(s(Phase::Off, Tone::Quiet, "").word(), "Off");
        assert_eq!((s(Phase::Off, Tone::Quiet, "").color(), s(Phase::Off, Tone::Quiet, "").trouble()), (DIM, None));
        assert_eq!((s(Phase::Off, Tone::Quiet, "Wi-Fi off").color(), s(Phase::Off, Tone::Quiet, "Wi-Fi off").trouble()), (WARN, Some("Wi-Fi off")));
        assert_eq!((failed.trouble(), s(Phase::Waiting, Tone::Quiet, "").trouble(), on.trouble()), (Some("why"), Some("No network"), None));
        let waits = s(Phase::Off, Tone::Quiet, "Wi-Fi off");
        assert_eq!((waits.word(), waits.color(), waits.about(), waits.is_on()), ("Wi-Fi off", WARN, "", false));
        let view = crate::field::tests::choice("view", "Open", &["Off", "Open"]);
        let follows = |phase| Service { follows: true, fields: vec![view.clone()], ..s(phase, Tone::Quiet, "x") };
        assert_eq!((follows(Phase::Off).word(), follows(Phase::On).word(), follows(Phase::On).color()), ("Open", "Open", DIM));
        assert_eq!((follows(Phase::Failed).word(), follows(Phase::Failed).color()), ("Failed", BAD));
    }

    /// Each word of a start is one that a service says
    #[test]
    fn what_starts() {
        let s = |phase, text: &str| Service { phase, text: text.into(), ..Service::default() };
        assert!(s(Phase::Starting, "").starts() && s(Phase::On, "Joining").starts() && s(Phase::On, "Connecting").starts());
        for (phase, text) in
            [(Phase::Off, "Starting"), (Phase::Waiting, ""), (Phase::On, "Waiting"), (Phase::On, ""), (Phase::On, "Not connected"), (Phase::Failed, "Joining")]
        {
            assert!(!s(phase, text).starts(), "{phase:?} {text}");
        }
        let plugins = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../os/plugins");
        let all: String = ["network/src/lib.rs", "network/src/settings.rs", "airplay/src/tv/mod.rs"]
            .iter()
            .map(|f| std::fs::read_to_string(plugins.join(f)).unwrap())
            .collect();
        for word in STARTS {
            assert!(all.contains(&format!("\"{word}\"")), "{word}");
        }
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
        // a browser, VLC, OBS
        assert!(s("share", Phase::On, Tone::Good, vec![]).sends_picture());
        assert!(!s("share", Phase::On, Tone::Quiet, vec![]).sends_picture());
    }

    #[test]
    fn who_may_see_the_front_cameras() {
        let s = |id: &str, key: &str, value: &str| Service {
            id: id.into(),
            fields: vec![Field { key: key.into(), value: value.into(), ..Field::default() }],
            ..Service::default()
        };
        assert!(["Password", "Open"].iter().all(|v| s("share", "view", v).lets_see_goggles()));
        for (id, key, value) in [("share", "view", "Off"), ("share", "view", ""), ("share", "feed", "Open"), ("airplaytv", "view", "Open")] {
            assert!(!s(id, key, value).lets_see_goggles(), "{id} {key}={value}");
        }
        assert!(!Service { id: "share".into(), ..Service::default() }.lets_see_goggles(), "not known");
        // the words are Sharing's
        let rules = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../os/plugins/share/src/rules.rs");
        assert!(std::fs::read_to_string(rules).unwrap().contains("(Mode::Off, \"Off\")"));
    }
}
