//! What the installed version is made of, and what is kept and said about each part.

mod files;
mod live;

use std::borrow::Cow;

use home_ui::contract::{FILE_LOG, PATH_LOG, PATH_RUN};

use crate::behind::{self, BLUR, BLURS_BEFORE, BLUR_BEFORE, BLUR_PERCENT, DARKNESS, DARKNESS_BEFORE, THROUGH, THROUGH_BEFORE};
use crate::field::{self, Field, Kind};
use crate::fpvos::power::Shown;
use crate::logs::{self, Line};
use crate::region::Here;

pub(crate) use files::name_of;
pub(crate) use live::ask as request;
pub use live::screen_is_taken;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Press {
    /// Opens a program
    #[default]
    App,
    Switch,
    Action,
}

/// What a press runs
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub kind: Press,
    pub on: bool,
    /// What a press asked for, until it is so
    pub want: Option<bool>,
    /// No longer than this
    pub until: i64,
    pub id: String,
    pub label: String,
    pub help: String,
    /// The file in run/ by which one sees that it is on
    pub state: String,
}

/// tinkerglass's colours for a status
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Grey,
    Green,
    Amber,
    Red,
    Blue,
}

/// Who is connected to a part
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Peer {
    pub address: String,
    pub name: String,
    /// It watches
    pub views: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub tone: Tone,
    /// The signal's bars, 0: it does not say
    pub level: i32,
    pub value: String,
    pub detail: String,
    pub tag: String,
    pub peers: Vec<Peer>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Part {
    pub id: String,
    pub name: String,
    pub version: String,
    pub has_status: bool,
    pub status_file: String,
    /// The one that wrote the status still runs
    pub live: bool,
    /// What to say while it does not
    pub idle: String,
    pub status: Status,
    pub entries: Vec<Entry>,
    pub fields: Vec<Field>,
    /// Name and file of each log it keeps for itself
    pub logs: Vec<(String, String)>,
    /// Only fpvOS: what the air unit may do
    pub region: Option<Here>,
    /// Only fpvOS: its session's power and bandwidth
    pub held: Shown,
    /// What a slider in a browser has moved, and is not kept yet: it counts here already
    pub moved: Vec<(String, String)>,
    /// The settings that the drone that is on keeps for itself: they count here in place of the kept ones, and `set` changes them there.
    /// `None`: it has none that can be, and the kept one counts until it is changed
    pub own: Vec<(String, Option<String>)>,
    /// What is kept for all drones, of those in `own`
    pub common: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    /// The list could be read
    pub known: bool,
    pub version: String,
    /// tinkerglass's
    pub sdk: String,
    pub list: Vec<Part>,
}

/// A log and where it is
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub name: String,
    pub path: String,
    /// Empty: the log they share
    pub part: String,
}

const SOURCES: usize = 16;

impl Entry {
    pub fn value(&self) -> &'static str {
        match (self.kind, self.want, self.on) {
            (Press::App, ..) => "›",
            (Press::Action, ..) => "Run",
            (_, Some(true), _) => "Starting",
            (_, Some(false), _) => "Stopping",
            (.., true) => "On",
            _ => "Off",
        }
    }
}

impl Part {
    pub fn field(&self, key: &str) -> Option<&Field> {
        field::find(&self.fields, key)
    }

    /// Its folder in run/
    fn folder(&self) -> &str {
        self.id.strip_prefix("core.").unwrap_or(&self.id)
    }
}

impl Parts {
    pub fn find(&self, id: &str) -> Option<&Part> {
        self.list.iter().find(|p| p.id == id)
    }

    pub fn place(&self, id: &str) -> Option<usize> {
        self.list.iter().position(|p| p.id == id)
    }

    /// The program of a receiver. Before that is known: yes
    pub fn installed(&self, engine: &str) -> bool {
        !self.known || self.has(engine)
    }

    pub fn has(&self, id: &str) -> bool {
        self.find(id).is_some()
    }

    /// The shared log, then what parts write for themselves
    pub fn logs(&self) -> Vec<Source> {
        let shared = Source { name: "All logs".into(), path: format!("{PATH_LOG}/{FILE_LOG}"), part: String::new() };
        let own = self.list.iter().flat_map(|p| p.logs.iter().map(move |log| (p, log)));
        let own = own.filter(|(_, (_, file))| !file.contains("..")).map(|(p, (name, file))| Source {
            name: name.clone(),
            path: format!("{PATH_RUN}/{}/{file}", p.folder()),
            part: p.id.clone(),
        });
        std::iter::once(shared).chain(own).take(SOURCES).collect()
    }

