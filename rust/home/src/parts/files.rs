//! The three files that tinkerglass's planner writes into the installed version, read as its console reads them
//! (device/core/settings/settings.c). What does not fit where C kept it is cut there, so both sides say the same.

use home_ui::contract::{FILE_INDEX, FILE_MENU, FILE_SETTINGS};
use home_ui::tg;

use super::{Entry, Part, Parts, Press, CAMERA_VIEW, HOME};
use crate::field::{Field, Kind, Only};
use crate::fpvos::held::What;
use crate::fpvos::{power, ME};
use crate::scan::{cut, number};

const PARTS: usize = 40;
const ENTRIES: usize = 8;
const FIELDS: usize = 48;
const CHOICES: usize = 16;
const ONLY: usize = 4;
const LOGS: usize = 2;
const FILE_MOST: u64 = 65_535;

/// What the user calls them; the others keep the name of their author
const NAMES: [(&str, &str); 16] = [
    ("analog", "Analog"),
    ("fpvos", "fpvOS"),
    ("open_ofdm", "HDZero"),
    ("qol", "DJI's warnings and OSD"),
    ("osd_fonts", "OSD fonts"),
    (CAMERA_VIEW, "Front camera"),
    ("bfconfig", "Betaflight setup"),
    ("pcdisplay", "PC display"),
    ("screencast", "Screen mirroring to PC"),
    ("aircraft_list", "Aircraft list filter"),
    ("core.display", "Screen"),
    ("core.menu", "Menu"),
    ("core.settings", "Console"),
    ("core.hub", "Motion sensor"),
    ("core.link", "Computer link"),
    ("core.rescue", "Rescue"),
];

/// Part, setting, choice, and the file in its assets/ that the choice needs. A try from memory leaves some out
/// (os/package/parts.json); the choice would do nothing then, so it is not offered
const NEEDS: [(&str, &str, &str, &str); 4] = [
    ("open_ofdm", "engine", "DSP 16-bit (test)", "ap_ofdm4w.bin"),
    ("open_ofdm", "broken", "Hide (cells)", "ap_ofdm4fd2.bin"),
    (HOME, "inav_font", "inav", "inav-inav.dpf"),
    (HOME, "bf_font", "inav", "bf-inav.dpf"),
];

pub(crate) fn name_of(id: &str, theirs: &str) -> String {
    NAMES.iter().find(|(of, _)| *of == id).map_or_else(|| cut(theirs, 63), |(_, name)| name).to_owned()
}

fn own(text: &str, room: usize) -> String {
    cut(text, room).to_owned()
}

fn whole(text: &str) -> i32 {
    number(text).and_then(|(n, _)| n.try_into().ok()).unwrap_or(0)
}

pub(super) fn switch(value: &str) -> String {
    if value.starts_with('1') { "on" } else { "off" }.into()
}

impl Part {
    fn setting(kind: &str, key: &str, value: &str, label: &str, more: Option<&str>) -> Option<Field> {
        let f = Field { key: own(key, 39), value: own(value, 127), label: own(label, 63), ..Field::default() };
        let options = more.map(|m| m.split('|'));
        match (kind, options) {
            ("bool", _) => Some(Field { kind: Kind::Switch, value: switch(value), ..f }),
            ("enum", Some(options)) => Some(Field { kind: Kind::Choice, choices: options.take(CHOICES).map(|o| own(o, 59)).collect(), ..f }),
            ("int", Some(mut options)) => {
                let [min, max, step] = [options.next()?, options.next()?, options.next()?].map(whole);
                let unit = options.next().map(|unit| own(unit, 11)).unwrap_or_default();
                (min < max && step > 0).then_some(Field { kind: Kind::Number, min, max, step, unit, ..f })
            }
            ("string", _) => Some(f),
            _ => None,
        }
    }

    /// A line about a setting before it
    fn about_setting(&mut self, t: &[&str]) {
        let Some(f) = t.get(2).and_then(|key| self.fields.iter_mut().find(|f| f.key == *key)) else { return };
        match t {
            ["live", ..] => f.live = true,
            ["secret", ..] => f.kind = Kind::Secret,
            ["help", _, _, help, ..] => f.help = own(help, 127),
            ["when", _, _, key, values, ..] if f.only.len() < ONLY => f.only.push(Only { key: own(key, 39), values: own(values, 127) }),
            _ => {}
        }
    }

    fn line(&mut self, t: &[&str]) {
        match t {
            ["home", _, _, _, file, _, idle, ..] => {
                self.has_status = true;
                (self.status_file, self.idle) = (own(file, 63), own(idle, 63));
            }
            ["log", _, _, file, ..] => {
                if self.logs.len() < LOGS {
                    self.logs.push((own(&self.name, 31), own(file, 63)));
                }
            }
            ["open", _, id, label, ..] => {
                if self.entries.len() < ENTRIES {
                    self.entries.push(Entry { id: own(id, 71), label: own(label, 63), ..Entry::default() });
                }
            }
            ["live" | "secret" | "when" | "help", ..] => self.about_setting(t),
            [kind, _, key, value, label, more @ ..] if self.fields.len() < FIELDS => {
                self.fields.extend(Self::setting(kind, key, value, label, more.first().copied()));
            }
            _ => {}
        }
    }

    /// The air unit's power and bandwidth are no settings of the part: its session has them. A module of before has them among its own
    fn add_held(&mut self) {
        self.fields.retain(|f| power::what(&f.key).is_none());
        let held = [What::Width, What::Power].map(|what| self.held.field(what));
        self.fields.splice(0..0, held);
    }

