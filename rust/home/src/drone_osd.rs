//! The OSD that a drone has for itself: which of Home's OSD settings that are, and how they are laid over those of its receiver. All that is
//! drawn by Home. "OSD timeout" is not there: the receivers read it themselves, for all drones.
//!
//! Another setting is one more line in [`more`].

use crate::channels::Source;
use crate::osd_set::{Choice, Edge, Hud, Look, OsdSet, Side, Sign, Size, Style, Theme, When, RECEIVERS, STEPS};
use crate::own_set::Values;
use crate::scan::number;

/// One setting: its key in the drone's file, what it is for this receiver in the end, and how it is set there. What cannot be a value
/// changes nothing
struct Kept {
    key: &'static str,
    is_of: fn(Source) -> bool,
    get: fn(&OsdSet, usize) -> String,
    put: fn(&mut OsdSet, usize, &str),
}

fn steps(text: &str) -> Option<i32> {
    let (n, rest) = number(text)?;
    i32::try_from(n).ok().filter(|n| rest.is_empty() && (-STEPS..=STEPS).contains(n))
}

/// What cannot be a value changes nothing
fn put<T>(to: &mut Option<T>, value: Option<T>) {
    if value.is_some() {
        *to = value;
    }
}

fn set(all: &OsdSet, at: usize) -> crate::osd_set::Set {
    all.of(RECEIVERS[at].0)
}

fn any(_: Source) -> bool {
    true
}

/// Those that can have fpvOS's look
fn hud(of: Source) -> bool {
    Hud { look: Look::Fpvos, ..Hud::default() }.is_for(of)
}

/// Besides the signs, of this receiver
fn more(at: usize) -> impl Iterator<Item = Kept> {
    [
        Kept { key: "place", is_of: any, get: |s, i| set(s, i).place.word().into(), put: |s, i, v| put(&mut s.own[i].place, Edge::read(v)) },
        Kept { key: "side", is_of: any, get: |s, i| set(s, i).side.word().into(), put: |s, i, v| put(&mut s.own[i].side, Side::read(v)) },
        Kept { key: "down", is_of: any, get: |s, i| set(s, i).down.to_string(), put: |s, i, v| put(&mut s.own[i].down, steps(v)) },
        Kept { key: "across", is_of: any, get: |s, i| set(s, i).across.to_string(), put: |s, i, v| put(&mut s.own[i].across, steps(v)) },
        Kept { key: "size", is_of: any, get: |s, i| set(s, i).size.word().into(), put: |s, i, v| put(&mut s.own[i].size, Size::read(v)) },
        Kept { key: "hud", is_of: hud, get: |s, _| s.hud.look.word().into(), put: |s, _, v| s.hud.look = Look::read(v).unwrap_or(s.hud.look) },
        Kept { key: "hud_style", is_of: hud, get: |s, _| s.hud.style.word().into(), put: |s, _, v| s.hud.style = Style::read(v).unwrap_or(s.hud.style) },
        Kept { key: "hud_theme", is_of: hud, get: |s, _| s.hud.theme.word().into(), put: |s, _, v| s.hud.theme = Theme::read(v).unwrap_or(s.hud.theme) },
    ]
    .into_iter()
    .filter(move |k| (k.is_of)(RECEIVERS[at].0))
}

/// Its place among the receivers. Over DJI's picture DJI draws, and there is none
pub fn place(source: Source) -> Option<usize> {
    RECEIVERS.iter().position(|r| r.0 == source && source != Source::Dji)
}

/// What holds for this receiver now, all of it that it has
pub fn taken(all: &OsdSet, at: usize) -> Values {
    let when = set(all, at).when;
    let signs = Sign::ALL.into_iter().filter(|s| s.is_of(RECEIVERS[at].0)).map(|s| (s.key(), when[s as usize].word().to_owned()));
    signs.chain(more(at).map(|k| (k.key, (k.get)(all, at)))).collect()
}

/// The settings with this drone's over them. What it does not have, or cannot be, is as for all drones of its receiver
pub fn with(all: &OsdSet, at: usize, drone: &Values) -> OsdSet {
    let mut out = *all;
    for sign in Sign::ALL {
        put(&mut out.own[at].when[sign as usize], drone.get(sign.key()).and_then(When::read));
    }
    for k in more(at) {
        if let Some(value) = drone.get(k.key) {
            (k.put)(&mut out, at, value);
        }
    }
    out
}

/// `new`: what a page made of the settings with this drone's over them. What changed there of its receiver is the drone's from now on, all
/// else is common. "As for all" is what holds for all then: a drone has only values
pub fn split(new: &OsdSet, common: &OsdSet, at: usize, drone: &Values) -> (OsdSet, Values) {
    let mut all = *new;
    for k in more(at) {
        (k.put)(&mut all, at, &(k.get)(common, at));
    }
    all.own[at] = common.own[at];
    let before = taken(&with(&all, at, drone), at);
    let changed = taken(new, at).iter().filter(|(k, v)| before.get(k) != Some(v)).map(|(k, v)| (k, v.to_owned())).collect();
    (all, drone.over(&changed))
}

#[cfg(test)]
#[path = "drone_osd_test.rs"]
mod tests;
