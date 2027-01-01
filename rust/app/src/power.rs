//! What the Power page asks for, as tinkerglass's console does it.

use std::process::{Command, Stdio};

use home_pages::home::Place;
use home_pages::power::Do;
use home_pages::scan::cut;
use home_pages::{health, notes, plugins};
use home_ui::contract::{FILE_DISABLED, FILE_STOP_REQ, FILE_SWITCH_REQ, FILE_TGD, PATH_RUN, PATH_STATE};
use home_ui::tg;

use crate::App;

/// The supervisor may need so long; Home does nothing else meanwhile
const RESCUE_MS: u32 = 10_000;
const SAID: usize = 89;

fn request(folder: &str, file: &str, text: &str) -> bool {
    let path = tg::path(&format!("{folder}/{file}"));
    notes::store(&path, text).inspect_err(|why| tg::log('E', &format!("cannot write {}: {why}", path.display()))).is_ok()
}

/// Or why not, in the supervisor's words; `missing` when it says nothing
pub(crate) fn ask_tgd(what: &[&str], missing: &str) -> Result<(), String> {
    let asked = Command::new(tg::installed(FILE_TGD)).args(what).stdin(Stdio::null()).stderr(Stdio::inherit()).output();
    let asked = asked.map_err(|_| missing)?;
    if asked.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&asked.stdout);
    let line = cut(said.lines().next().unwrap_or_default(), SAID);
    let mut letters = line.chars();
    Err(letters.next().map_or(missing.into(), |first| format!("{}{}", first.to_ascii_uppercase(), letters.as_str())))
}

impl App {
    fn rescue(&mut self) -> String {
        self.takes(RESCUE_MS);
        // it decides whether the next power-on gets there
        let asked = ask_tgd(&["rescue"], "Rescue menu not available");
        self.takes(0);
        match asked {
            Err(why) => why,
            Ok(()) if self.goes_off(false) => "Restarting to rescue menu".into(),
            Ok(()) => "Rescue menu opens at next restart".into(),
        }
    }

    /// Whether that is on its way
    fn goes_off(&mut self, off: bool) -> bool {
        let goes = tg::power(off);
        if goes {
            self.receive.ended_in_order();
        }
        goes
    }

    fn do_it(&mut self, what: Do) -> String {
        let said = match what {
            Do::Rescue => return self.rescue(),
            Do::Restart if self.goes_off(false) => "Restarting",
            Do::Restart => "Restart failed",
            Do::Off if self.goes_off(true) => "Powering off",
            Do::Off => "Power-off failed",
            Do::Dji | Do::DjiAlways if !tg::session_runs() => "Not available",
            Do::DjiAlways if !request(PATH_STATE, FILE_DISABLED, "disabled\n") => "Not turned off: storage error",
            Do::Dji | Do::DjiAlways if request(PATH_RUN, FILE_STOP_REQ, "stop\n") => "Starting DJI system",
            Do::Dji => "Not stopped",
            Do::DjiAlways => "Off after next restart",
            // tgd takes it as after an install: the same version once more, and the plugins of now
            Do::Plugins if self.is_busy() => "Stop the receiver first",
            Do::Plugins if self.bar.recorder.somebody_records() => "Stop recording first",
            Do::Plugins if !tg::session_runs() || !plugins::begins() => "Restart failed",
            Do::Plugins if request(PATH_RUN, FILE_SWITCH_REQ, "switch\n") => "Restarting screen",
            Do::Plugins => {
                plugins::stays();
                "Restart failed"
            }
        };
        said.into()
    }

    pub(crate) fn ask_power(&mut self, what: Do) {
        self.health = health::load();
        self.asked = self.stands();
        self.enter(Place::Sure, what as usize);
    }

    pub(crate) fn power(&mut self, what: Do) {
        self.web_settles();
        // who is logged in has answered the question, and is not refused
        let (armed, now) = (!self.is_of_the_known() && self.says_armed(), self.stands());
        if !armed && now.is_new(self.asked) {
            (self.asked, self.sel) = (now, 0);
            return;
        }
        let said = if armed { "Drone armed. Disarm first".into() } else { self.do_it(what) };
        self.go(Place::Home, 0);
        self.say(said);
    }
}