    /// A switch is 1 or 0 in the file, on or off here
    fn name_switches(&mut self) {
        let switches: Vec<String> = self.fields.iter().filter(|f| f.kind == Kind::Switch).map(|f| f.key.clone()).collect();
        let only = self.fields.iter_mut().flat_map(|f| f.only.iter_mut());
        only.filter(|o| o.values.len() == 1 && switches.contains(&o.key)).for_each(|o| o.values = switch(&o.values));
    }
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').filter(|l| !l.is_empty())
}

impl Parts {
    /// `has`: a file of the installed version is there
    pub fn read(index: &str, settings: &str, menu: &str, has: impl Fn(&str) -> bool) -> Self {
        let mut all = Self::default();
        lines(index).for_each(|l| all.index_line(l));
        for l in lines(settings) {
            let t: Vec<&str> = l.split('\t').take(8).collect();
            let Some(p) = t.get(1).and_then(|id| all.list.iter_mut().find(|p| p.id == *id)) else { continue };
            match &t[..] {
                ["mod", _, name, ..] => p.name = name_of(&p.id, name),
                t => p.line(t),
            }
        }
        all.list.iter_mut().for_each(Part::name_switches);
        all.list.iter_mut().filter(|p| p.id == ME).for_each(Part::add_held);
        all.drop_choices(has);
        lines(menu).for_each(|l| all.menu_line(l));
        all
    }

    pub fn load() -> Self {
        let text = |name: &str| crate::notes::beginning(&tg::installed(name), FILE_MOST).unwrap_or_default();
        // the index is the base's: it does not know the modules on /data. One may bring several parts (`core`)
        let index = tg::modules().iter().fold(text(FILE_INDEX), |all, m| {
            let list = crate::notes::beginning(&m.folder.join("list"), FILE_MOST).unwrap_or_default();
            let parts: Vec<_> = lines(&list).filter(|l| l.starts_with("mod ")).collect();
            let itself = format!("mod {} {} mod", m.name, m.version);
            format!("{all}\n{}\n", if parts.is_empty() { itself } else { parts.join("\n") })
        });
        Self::read(&index, &text(FILE_SETTINGS), &text(FILE_MENU), |name| tg::installed(name).exists())
    }

    fn index_line(&mut self, line: &str) {
        let t: Vec<&str> = line.split_ascii_whitespace().collect();
        match t[..] {
            ["version", version, ..] => (self.known, self.version) = (true, own(version, 63)),
            ["sdk", sdk, ..] => (self.known, self.sdk) = (true, own(sdk, 23)),
            ["mod", id, version, _, ..] if self.list.len() < PARTS && !self.has(id) => {
                self.list.push(Part { id: own(id, 63), name: name_of(id, id), version: own(version, 47), ..Part::default() });
            }
            _ => {}
        }
    }

    /// What a press runs
    fn menu_line(&mut self, line: &str) {
        let t: Vec<&str> = line.split('\t').take(9).collect();
        let [id, _, _, help, _, _, _, rest @ ..] = &t[..] else { return };
        let Some(e) = self.list.iter_mut().flat_map(|p| p.entries.iter_mut()).find(|e| e.id == *id) else { return };
        e.help = own(help, 127);
        match rest {
            ["action", ..] => e.kind = Press::Action,
            ["toggle", state] if !state.is_empty() && !state.contains("..") => (e.kind, e.state) = (Press::Switch, own(state, 127)),
            _ => {}
        }
    }

    fn drop_choices(&mut self, has: impl Fn(&str) -> bool) {
        for (part, key, choice, file) in NEEDS {
            let folder = format!("mods/{part}/assets");
            if !has(&folder) || has(&format!("{folder}/{file}")) {
                continue;
            }
            let p = self.list.iter_mut().find(|p| p.id == part);
            if let Some(f) = p.and_then(|p| p.fields.iter_mut().find(|f| f.key == key)) {
                f.choices.retain(|c| c != choice);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_without_its_file_is_not_offered() {
        let index = "version 1\nmod home 1 x\nmod open_ofdm 1 x\n";
        let settings = "enum\thome\tinav_font\tinav\tOSD font, INAV\tdji|inav|uploaded\n\
            enum\thome\tbf_font\tdji\tOSD font, Betaflight\tdji|inav\n\
            enum\topen_ofdm\tbroken\tOff\tBroken\tOff|Hide (cells)\n";
        let offered = |there: &[&str]| {
            let all = Parts::read(index, settings, "", |name| there.contains(&name));
            let of = |part: &str, key: &str| all.find(part).unwrap().field(key).unwrap().choices.join(" ");
            [of(HOME, "inav_font"), of(HOME, "bf_font"), of("open_ofdm", "broken")]
        };
        let (home, hdzero) = ("mods/home/assets", "mods/open_ofdm/assets");
        assert_eq!(offered(&[home, hdzero]), ["dji uploaded", "dji", "Off"]);
        let inav = "mods/home/assets/inav-inav.dpf";
        assert_eq!(offered(&[home, inav, hdzero]), ["dji inav uploaded", "dji", "Off"]);
        assert_eq!(offered(&[home, "mods/home/assets/bf-inav.dpf", hdzero]), ["dji uploaded", "dji inav", "Off"]);
        assert_eq!(offered(&[]), ["dji inav uploaded", "dji inav", "Off Hide (cells)"], "nothing can be told");
    }
}
