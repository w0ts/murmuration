//! One setting, wherever it is kept: with tinkerglass or with a service of the core. A switch is always "on" or "off" here.

use std::borrow::Cow;

use crate::scan::number;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    Switch,
    Choice,
    Number,
    #[default]
    Text,
    Secret,
}

/// Shown only while `key` has one of these
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Only {
    pub key: String,
    /// a|b|c
    pub values: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    pub kind: Kind,
    /// It counts at once, not from the next start of the goggles
    pub live: bool,
    pub key: String,
    pub label: String,
    pub help: String,
    /// A secret's value is never here, only "set"
    pub value: String,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub unit: String,
    pub choices: Vec<String>,
    /// Its choices do not go round: one step from the first is not the last
    pub ends: bool,
    pub only: Vec<Only>,
}

/// A number with its ends, to be drawn as a slider
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slide {
    pub now: i32,
    pub min: i32,
    pub max: i32,
    pub step: i32,
}

impl Slide {
    /// Of so many steps that a held direction hurries
    pub fn is_fine(self) -> bool {
        (i64::from(self.max) - i64::from(self.min)) / i64::from(self.step.max(1)) > 20
    }

    /// Of a bar this long
    pub fn at(self, w: i32) -> i32 {
        let all = (i64::from(self.max) - i64::from(self.min)).max(1);
        ((i64::from(self.now) - i64::from(self.min)) * i64::from(w) / all) as i32
    }

    /// One of its steps, or an end
    pub fn takes(self, n: i32) -> bool {
        (self.min..=self.max).contains(&n) && (n == self.max || (i64::from(n) - i64::from(self.min)) % i64::from(self.step) == 0)
    }
}

pub fn find<'f>(fields: &'f [Field], key: &str) -> Option<&'f Field> {
    fields.iter().find(|f| f.key == key)
}

/// Options that are stored in one way and said in another
fn word<'v>(key: &str, value: &'v str) -> &'v str {
    match (key, value) {
        ("recording", "DJI (30 fps)") => "Normal video",
        ("recording", "Lossless (60 fps)") => "Best quality, large",
        ("recording", "Both") => "Both at once",
        ("hold", "Search page at once") => "Channel search",
        ("hold", "Last picture 5 s") => "Last frame 5 s",
        ("hold", "Last picture 8 s") => "Last frame 8 s",
        ("hold", "Last picture 15 s") => "Last frame 15 s",
        ("hold", "Last picture 30 s") => "Last frame 30 s",
        ("hold", "Last picture always") => "Last frame, no limit",
        (_, "Change at once") => "Switch immediately",
        (_, "Do nothing") => "Ignore",
        ("osd_font", "Letters only") => "Text only",
        ("picture", "Whole goggles view") => "Goggles view",
        ("picture", "Video feed") => "Drone view",
        (_, "dji") => "DJI",
        (_, "inav") => "INAV",
        _ => value,
    }
}

impl Field {
    pub fn is_on(&self) -> bool {
        self.value == "on"
    }

    /// Left and Right change it
    pub fn turns(&self) -> bool {
        match self.kind {
            Kind::Text | Kind::Secret => false,
            // it only says why there is none
            Kind::Choice => !self.choices.is_empty(),
            Kind::Switch | Kind::Number => true,
        }
    }

    pub fn is_shown(&self, among: &[Field]) -> bool {
        self.only.iter().all(|o| find(among, &o.key).is_none_or(|other| o.values.split('|').any(|v| v == other.value)))
    }

    /// The value one step further: choices and switches go round, a number stops at its ends. `None`: a text, or the end of a choice that has one
    pub fn next(&self, forward: bool) -> Option<String> {
        match self.kind {
            Kind::Switch => Some(if self.is_on() { "off" } else { "on" }.into()),
            Kind::Choice => {
                let n = self.choices.len();
                let next = match self.choices.iter().rposition(|c| *c == self.value) {
                    // a value that is not in the list
                    None if forward || self.ends => 0,
                    None => n.checked_sub(1)?,
                    Some(now) if self.ends => {
                        if forward {
                            now + 1
                        } else {
                            now.checked_sub(1)?
                        }
                    }
                    Some(now) if forward => (now + 1) % n,
                    Some(now) => (now + n - 1) % n,
                };
                self.choices.get(next).cloned()
            }
            Kind::Number => {
                let now = number(&self.value).map_or(0, |(n, _)| n);
                let step = i64::from(if forward { self.step } else { -self.step });
                Some(now.saturating_add(step).min(self.max.into()).max(self.min.into()).to_string())
            }
            Kind::Text | Kind::Secret => None,
        }
    }

