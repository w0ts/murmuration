//! Bandwidth, Picture, OSD on the page of a drone: a switch each. On: the values of the moment are the drone's from now on.
//!
//! The values of the moment are what is received now when this is the drone that is on, else those of all drones, and never another drone's.
//! Only what the receiver has is there.

use crate::afresh::{File, Is};
use crate::channels::Source;
use crate::drone_osd;
use crate::fleet::{Craft, OwnFile};
use crate::home::Home;
use crate::osd_set::{Choice, Look, When};
use crate::own_set::{bandwidth_key, keys, Own, Values, What, TONES};
use crate::rows::Row;
use crate::tones::{self, Tones};

/// The first of the three
const FIRST: i32 = 20;
const AGAIN: i32 = 23;

/// Before why
const NOT: &str = "Not possible";

/// Whose page it is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// The one that is on, and its bandwidth may wait for the next start
    On,
    /// Another one of the list
    Listed,
    /// One that is received and not in the list yet
    New,
}

impl Whose {
    pub fn of(h: &Home, i: usize) -> Self {
        if h.is_the_one(i) {
            Whose::On
        } else {
            Whose::Listed
        }
    }

    /// While one of the list counts as on, what the picture has is that one's
    pub fn from(self, h: &Home) -> From {
        match self {
            Whose::On => From::Picture,
            Whose::New if h.on.is_none() => From::Picture,
            _ => From::AllDrones,
        }
    }
}

/// Whose values are taken
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// What the picture has: this one is on
    Picture,
    AllDrones,
}

/// `None`: its receiver has nothing of it
fn taken(h: &Home, source: Source, what: What, from: From) -> Option<Values> {
    let part = h.parts.find(h.engine(source)?);
    let common = from == From::AllDrones;
    let of_part = |key: &&'static str| Some((*key, part?.value(key, common)?));
    let values: Values = match what {
        What::Osd => {
            let at = drone_osd::place(source)?;
            drone_osd::taken(if common { &h.common_osd } else { &h.osd }, at)
        }
        // the one that the receiver has, also when another one is set
        What::Bandwidth => {
            let runs = h.band.as_ref().filter(|_| !common && h.receives().is_some_and(|c| c.source == source));
            keys(source, what).iter().filter_map(|k| of_part(k).map(|(k, v)| (k, runs.cloned().unwrap_or(v)))).collect()
        }
        What::Picture if source == Source::Analog && part.is_some() => {
            let tones = Tones { own: h.tones.own.filter(|_| !common), ..h.tones }.now();
            std::iter::once((TONES, tones::said(tones))).chain(keys(source, what).iter().filter_map(of_part)).collect()
        }
        What::Picture => Values::default(),
    };
    (values != Values::default()).then_some(values)
}

/// The values of all drones that this one would take are in a file that could not be read: what counts now is no choice of the user's
fn unread(h: &Home, source: Source, what: What) -> Option<File> {
    match what {
        What::Osd => h.osd.is_unread.then_some(File::Osd),
        What::Picture if source == Source::Analog => h.tones.is_unread.then_some(File::Picture),
        _ => None,
    }
}

/// `None`: also while nobody knows them
fn known(h: &Home, source: Source, what: What, from: From) -> Option<Values> {
    taken(h, source, what, from).filter(|_| unread(h, source, what).is_none())
}

/// A new drone, with what is usual (What::usual)
pub fn with_usual(h: &Home, c: Craft) -> Craft {
    if h.fleet.own_file != OwnFile::Known {
        return c;
    }
    let from = Whose::New.from(h);
    let own = What::ALL.into_iter().filter(|w| w.usual()).fold(Own::default(), |own, w| own.with(w, known(h, c.source, w, from)));
    Craft { own, ..c }
}

/// With the values of now, where its switch is on
pub fn again(h: &Home, c: Craft, from: From) -> Craft {
    let own = What::ALL.into_iter().fold(c.own.clone(), |own, w| match (own.get(w).cloned(), known(h, c.source, w, from)) {
        // what this version does not know stays
        (Some(was), Some(now)) => own.with(w, Some(was.over(&now))),
        _ => own,
    });
    Craft { own, ..c }
}

