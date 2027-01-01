//! Restart, switch off, the rescue menu, and DJI's own system: the page and its question. Doing it is not here.

use home_ui::Key;

use crate::home::{Ground, Home, Wish};
use crate::link;
use crate::rows::{Page, Row};

/// Numbered as Home passes them on
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Do {
    Restart = 1,
    Off,
    Rescue,
    Dji,
    /// Only a computer brings Home back from it, so it is not offered until the rescue menu, the way back without one, is
    /// proven on the goggles
    DjiAlways,
    /// Our part alone starts anew, with the plugins that are chosen now (plugins.rs). Not on the page Power
    Plugins = 7,
}

struct Words {
    label: &'static str,
    help: &'static str,
    ask: &'static str,
    note: &'static str,
    yes: &'static str,
}

const CANCEL: i32 = 1;
const YES: i32 = 2;

impl Do {
    const OFFERED: [Do; 4] = [Do::Restart, Do::Off, Do::Rescue, Do::Dji];

    /// Only what is offered: a page or a press with another number is nobody's
    pub fn from_number(n: i32) -> Option<Self> {
        Self::OFFERED.into_iter().chain([Do::Plugins]).find(|d| *d as i32 == n)
    }

    fn words(self) -> Words {
        let w = |label, help, ask, note, yes| Words { label, help, ask, note, yes };
        match self {
            Do::Restart => w("Restart", "", "Restart the goggles?", "", "Restart"),
            Do::Off => w("Power off", "", "Power off the goggles?", "", "Power off"),
            Do::Rescue => {
                let help = "Previous version, plugins off";
                w("Rescue menu", help, "Restart into the rescue menu?", "One time only.", "Restart")
            }
            Do::Dji => {
                let note = "Home returns after restart. Settings kept.";
                w("DJI system until restart", "Home off, settings kept", "Start DJI system until restart?", note, "DJI system")
            }
            Do::DjiAlways => {
                let note = "Permanent. Restore from computer only. Settings kept.";
                w("DJI only, always", "Restore from computer only", "Turn Home off permanently?", note, "Turn off")
            }
            Do::Plugins => w("Restart screen", "", "Restart screen with changed plugins?", "Black for some seconds.", "Restart"),
        }
    }
}

pub fn page<'a>(h: &Home) -> Page<'a> {
    let note = if h.health.in_memory { "Temporary install: removed by restart." } else { "" };
    let mut page = Page::new("Power", note);
    page.rows = Do::OFFERED.into_iter().map(|d| Row::new(d as i32, d.words().label).help(d.words().help)).collect();
    page
}

pub fn ground_title(ground: Ground, aircraft: &str) -> String {
    let who = if aircraft.is_empty() { "DJI drone" } else { aircraft };
    match ground {
        Ground::Linked => format!("{who} connected"),
        Ground::Lost => format!("{who}: connection lost"),
        _ => "DJI drone may be connected".into(),
    }
}

/// All of these end DJI's link: with an aircraft on it, or perhaps, somebody has to say first that it is disarmed
fn ask_ground<'a>(h: &Home, w: &Words) -> Page<'a> {
    let who = ground_title(h.ground, &h.dji);
    let mut page = Page::new(w.ask, format!("{who}. {} The DJI remote loses control.", link::ASK));
    page.rows = vec![Row::new(CANCEL, "Cancel"), Row::new(YES, format!("{}. {}", link::YES, w.yes)).state(w.note)];
    page
}

pub fn sure<'a>(h: &Home, what: Do) -> Page<'a> {
    let w = what.words();
    if h.ground != Ground::Free {
        return ask_ground(h, &w);
    }
    let lost = h.health.in_memory && !matches!(what, Do::Off | Do::Rescue | Do::Plugins);
    let note = if lost { "Temporary install: removed by restart." } else { w.note };
    let mut page = Page::new(w.ask, if h.receives().is_some() { format!("Video stops. {note}") } else { note.into() });
    page.rows = vec![Row::new(CANCEL, "Cancel"), Row::new(YES, w.yes)];
    page
}

pub fn press(id: i32, key: Key) -> Vec<Wish> {
    Do::OFFERED.into_iter().find(|d| *d as i32 == id && key == Key::Ok).map_or(vec![], |d| vec![Wish::Power(d)])
}

pub fn press_sure(what: Do, id: i32, key: Key) -> Vec<Wish> {
    match (key, id) {
        (Key::Ok, YES) => vec![Wish::PowerYes(what)],
        (Key::Ok, _) => vec![Wish::Leave],
        _ => vec![],
    }
}