    /// Of a number, where it is between its ends
    pub fn slide(&self) -> Option<Slide> {
        let is = self.kind == Kind::Number && self.min < self.max && self.step > 0;
        let now = number(&self.value).map_or(0, |(n, _)| n).clamp(self.min.into(), self.max.max(self.min).into());
        is.then_some(Slide { now: now as i32, min: self.min, max: self.max, step: self.step })
    }

    /// Its value as it is said
    pub fn word(&self) -> &str {
        word(&self.key, &self.value)
    }

    /// One of its choices as `say` would say it
    pub fn say_choice<'v>(&self, value: &'v str) -> Cow<'v, str> {
        capital(word(&self.key, value))
    }

    /// For people: "On", "80%", "2 s", "Not set"
    pub fn say(&self) -> Cow<'_, str> {
        match self.kind {
            Kind::Switch => if self.is_on() { "On" } else { "Off" }.into(),
            _ if self.value.is_empty() => "Not set".into(),
            Kind::Secret => "Set".into(),
            Kind::Number if self.unit == "%" => format!("{}%", self.value).into(),
            Kind::Number if !self.unit.is_empty() => format!("{} {}", self.value, self.unit).into(),
            Kind::Choice => self.say_choice(&self.value),
            _ => word(&self.key, &self.value).into(),
        }
    }
}

fn capital(s: &str) -> Cow<'_, str> {
    match s.chars().next() {
        // a name
        _ if s.starts_with("fpvOS") => s.into(),
        Some(c) if c.is_ascii_lowercase() => format!("{}{}", c.to_ascii_uppercase(), &s[1..]).into(),
        _ => s.into(),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn choice(key: &str, value: &str, choices: &[&str]) -> Field {
        let choices = choices.iter().map(|c| c.to_string()).collect();
        Field { kind: Kind::Choice, live: true, key: key.into(), label: key.into(), value: value.into(), choices, ..Field::default() }
    }

    #[test]
    fn steps() {
        let f = choice("x", "b", &["a", "b", "c"]);
        assert_eq!((f.next(true).unwrap(), f.next(false).unwrap()), ("c".into(), "a".into()));
        let f = choice("x", "gone", &["a", "b", "c"]);
        assert_eq!((f.next(true).unwrap(), f.next(false).unwrap()), ("a".into(), "c".into()));
        // as the air unit's power
        let f = |now: &str| Field { ends: true, ..choice("x", now, &["a", "b", "c"]) };
        assert_eq!((f("a").next(false), f("c").next(true)), (None, None));
        assert_eq!((f("a").next(true).unwrap(), f("b").next(false).unwrap(), f("gone").next(false).unwrap()), ("b".into(), "a".into(), "a".into()));
        assert_eq!((choice("x", "", &[]).next(true), choice("x", "", &[]).next(false)), (None, None));
        let f = Field { kind: Kind::Number, value: "95".into(), min: 0, max: 100, step: 10, unit: "%".into(), ..Field::default() };
        assert_eq!((f.next(true).unwrap(), f.next(false).unwrap(), &*f.say()), ("100".into(), "85".into(), "95%"));
        assert_eq!(Field::default().next(true), None);
    }

    #[test]
    fn said_for_people() {
        assert_eq!(choice("x", "wide", &[]).say(), "Wide");
        assert_eq!(choice("x", "°", &[]).say(), "°");
        assert_eq!(choice("recording", "Both", &[]).say(), "Both at once");
        let stored = ["Whole goggles view", "Video feed"];
        let said = stored.map(|value| choice("picture", value, &stored).say().into_owned());
        assert_eq!(said, ["Goggles view", "Drone view"]);
        assert_eq!(Field { kind: Kind::Secret, value: "set".into(), ..Field::default() }.say(), "Set");
        assert_eq!(Field::default().say(), "Not set");
    }

    #[test]
    fn shown_only_while() {
        let engine = choice("engine", "E3T", &["DSP", "E3T"]);
        let only = |values: &str| Field { only: vec![Only { key: "engine".into(), values: values.into() }], ..Field::default() };
        assert!(only("DSP|E3T").is_shown(std::slice::from_ref(&engine)));
        assert!(!only("DSP|E3").is_shown(&[engine]));
        assert!(only("DSP").is_shown(&[]));
    }
}