    /// Which of them is this part's first
    pub fn log_of(&self, part: &str) -> usize {
        self.logs().iter().position(|s| s.part == part).unwrap_or(0)
    }

    /// The newest errors of all logs, `most` of them
    pub fn errors(&self, kept: &mut logs::Errors, most: usize) -> Vec<Line> {
        let mut out = Vec::new();
        for source in self.logs() {
            for line in kept.of(&source.path, most) {
                let who = if line.who.is_empty() { source.name.clone() } else { line.who.clone() };
                logs::note(&mut out, most, &Line { who, ..line.clone() });
            }
        }
        out
    }
}

/// A setting of one of the three parts of tinkerglass that Home has itself, as Home keeps it. `file`: the user's own one,
/// where a choice means it
pub struct Own {
    pub part: &'static str,
    pub key: &'static str,
    pub own: &'static str,
    pub file: &'static str,
}

const fn own(part: &'static str, key: &'static str, own: &'static str, file: &'static str) -> Own {
    Own { part, key, own, file }
}

pub const SOUNDS: &str = "sounds";
pub const FONTS: &str = "osd_fonts";
pub const BEHIND: &str = "background";
/// The blur over DJI's front cameras: no setting of its own, and not a part that the user sees
pub const CAMERA_VIEW: &str = "realview_wide";
/// Stops DJI's updater (mods/update_blocker)
pub const UPDATE_BLOCKER: &str = "tfourj_update_blocker";
/// The volume, and Off, also for DJI's warnings
pub const SOUNDS_ALL: &str = "all";
/// Home's own settings
pub const HOME: &str = "home";

/// Where one of these is installed too, it acts, and its settings count
pub const OWN: [Own; 7] = [
    own(SOUNDS, "sound", "sound", ""),
    own(SOUNDS, "volume", "volume", ""),
    own(SOUNDS, SOUNDS_ALL, SOUNDS_ALL, ""),
    own(BEHIND, "picture", "background", "background_disconnect.jpg"),
    own(FONTS, "bf_font", "bf_font", "osd_fonts-bf.dpf"),
    own(FONTS, "inav_font", "inav_font", "osd_fonts-inav.dpf"),
    own(FONTS, "goggles_font", "goggles_font", "osd_fonts.ofa"),
];

/// What was chosen in words for what is a number now: the setting, and the number. Only where there is none yet, or one that is too large now
fn numbers_before(kept: &str) -> Vec<(&'static str, i32)> {
    let lines = || kept.lines().filter_map(|l| l.split_once('='));
    let of = |key: &str| lines().rfind(|(k, _)| *k == key).map(|(_, v)| v);
    let blur = of(BLUR_PERCENT).and_then(behind::blur_of_percent).or_else(|| of(BLUR_BEFORE).and_then(behind::blur_before));
    let blur = blur.or_else(|| BLURS_BEFORE.iter().filter_map(|key| behind::blur_before(of(key)?)).max());
    let through = of(THROUGH_BEFORE).and_then(|v| v.trim().parse().ok()).or_else(|| of(DARKNESS_BEFORE).and_then(behind::through_before));
    let through = through.map(|n| behind::through_now(n, of(DARKNESS).unwrap_or_default()));
    let missing = [(BLUR, blur), (THROUGH, through)].into_iter().filter(|(key, _)| of(key).is_none());
    let too_large = of(BLUR).and_then(behind::blur_too_large);
    missing.chain([(BLUR, too_large)]).filter_map(|(key, n)| Some((key, n?))).collect()
}

/// What was chosen for one of the three parts becomes Home's, once: from then on Home has a choice of its own.
/// `kept`: Home's file of settings. `theirs`: the value that a part's setting has in its own file
pub fn adopt(parts: &Parts, kept: &str, theirs: impl Fn(&str, &str) -> Option<String>) -> Vec<(&'static str, String)> {
    let Some(home) = parts.find(HOME) else { return Vec::new() };
    let chosen = |own: &Own| kept.lines().any(|l| l.split_once('=').is_some_and(|(key, _)| key == own.own));
    let value = |own: &Own| {
        let f = home.field(own.own)?;
        let v = theirs(own.part, own.key).filter(|v| f.kind != Kind::Choice || f.choices.contains(v))?;
        Some((
            own.own,
            if f.kind != Kind::Switch {
                v
            } else if v == "0" {
                "off".into()
            } else {
                "on".into()
            },
        ))
    };
    let taken = OWN.iter().filter(|own| !parts.has(own.part) && !chosen(own)).filter_map(value);
    let numbers = numbers_before(kept).into_iter().filter(|(key, _)| home.field(key).is_some());
    taken.chain(numbers.map(|(key, n)| (key, n.to_string()))).collect()
}

