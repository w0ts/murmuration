//! Settings, Receivers, "OSD": what the goggles show over a receiver's picture, for all receivers and for each one, and
//! the fonts of the OSD in DJI's.

use home_ui::Key;

use crate::channels::Source;
use crate::field::Field;
use crate::group;
use crate::home::{Home, Place, Wish};
use crate::osd_set::{Choice, OsdSet, Own, Sign, RECEIVERS, STEPS};
use crate::rows::{Page, Row};

const PLACE: i32 = 1;
const SIDE: i32 = 2;
const DOWN: i32 = 3;
const ACROSS: i32 = 4;
const SIZE: i32 = 5;
const OWN: i32 = 10;
const SIGN: i32 = 20;
/// Home as a part
const HOME: &str = "home";

/// Over DJI's picture only when that is switched on (dji_strip in Home's own settings)
fn is_there(h: &Home, source: Source, part: &str) -> bool {
    match source {
        Source::Dji => h.parts.find(HOME).and_then(|p| p.field("dji_strip")).is_some_and(Field::is_on),
        _ => h.parts.has(part),
    }
}

/// Which page: 0 is all receivers, then RECEIVERS
fn own_of(set: &OsdSet, at: usize) -> Option<&Own> {
    set.own.get(at.checked_sub(1)?)
}

fn steps(n: i32, less: &str, more: &str) -> String {
    match n {
        0 => "0".into(),
        ..0 => format!("{} {less}", -n),
        _ => format!("{n} {more}"),
    }
}

/// `own`: None on the page for all
fn say(own: Option<Option<String>>, all: String) -> String {
    match own {
        None => all,
        Some(Some(own)) => own,
        Some(None) => format!("Default: {all}"),
    }
}

fn place_rows<'a>(set: &OsdSet, own: Option<&Own>) -> Vec<Row<'a>> {
    let all = &set.all;
    let text = |v: &'static str| v.to_owned();
    let up = |n| steps(n, "up", "down");
    let across = |n| steps(n, "left", "right");
    vec![
        Row::new(PLACE, "Vertical position").value(say(own.map(|o| o.place.map(|v| text(v.say()))), text(all.place.say()))).turns(true),
        Row::new(SIDE, "Horizontal position").value(say(own.map(|o| o.side.map(|v| text(v.say()))), text(all.side.say()))).turns(true),
        Row::new(DOWN, "Vertical offset").value(say(own.map(|o| o.down.map(up)), up(all.down))).turns(true),
        Row::new(ACROSS, "Horizontal offset").value(say(own.map(|o| o.across.map(across)), across(all.across))).turns(true),
        Row::new(SIZE, "Size").value(say(own.map(|o| o.size.map(|v| text(v.say()))), text(all.size.say()))).turns(true),
    ]
}

fn help(sign: Sign) -> &'static str {
    match sign {
        Sign::Antennas => "Active antennas, signal",
        Sign::Level => "Analog, HDZero only",
        Sign::Battery => "Off: low-battery warning only",
        Sign::Recording => "Red dot, duration. Off: DJI icon",
        Sign::BitRate => "Digital receivers only",
        Sign::Heat | Sign::Loss => "fpvOS only",
        Sign::Latency => "Digital receivers, if reported",
        Sign::Aircraft => "DJI only",
        Sign::Picture => "720p60, PAL",
        Sign::Card => "Card-full warning always on",
        _ => "",
    }
}

/// `any`: whether one of the receivers that are there has it
fn sign_rows<'a>(set: &OsdSet, at: usize, any: impl Fn(Sign) -> bool) -> Vec<Row<'a>> {
    let own = own_of(set, at);
    let source = at.checked_sub(1).and_then(|i| RECEIVERS.get(i)).map(|r| r.0);
    let there = Sign::ALL.into_iter().filter(|s| source.map_or_else(|| any(*s), |r| s.is_of(r)));
    let row = |s: Sign| {
        let i = s as usize;
        let value = say(own.map(|o| o.when[i].map(|w| w.say().to_owned())), set.all.when[i].say().into());
        Row::new(SIGN + i as i32, s.label())
            .help(match source {
                None => help(s),
                Some(Source::Analog | Source::Hdzero) if s == Sign::Antennas => "Active antennas, signal per antenna",
                Some(_) => "",
            })
            .value(value)
            .turns(true)
    };
    there.map(row).collect()
}

fn count(own: &Own) -> usize {
    let places = [own.place.is_some(), own.side.is_some(), own.down.is_some(), own.across.is_some(), own.size.is_some()];
    own.when.iter().filter(|w| w.is_some()).count() + places.into_iter().filter(|p| *p).count()
}

pub fn page<'a>(h: &'a Home, at: usize) -> Page<'a> {
    let name = at.checked_sub(1).and_then(|i| RECEIVERS.get(i)).map(|r| r.2);
    let mut page = match name {
        None => Page::new("OSD", "All receivers. Warnings always on."),
        Some(name) => Page::new(format!("OSD: {name}"), "This receiver only"),
    };
    // while nobody knows which receivers are there: all of ours
    let there = |source, part| (source != Source::Dji && !h.parts.known) || is_there(h, source, part);
    page.rows = sign_rows(&h.osd, at, |s| RECEIVERS.iter().any(|(source, part, _)| s.is_of(*source) && there(*source, part)));
    page.rows.extend(place_rows(&h.osd, own_of(&h.osd, at)));
    if name.is_none() {
        page.rows.extend(group::fonts(h));
        let own = |(i, (source, part, name)): (usize, &(Source, &str, &'static str))| {
            let value = match count(&h.osd.own[i]) {
                0 => "Default ›".into(),
                n => format!("{n} custom ›"),
            };
            is_there(h, *source, part).then(|| Row::new(OWN + i as i32, *name).help("Overrides of common OSD settings").value(value))
        };
        page.rows.extend(RECEIVERS.iter().enumerate().filter_map(own));
    }
    page
}

