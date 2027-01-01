//! A plugin is a set of functions that the core calls. It calls the core back through [`Core`].
//!
//! ```no_run
//! use tg_plugin::{Core, Info, Plugin, Result, Tone};
//!
//! struct Hello;
//!
//! impl Plugin for Hello {
//!     fn info() -> Info { Info::new("Hello", "Says hello") }
//!     fn start(core: &mut Core) -> Result<Self> {
//!         core.status(Tone::Good, "Hello", "");
//!         Ok(Hello)
//!     }
//! }
//!
//! fn main() -> std::process::ExitCode { tg_plugin::run::<Hello>() }
//! ```
//!
//! Every plugin runs apart from the core and from other plugins: one that crashes or hangs ends alone.

pub mod login;
pub mod name;
mod run;
pub mod version;
pub mod wire;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use run::{own_file, pack, run, Packed};

/// Any error ends the start; its text is shown to the user.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The functions of a plugin. Only `info` and `start` are required. None of them may block for long: a plugin that
/// does not come back within [`wire::HANG`] is ended, together with every program it started. That can happen at any time,
/// so `start` first clears up what an earlier run may have left.
pub trait Plugin: Sized {
    fn info() -> Info;
    /// Switched on. What it needs is there already.
    fn start(core: &mut Core) -> Result<Self>;
    /// Regularly while it is on, every [`Info::tick`].
    fn tick(&mut self, _core: &mut Core) {}
    /// The user changed a setting; [`Core::setting`] has the new value already.
    fn setting(&mut self, _core: &mut Core, _key: &str) {}
    /// The network came, changed or went.
    fn network(&mut self, _core: &mut Core) {}
    /// The user pressed a row of its page.
    fn pressed(&mut self, _core: &mut Core, _row: &str) {}
    /// Switched off, or the core is gone: give everything back.
    fn stop(self) {}
    /// Instead of `stop`, for a plugin that may not manage to: the user sees the error's text.
    fn end(self) -> Result<()> {
        self.stop();
        Ok(())
    }
    /// Not in the running plugin, which crashed, hung or was ended by force: gives back what such a run may have left in the
    /// system. Only with [`Info::clears`]; it has 5 s, and a file that is not there is no error. An error is only logged.
    fn clear(_folder: &Path) -> Result<()> {
        Ok(())
    }
    /// Not in the running plugin: a program it started has run the plugin's file, see [`own_file`].
    fn called(_args: &[String]) -> Result<()> {
        Err("This plugin is not called by programs".into())
    }
}

/// What the core knows about a plugin without running it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Info {
    pub name: String,
    pub help: String,
    /// The version of this interface it was built with.
    pub interface: u32,
    pub needs: Vec<Need>,
    /// It makes these available to others, see [`Core::give_network`].
    pub gives: Vec<Need>,
    pub settings: Vec<Setting>,
    pub tick: Duration,
    /// It changes something in the system that stays when it is ended by force, see [`Plugin::clear`].
    #[serde(default)]
    pub clears: bool,
    /// See [`Info::wants_login`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub login: bool,
    /// See [`Info::reads_card`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reads_card: bool,
    /// See [`Info::sends_screen`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sends_screen: bool,
    /// See [`Info::before_network`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub before_network: bool,
    /// See [`Info::guards_network`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guards_network: bool,
    /// See [`Info::uses_network`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uses_network: bool,
    /// See [`Info::follows`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub follows: Vec<String>,
}

/// The interface may still change until our own plugins work on it.
pub const INTERFACE: u32 = 0;