/// A setting's value, for a row
pub fn said(f: &Field) -> Cow<'_, str> {
    let v = f.say();
    let ours = match &*v {
        "Stock" => "Normal",
        "Cameras" => "Front cameras",
        "Tinkerglass" => "tinkerglass",
        "My picture" => "Custom image",
        "Uploaded" => "Custom",
        _ => return v,
    };
    ours.into()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::field::tests::choice;

    pub fn part(id: &str, fields: Vec<Field>) -> Part {
        Part { id: id.into(), name: id.to_uppercase(), version: "1.0".into(), fields, ..Part::default() }
    }

    pub fn parts(list: Vec<Part>) -> Parts {
        Parts { known: true, version: "9".into(), sdk: "1".into(), list }
    }

    #[test]
    fn their_logs() {
        let logs = vec![("A".to_string(), "a.log".to_string()), ("B".into(), "../b".into()), ("C".into(), "c.log".into())];
        let p = parts(vec![part("x", vec![]), Part { logs, ..part("core.link", vec![]) }]);
        let all = p.logs();
        assert_eq!(
            all.iter().map(|s| &*s.path).collect::<Vec<_>>().join(" "),
            "/data/tinkerglass/log/tinkerglass.log /data/tinkerglass/run/link/a.log /data/tinkerglass/run/link/c.log"
        );
        assert_eq!((p.log_of("core.link"), p.log_of("x"), p.log_of("")), (1, 0, 0));
    }

    #[test]
    fn a_choice_is_taken_over_once() {
        let switch = Field { kind: Kind::Switch, key: "all".into(), ..Field::default() };
        let own = part(HOME, vec![choice("sound", "Off", &["Off", "Click"]), choice("background", "DJI", &["DJI"]), switch]);
        let theirs = |_: &str, key: &str| match key {
            "sound" => Some("Click".to_string()),
            "picture" => Some("no such choice".into()),
            "all" => Some("0".into()),
            _ => None,
        };
        let all = parts(vec![own.clone()]);
        assert_eq!(adopt(&all, "", theirs), [("sound", "Click".to_string()), ("all", "off".into())]);
        assert_eq!(adopt(&all, "x=1\nsound=Off\nwall=1\n", theirs), [("all", "off".to_string())]);
        assert_eq!(adopt(&parts(vec![own, part(SOUNDS, vec![])]), "", theirs), []);
        assert_eq!(adopt(&parts(vec![]), "", theirs), []);
    }

    #[test]
    fn words_become_numbers() {
        let number = |key: &str| Field { kind: Kind::Number, key: key.into(), max: 100, step: 10, ..Field::default() };
        let home = parts(vec![part(HOME, vec![number(BLUR), number(THROUGH)])]);
        let taken = |kept: &str| adopt(&home, kept, |_, _| None).into_iter().map(|(key, v)| format!("{key}={v} ")).collect::<String>();
        assert_eq!(taken("panel_blur=Strong\nblur=Light\n"), "blur_px=10 ", "the one of now counts, not one of the three before");
        assert_eq!(taken("panel_blur=Light\nroom_darkness=Light\nroom_blur=Medium\nbutton_blur=Off\n"), "blur_px=15 ");
        assert_eq!(taken("blur=Off\npanel_dark=Medium\n"), "blur_px=0 panel_clear=30 ");
        assert_eq!(taken("panel_darkness=Strong\nroom_darkness=Strong\n"), "", "nothing chosen: the usual ones");
        assert_eq!(taken("blur=Strong\nblur_px=12\nblur_amount=90\npanel_dark=Light\npanel_clear=0\n"), "", "once");
        // the number of before, which had a limit; and what it is with another darkness
        assert_eq!(taken("panel_dark=Light\npanel_through=100\n"), "panel_clear=60 ");
        assert_eq!(taken("panel_through=100\npanel_shade=0\n"), "panel_clear=40 ");
        assert_eq!(taken("panel_through=0\n"), "panel_clear=0 ");
        assert_eq!(taken("panel_through=100\npanel_clear=100\n"), "", "once");
        assert_eq!(taken("blur=Light\nblur_amount=100\n"), "blur_px=15 ", "percent became a radius");
        assert_eq!(taken("blur=Strong\nblur_amount=0\n"), "blur_px=0 ", "off stays off");
        assert_eq!(
            (taken("blur_px=100\n"), taken("blur_px=30\nblur=Light\n"), taken("blur_px=15\n"), taken("blur_px=25\n")),
            ("blur_px=15 ".into(), "blur_px=15 ".into(), String::new(), "blur_px=15 ".into())
        );
        assert_eq!(adopt(&parts(vec![part(HOME, vec![])]), "blur=Light\n", |_, _| None), []);
    }
}