fn signed(n: i32) -> String {
    if n == 0 {
        "0".into()
    } else {
        format!("{n:+}")
    }
}

/// Its values, as short as they can be said
fn said(source: Source, what: What, values: &Values) -> String {
    match what {
        What::Bandwidth => bandwidth_key(source).and_then(|k| values.get(k)).unwrap_or_default().into(),
        What::Picture => {
            let tones = values.get(TONES).and_then(tones::three);
            tones.map_or(String::new(), |[b, c, s]| format!("Brightness {}, contrast {}, colour {}", signed(b), signed(c), signed(s)))
        }
        What::Osd => {
            let is_on = |(_, v): &(&str, &str)| When::read(v).is_some_and(|w| w != When::Off);
            let place = [values.get("place"), values.get("side")].map(Option::unwrap_or_default).join(" ");
            // with fpvOS's look the place is its own
            let look = values.get("hud").and_then(Look::read).filter(|l| *l != Look::default());
            format!("{} signs, {}", values.iter().filter(is_on).count(), look.map_or(place, |l| format!("HUD {}", l.say())))
        }
    }
}

pub fn rows<'a>(h: &Home, c: &Craft, whose: Whose) -> Vec<Row<'a>> {
    let from = whose.from(h);
    let is_known = h.fleet.own_file == OwnFile::Known;
    let waits = whose == Whose::On && h.on.as_ref().is_some_and(|on| on.waits);
    let why = |file: File| format!("{NOT}: {}", file.said(h.files.is(file).max(Is::Unread)).to_lowercase().replace("osd", "OSD"));
    let row = |what: What| {
        let now = taken(h, c.source, what, from)?;
        if !is_known {
            return Some(Row::new(FIRST + what as i32, what.label()).off(why(File::Own)));
        }
        let own = c.own.get(what);
        if let Some(file) = unread(h, c.source, what).filter(|_| own.is_none()) {
            return Some(Row::new(FIRST + what as i32, what.label()).off(why(file)));
        }
        let help = match what {
            What::Bandwidth => "",
            What::Picture => "Brightness, contrast, colour, filters",
            What::Osd => "Signs, position, size",
        };
        let state = match own {
            None => format!("All drones: {}", said(c.source, what, &taken(h, c.source, what, From::AllDrones)?)),
            Some(own) => said(c.source, what, &now.over(own)) + if waits && what == What::Bandwidth { ", next start" } else { "" },
        };
        Some(Row::new(FIRST + what as i32, what.label()).help(help).state(state).value(if own.is_some() { "On" } else { "Off" }))
    };
    let mut rows: Vec<Row> = What::ALL.into_iter().filter_map(row).collect();
    // what is received is the drone's already
    let other: Vec<_> = What::ALL.into_iter().filter(|w| whose == Whose::Listed && is_known && differs(h, c, *w)).map(What::label).collect();
    rows.extend((!other.is_empty()).then(|| Row::new(AGAIN, "Save current values").help("Values of all drones").state(other.join(", "))));
    rows
}

fn differs(h: &Home, c: &Craft, what: What) -> bool {
    c.own.get(what).zip(known(h, c.source, what, From::AllDrones)).is_some_and(|(own, now)| own.over(&now) != *own)
}

/// The drone after a press on one of these rows. `None`: it is none of them
pub fn pressed(h: &Home, c: &Craft, id: i32, whose: Whose) -> Option<Craft> {
    if h.fleet.own_file != OwnFile::Known {
        return None;
    }
    let from = whose.from(h);
    if id == AGAIN {
        return (whose == Whose::Listed).then(|| again(h, c.clone(), from));
    }
    let what = What::ALL.into_iter().find(|w| FIRST + *w as i32 == id)?;
    let values = if c.own.get(what).is_some() { None } else { Some(known(h, c.source, what, from)?) };
    Some(Craft { own: c.own.with(what, values), ..c.clone() })
}

#[cfg(test)]
#[path = "drone_rows_test.rs"]
mod tests;
