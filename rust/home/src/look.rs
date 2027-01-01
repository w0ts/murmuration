//! HDZero's picture: its presets, and the five values of Custom in data/open_ofdm/picture.conf. The viewer reads both five
//! times a second.

use std::io;
use std::path::Path;

use crate::keeper;
use crate::notes::{self, field, OnDisk};
use crate::scan::number;

pub const CONF: &str = "data/open_ofdm/picture.conf";
pub const OWN: &str = "Custom";
pub const ALL: usize = 5;

pub struct Kind {
    pub key: &'static str,
    pub label: &'static str,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub neutral: i32,
    pub unit: &'static str,
}

pub const KINDS: [Kind; ALL] = [
    Kind { key: "brightness", label: "Brightness", min: -40, max: 40, step: 2, neutral: 0, unit: "" },
    Kind { key: "contrast", label: "Contrast", min: 50, max: 150, step: 5, neutral: 100, unit: "%" },
    Kind { key: "saturation", label: "Saturation", min: 0, max: 200, step: 10, neutral: 100, unit: "%" },
    Kind { key: "gamma", label: "Gamma", min: 60, max: 160, step: 5, neutral: 100, unit: "" },
    Kind { key: "warmth", label: "Warmth", min: -10, max: 10, step: 1, neutral: 0, unit: "" },
];

const PRESETS: [(&str, Look); 4] = [
    ("Natural", Look([0, 100, 100, 100, 0])),
    ("Vivid", Look([0, 110, 135, 100, 0])),
    ("Night", Look([6, 95, 90, 75, 0])),
    ("Sun", Look([0, 105, 110, 110, 0])),
];

/// A value for each of `KINDS`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look(pub [i32; ALL]);

impl Default for Look {
    fn default() -> Self {
        Self(std::array::from_fn(|i| KINDS[i].neutral))
    }
}

impl Look {
    /// What makes no sense is as if it was not there
    pub fn parse(text: &str) -> Self {
        Self(std::array::from_fn(|i| {
            let k = &KINDS[i];
            let given = field(text, k.key).and_then(number).map(|(n, _)| n.clamp(k.min.into(), k.max.into()) as i32);
            given.unwrap_or(k.neutral)
        }))
    }

    pub fn text(&self) -> String {
        KINDS.iter().zip(self.0).map(|(k, v)| format!("{}={v}\n", k.key)).collect()
    }

    /// `None`: Custom, or none that is known
    pub fn preset(name: &str) -> Option<Self> {
        PRESETS.iter().find(|(n, _)| *n == name).map(|(_, l)| *l)
    }

    pub fn step(self, which: usize, by: i32) -> Self {
        let k = &KINDS[which];
        Self(std::array::from_fn(|i| if i == which { (self.0[i] + by * k.step).clamp(k.min, k.max) } else { self.0[i] }))
    }

    pub fn with(self, which: usize, v: i32) -> Self {
        Self(std::array::from_fn(|i| if i == which { v.clamp(KINDS[i].min, KINDS[i].max) } else { self.0[i] }))
    }

    pub fn say(&self, which: usize) -> String {
        let (k, v) = (&KINDS[which], self.0[which]);
        match k.key {
            "gamma" => format!("{}.{:02}", v / 100, v % 100),
            _ if k.neutral == 0 && v != 0 => format!("{v:+}{}", k.unit),
            _ => format!("{v}{}", k.unit),
        }
    }

    /// Percent of its way
    pub fn part(&self, which: usize) -> i32 {
        let k = &KINDS[which];
        (self.0[which] - k.min) * 100 / (k.max - k.min)
    }

    pub(crate) fn on_disk(file: &Path) -> OnDisk {
        notes::on_disk(file, 1023, |key| KINDS.iter().any(|k| k.key == key))
    }

    /// `None`: it is there and cannot be read. Nobody writes over it then
    pub fn load(root: &Path) -> Option<Self> {
        Self::on_disk(&root.join(CONF)).text().map(|text| Self::parse(&text))
    }

    pub fn store(&self, root: &Path) -> io::Result<()> {
        let file = root.join(CONF);
        notes::make_way(&file, &Self::on_disk(&file))?;
        keeper::store(&file, self.text(), None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        let l = Look::parse("gamma=9999\nwarmth=x\nbrightness=-12\n");
        assert_eq!(l, Look([-12, 100, 100, 160, 0]));
        assert_eq!(Look::parse(&l.text()), l);
        assert_eq!((l.say(0), l.say(1), l.say(3), l.step(4, 3).say(4)), ("-12".into(), "100%".into(), "1.60".into(), "+3".into()));
        assert_eq!((l.step(0, -99).0[0], l.part(0), l.part(3)), (-40, 35, 100));
    }

    #[test]
    fn presets() {
        assert_eq!((Look::preset("Vivid").unwrap().0[2], Look::preset(OWN)), (135, None));
    }
}