/// The next of its values, around the ends. A receiver's page has "as for all" before the first
fn turned<T: Choice>(all: &mut T, own: Option<&mut Option<T>>, back: bool) {
    let n = T::ALL.len();
    let at = |v: T| T::ALL.iter().position(|r| r.0 == v).unwrap_or(0);
    let next = |i: usize, n: usize| (i + if back { n - 1 } else { 1 }) % n;
    match own {
        None => *all = T::ALL[next(at(*all), n)].0,
        Some(own) => {
            let i = next(own.map_or(0, |v| at(v) + 1), n + 1);
            *own = i.checked_sub(1).map(|i| T::ALL[i].0);
        }
    }
}

/// Up to the ends. On a receiver's page, back on what is for all it is that again
fn stepped(all: &mut i32, own: Option<&mut Option<i32>>, back: bool) {
    let by = if back { -1 } else { 1 };
    let next = |n: i32| (n + by).clamp(-STEPS, STEPS);
    match own {
        None => *all = next(*all),
        Some(own) => *own = Some(next(own.unwrap_or(*all))).filter(|n| n != all),
    }
}

fn changed(set: &OsdSet, at: usize, id: i32, back: bool) -> OsdSet {
    let mut new = *set;
    let OsdSet { all, own } = &mut new;
    let mut own = at.checked_sub(1).and_then(|i| own.get_mut(i));
    match id {
        PLACE => turned(&mut all.place, own.as_mut().map(|o| &mut o.place), back),
        SIDE => turned(&mut all.side, own.as_mut().map(|o| &mut o.side), back),
        SIZE => turned(&mut all.size, own.as_mut().map(|o| &mut o.size), back),
        DOWN => stepped(&mut all.down, own.as_mut().map(|o| &mut o.down), back),
        ACROSS => stepped(&mut all.across, own.as_mut().map(|o| &mut o.across), back),
        _ => {
            if let Some(i) = usize::try_from(id - SIGN).ok().filter(|i| *i < Sign::ALL.len()) {
                turned(&mut all.when[i], own.as_mut().map(|o| &mut o.when[i]), back);
            }
        }
    }
    new
}

pub fn press(h: &Home, at: usize, id: i32, key: Key) -> Vec<Wish> {
    match (id, key) {
        (group::BESIDE.., _) => group::press_font(h, id, key),
        (OWN..SIGN, Key::Left) => vec![],
        (OWN..SIGN, _) => vec![Wish::Enter(Place::Osd, (id - OWN) as usize + 1)],
        _ => vec![Wish::KeepOsd(Box::new(changed(&h.osd, at, id, key == Key::Left)))],
    }
}

/// How the row that leads here says what is set
pub fn row<'a>(id: i32) -> Row<'a> {
    Row::new(id, "OSD").help("Antennas, battery, bit rate, latency").value("›")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osd_set::{Side, When};

    #[test]
    fn its_own_and_back_to_what_is_for_all() {
        let set = OsdSet::default();
        let id = SIGN + Sign::Battery as i32;
        let one = changed(&set, 1, id, false);
        assert_eq!((one.own[0].when[Sign::Battery as usize], one.all), (Some(When::Always), set.all));
        assert_eq!(changed(&one, 1, id, true), set);
        assert_eq!(changed(&set, 0, SIDE, false).all.side, Side::Right);
        let moved = changed(&set, 3, DOWN, false);
        assert_eq!((moved.own[2].down, changed(&moved, 3, DOWN, true)), (Some(1), set));
    }

    /// Same settings, same values as when they were in Display
    #[test]
    fn the_fonts_are_here() {
        let h = crate::list::reach_test::installed();
        let own = h.parts.place(HOME).unwrap();
        let ids = |at| page(&h, at).rows.iter().filter(|r| r.id >= group::BESIDE).map(|r| r.id).collect::<Vec<_>>();
        let set = |id| match &press(&h, 0, id, Key::Right)[..] {
            [Wish::Set(part, all)] if *part == own => all[0].0.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(ids(0).into_iter().map(set).collect::<Vec<_>>(), ["bf_font", "inav_font", "goggles_font"]);
        assert!((1..=RECEIVERS.len()).all(|at| ids(at).is_empty()), "not for one receiver");
    }

    #[test]
    fn only_what_a_receiver_knows() {
        let h = Home::default();
        let has = |at, s: Sign| page(&h, at).rows.iter().any(|r| r.id == SIGN + s as i32);
        assert!(has(0, Sign::Latency) && has(3, Sign::Latency) && !has(1, Sign::Latency) && !has(2, Sign::BitRate) && !has(3, Sign::Level));
        assert!(has(4, Sign::Aircraft) && has(4, Sign::BitRate) && !has(4, Sign::Channel) && !has(0, Sign::Aircraft));
        assert!(has(1, Sign::Card) && has(1, Sign::Clock) && !has(4, Sign::Card) && !has(4, Sign::Clock));
    }
}