impl Info {
    pub fn new(name: &str, help: &str) -> Self {
        Info {
            name: name.into(),
            help: help.into(),
            interface: INTERFACE,
            needs: vec![],
            gives: vec![],
            settings: vec![],
            tick: Duration::from_secs(1),
            clears: false,
            login: false,
            reads_card: false,
            sends_screen: false,
            before_network: false,
            guards_network: false,
            uses_network: false,
            follows: vec![],
        }
    }
    pub fn needs(mut self, need: Need) -> Self {
        self.needs.push(need);
        self
    }
    pub fn gives(mut self, what: Need) -> Self {
        self.gives.push(what);
        self
    }
    pub fn setting(mut self, setting: Setting) -> Self {
        self.settings.push(setting);
        self
    }
    /// It lets others in with the user name and password of the whole device, see [`Core::login`]. Only then it is given them.
    pub fn wants_login(mut self) -> Self {
        self.login = true;
        self
    }
    /// It reads the card when there is one, and also runs without. The system may end it when the card goes: then it starts again.
    pub fn reads_card(mut self) -> Self {
        self.reads_card = true;
        self
    }
    /// It sends the goggles' picture to other devices. When the network was switched off, only the user starts it again.
    pub fn sends_screen(mut self) -> Self {
        self.sends_screen = true;
        self
    }
    /// It changes the Wi-Fi under the network and then works beside it. While both are on, the network starts after this one's first
    /// status, and again when this is switched on later. A status that does not come holds it up for a while only.
    pub fn before_network(mut self) -> Self {
        self.before_network = true;
        self
    }
    /// It watches over the network. Whoever starts the network, and whenever: when the user wants this one (switched on, or Auto-start
    /// and not switched off by hand) and it does not run, it is started first, and the network waits for it. One that fails or does
    /// not come holds the network up for a while only; it is `failed` then, and each start of the network tries it once more.
    pub fn guards_network(mut self) -> Self {
        self.guards_network = true;
        self
    }
    /// It serves the network while there is one, and also runs without. Switched on, it brings the network up, too; it neither waits for it nor
    /// ends with it.
    pub fn uses_network(mut self) -> Self {
        self.uses_network = true;
        self
    }
    /// It works for these others: it is on while one of them is, and has no switch and no start at power-on of its own. When it ends by
    /// itself the core starts it again after a while.
    pub fn follows(mut self, others: &[&str]) -> Self {
        self.follows = others.iter().map(|id| id.to_string()).collect();
        self
    }
    pub fn clears(mut self) -> Self {
        self.clears = true;
        self
    }
    pub fn tick(mut self, every: Duration) -> Self {
        self.tick = every;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Need {
    /// The core switches it on.
    Network,
    /// The SD card, and not lent to a computer.
    Card,
    /// A computer on the USB cable.
    Usb,
    /// Free, and no aircraft that needs it. Only looked at before the start: then the plugin has it, and looks itself.
    Screen,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setting {
    pub key: String,
    pub label: String,
    pub kind: Kind,
    pub default: String,
    /// A line below it.
    #[serde(default)]
    pub help: String,
    /// Only shown while each of these settings has this value.
    #[serde(default)]
    pub only_with: Vec<(String, String)>,
    /// When that setting is emptied, this one is forgotten too.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub goes_with: String,
    /// See [`Setting::unsure`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsure: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Switch,
    Choice(Vec<String>),
    Number { min: i64, max: i64, step: i64 },
    Text { secret: bool },
}

impl Setting {
    pub fn switch(key: &str, label: &str, on: bool) -> Self {
        Self::new(key, label, Kind::Switch, if on { "on" } else { "off" })
    }
    /// The first choice is the default.
    pub fn choice(key: &str, label: &str, choices: &[&str]) -> Self {
        let all = choices.iter().map(|c| c.to_string()).collect();
        Self::new(
            key,
            label,
            Kind::Choice(all),
            choices.first().unwrap_or(&""),
        )
    }
    pub fn number(key: &str, label: &str, min: i64, max: i64, default: i64) -> Self {
        Self::new(
            key,
            label,
            Kind::Number { min, max, step: 1 },
            &default.to_string(),
        )
    }
    pub fn text(key: &str, label: &str, default: &str) -> Self {
        Self::new(key, label, Kind::Text { secret: false }, default)
    }
    /// Never shown and never logged.
    pub fn secret(key: &str, label: &str) -> Self {
        Self::new(key, label, Kind::Text { secret: true }, "")
    }
    fn new(key: &str, label: &str, kind: Kind, default: &str) -> Self {
        let (key, label, default) = (key.into(), label.into(), default.into());
        Setting {
            key,
            label,
            kind,
            default,
            help: String::new(),
            only_with: vec![],
            goes_with: String::new(),
            unsure: None,
        }
    }
    pub fn help(mut self, text: &str) -> Self {
        self.help = text.into();
        self
    }
    pub fn only_with(mut self, key: &str, value: &str) -> Self {
        self.only_with.push((key.into(), value.into()));
        self
    }
    /// For the password of a name: nothing of it stays when the user empties the name.
    pub fn goes_with(mut self, key: &str) -> Self {
        self.goes_with = key.into();
        self
    }
    /// Its value while nobody can tell what the user chose, because that is damaged or cannot be read. For one whose default opens, sends
    /// or records something: the user may have closed it. Goggles where nothing was chosen yet have the default.
    pub fn unsure(mut self, value: &str) -> Self {
        self.unsure = Some(value.into());
        self
    }
    /// Whether the core may store this value.
    pub fn allows(&self, value: &str) -> bool {
        match &self.kind {
            Kind::Switch => value == "on" || value == "off",
            Kind::Choice(all) => all.iter().any(|c| c == value),
            Kind::Number { min, max, .. } => value
                .parse::<i64>()
                .is_ok_and(|n| (min..=max).contains(&&n)),
            Kind::Text { .. } => value.len() <= 256 && !value.contains(['\n', '\0']),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tone {
    #[default]
    Quiet,
    Good,
    Warning,
    Bad,
}

/// The icon's colour, a word for the home screen, and a line below it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub tone: Tone,
    pub text: String,
    pub detail: String,
}

/// A page made of our blocks. Pages a plugin draws itself come later.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub note: String,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub label: String,
    /// What a press does or costs, in a few words: at the foot of the page while the row is in focus. Empty when the label says it.
    pub help: String,
    /// In the row: how it is now, or why it cannot be used.
    #[serde(default)]
    pub state: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Network {
    pub address: String,
    /// The name the system has for it, such as `wlan0`.
    pub interface: String,
    /// The goggles' own, for everybody who sees them there, see [`name`]. It may change while the network stays.
    #[serde(default)]
    pub name: String,
    /// What they want to be called, for `<host>.local`. Another device may have it: see `names`.
    #[serde(default)]
    pub host: String,
    /// What only these goggles have. A service says that it is at `<device>.local`: it stays, whatever happens to the others.
    #[serde(default)]
    pub device: String,
    /// The goggles answer to each `<name>.local` now, and nobody else says that it has one. The easiest first.
    #[serde(default)]
    pub names: Vec<String>,
    /// The user wants no login on the web page here. `None`: it asks for one.
    #[serde(default)]
    pub trusted: Option<Trusted>,
}

/// Who is to be asked, each time, whether the goggles are still in the network that the user trusts. See `tg_sys::wifi`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trusted {
    /// The control socket of wpa_supplicant or hostapd.
    pub socket: PathBuf,
    /// The network's number with wpa_supplicant. `None`: it is the goggles' own hotspot.
    pub network: Option<usize>,
}

pub type Settings = BTreeMap<String, String>;

/// See [`Core::is_network_off`].
pub const NETWORK_OFF_KEY: &str = "network.off";

/// What a plugin can ask of the core.
pub struct Core {
    out: wire::Out,
    settings: Settings,
    network: Option<Network>,
    folder: PathBuf,
    failed: bool,
    rests: bool,
}

impl Core {
    /// Shown on the home screen.
    pub fn status(&mut self, tone: Tone, text: &str, detail: &str) {
        let status = Status {
            tone,
            text: text.into(),
            detail: detail.into(),
        };
        self.out.send(&wire::ToCore::Status(status));
    }
    /// The rows of its page, below its settings.
    pub fn page(&mut self, page: Page) {
        self.out.send(&wire::ToCore::Page(page));
    }
    /// Empty for a setting that is not in its [`Info`].
    pub fn setting(&self, key: &str) -> &str {
        self.settings.get(key).map_or("", String::as_str)
    }
    /// Changes its own settings, all of these or none. As when the user does it, [`Plugin::setting`] hears of each: until then
    /// the old ones count.
    pub fn change(&mut self, settings: Settings) {
        self.out.send(&wire::ToCore::Settings(settings));
    }
    pub fn is_on(&self, key: &str) -> bool {
        self.setting(key) == "on"
    }
    /// With [`Info::wants_login`]. `None`: the user has set no password, so nobody may come in. Of a change [`Plugin::setting`] hears.
    pub fn login(&self) -> Option<login::Login> {
        let password = self.setting(login::PASSWORD_KEY);
        (!password.is_empty()).then(|| login::Login {
            user: self.setting(login::USER_KEY).into(),
            password: password.into(),
        })
    }
    /// `None`: there is no network now.
    pub fn network(&self) -> Option<&Network> {
        self.network.as_ref()
    }
    /// With [`Info::uses_network`]: it is off, not only out of reach. Of a change [`Plugin::setting`] hears, as
    /// [`NETWORK_OFF_KEY`].
    pub fn is_network_off(&self) -> bool {
        self.is_on(NETWORK_OFF_KEY)
    }
    /// For the plugin that makes the network ([`Info::gives`]): everyone else learns about it from the core.
    pub fn give_network(&mut self, network: Option<Network>) {
        self.out.send(&wire::ToCore::Network(network));
    }
    /// A folder of its own for the files it needs while it runs. What an earlier run left is still there.
    pub fn folder(&self) -> &Path {
        &self.folder
    }
    pub fn log(&mut self, text: &str) {
        self.out.send(&wire::ToCore::Log(text.into()));
    }
    /// With [`Info::before_network`]: it needs the Wi-Fi once more before the network has it. The core starts both again, in order.
    /// Once in ten minutes at most, unless the user `pressed` for it.
    pub fn again(&mut self, pressed: bool) {
        self.out.send(&wire::ToCore::Again { pressed });
    }
    /// It is done: the core switches it off.
    pub fn close(&mut self) {
        self.out.send(&wire::ToCore::Close);
    }
    /// It has nothing to do until the user presses a row: its process ends, with [`Plugin::stop`], and starts for the next press. It is
    /// on all that time, with its last status and page, so say it only when neither can become wrong without a press, and when nothing
    /// it knows would be missed. A change of a setting or the network does not start it. One that others need goes on.
    pub fn rest(&mut self) {
        self.rests = true;
    }
    /// It cannot go on: it is switched off, and the user sees why.
    pub fn fail(&mut self, why: &str) {
        self.out.send(&wire::ToCore::Failed(why.into()));
        self.failed = true;
    }
}
