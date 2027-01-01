//! Settings, Receivers, "OSD": what the goggles show over a receiver's picture, for all receivers and for each one, and
//! the timeout and the fonts of the flight controller's OSD.

use std::borrow::Cow;

use home_ui::Key;

use crate::channels::Source;
use crate::drone_osd;
use crate::field::Field;
use crate::group;
use crate::home::{Home, Place, Wish};
use crate::list::gone;
use crate::osd_set::{Choice, Look, OsdSet, Own, Sign, RECEIVERS, STEPS};
use crate::own_set::What;
use crate::rows::{Page, Row};

const PLACE: i32 = 1;
const SIDE: i32 = 2;
const DOWN: i32 = 3;
const ACROSS: i32 = 4;
const SIZE: i32 = 5;
const TIMEOUT: i32 = 6;
const HUD: i32 = 7;
const HUD_STYLE: i32 = 8;
const HUD_THEME: i32 = 9;
const OWN: i32 = 10;
const SIGN: i32 = 20;
const TIMEOUT_HELP: &str = "Hides FC OSD without new data";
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

/// The look. The place is fpvOS's own then, and so is the size
fn look_rows<'a>(set: &OsdSet, own: Option<&Own>) -> Vec<Row<'a>> {
    let mut rows = vec![Row::new(HUD, "HUD").value(set.hud.look.say()).turns(true)];
    match set.hud.look {
        Look::Murmuration => rows.extend(place_rows(set, own)),
        Look::Fpvos => rows.extend([
            Row::new(HUD_STYLE, "HUD style").value(set.hud.style.say()).turns(true),
            Row::new(HUD_THEME, "HUD theme").value(set.hud.theme.say()).turns(true),
        ]),
    }
    rows
}

/// The names of those that the user has
fn names(of: &[Source], there: &impl Fn(Source) -> bool) -> String {
    let all: Vec<_> = of.iter().filter(|s| there(**s)).map(|s| s.about().name).collect();
    all.join(", ")
}

fn help(sign: Sign, there: &impl Fn(Source) -> bool) -> Cow<'static, str> {
    let said = match sign {
        Sign::Antennas => "Active antennas, signal",
        Sign::Level => return format!("{} only", names(&[Source::Analog, Source::Hdzero], there)).into(),
        Sign::Battery => "Off: low-battery warning only",
        Sign::Recording => "Red dot, duration. Off: DJI icon",
        Sign::BitRate => "Digital receivers only",
        Sign::Heat | Sign::Loss => "fpvOS only",
        Sign::Latency => "Digital receivers, if reported",
        Sign::Aircraft => "DJI only",
        Sign::Picture => "720p60, PAL",
        Sign::Card => "Card-full warning always on",
        _ => "",
    };
    said.into()
}

/// `any`: whether one of the receivers that are there has it
/// `there`: whether this receiver is one of ours
fn sign_rows<'a>(set: &OsdSet, at: usize, there: &impl Fn(Source) -> bool) -> Vec<Row<'a>> {
    let own = own_of(set, at);
    let source = at.checked_sub(1).and_then(|i| RECEIVERS.get(i)).map(|r| r.0);
    let any = |s: Sign| RECEIVERS.iter().any(|(r, ..)| s.is_of(*r) && there(*r));
    let signs = Sign::ALL.into_iter().filter(|s| source.map_or_else(|| any(*s), |r| s.is_of(r)));
    let row = |s: Sign| {
        let i = s as usize;
        let value = say(own.map(|o| o.when[i].map(|w| w.say().to_owned())), set.all.when[i].say().into());
        Row::new(SIGN + i as i32, s.label())
            .help(match source {
                None => help(s, there),
                Some(Source::Analog | Source::Hdzero) if s == Sign::Antennas => "Active antennas, signal per antenna".into(),
                Some(_) => "".into(),
            })
            .value(value)
            .turns(true)
    };
    signs.map(row).collect()
}

fn count(own: &Own) -> usize {
    let places = [own.place.is_some(), own.side.is_some(), own.down.is_some(), own.across.is_some(), own.size.is_some()];
    own.when.iter().filter(|w| w.is_some()).count() + places.into_iter().filter(|p| *p).count()
}

/// The drone that is on, when it has its own OSD and this page is its receiver's: then the page is about the drone
fn drone_of<'h>(h: &'h Home, at: usize) -> Option<&'h str> {
    let source = h.receives()?.source;
    h.own_of(What::Osd).filter(|_| drone_osd::place(source).is_some_and(|i| i + 1 == at))
}

pub fn page<'a>(h: &'a Home, at: usize) -> Page<'a> {
    let name = at.checked_sub(1).and_then(|i| RECEIVERS.get(i)).map(|r| r.2);
    let mut page = match name {
        None => Page::new("OSD", "All receivers. Warnings always on."),
        Some(name) => Page::new(format!("OSD: {name}"), drone_of(h, at).map_or("This receiver only".into(), |drone| format!("{drone} only"))),
    };
    // while nobody knows which receivers are there: all of ours
    let there = |of: Source| RECEIVERS.iter().any(|(source, part, _)| *source == of && ((of != Source::Dji && !h.parts.known) || is_there(h, of, part)));
    let own = at.checked_sub(1).and_then(|i| RECEIVERS.get(i)).map(|r| r.0);
    if own.is_some_and(|s| s != Source::Dji && !there(s)) {
        return gone();
    }
    page.rows = sign_rows(&h.osd, at, &there);
    let look = if own == Some(Source::Analog) { look_rows } else { place_rows };
    page.rows.extend(look(&h.osd, own_of(&h.osd, at)));
    if name.is_none() {
        // Analog has it in the picture, and DJI's own is DJI's
        let digital = names(&[Source::Fpvos, Source::Hdzero], &there);
        if !digital.is_empty() {
            page.rows.push(Row::new(TIMEOUT, "OSD timeout").help(format!("{TIMEOUT_HELP}. {digital}")).value(h.osd.timeout.say()).turns(true));
        }
        page.rows.extend(group::fonts(h));
        let own = |(i, (source, part, name)): (usize, &(Source, &str, &'static str))| {
            let value = match count(&h.osd.own[i]) {
                _ if drone_of(h, i + 1).is_some() => format!("{} ›", drone_of(h, i + 1).unwrap_or_default()),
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
    let OsdSet { all, timeout, hud, own, .. } = &mut new;
    let mut own = at.checked_sub(1).and_then(|i| own.get_mut(i));
    match id {
        TIMEOUT => turned(timeout, None, back),
        HUD => turned(&mut hud.look, None, back),
        HUD_STYLE => turned(&mut hud.style, None, back),
        HUD_THEME => turned(&mut hud.theme, None, back),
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

/// Of a drone: it has a value for each, and no "as for all" among them
fn changed_for_drone(set: &OsdSet, at: usize, id: i32, back: bool) -> OsdSet {
    let all = set.of(RECEIVERS[at - 1].0);
    let one = changed(&OsdSet { all, ..*set }, 0, id, back);
    let mut new = OsdSet { all: set.all, ..one };
    new.own[at - 1] = one.all.whole();
    new
}

pub fn press(h: &Home, at: usize, id: i32, key: Key) -> Vec<Wish> {
    match (id, key) {
        (group::BESIDE.., _) => group::press_font(h, id, key),
        (OWN..SIGN, Key::Left) => vec![],
        (OWN..SIGN, _) => vec![Wish::Enter(Place::Osd, (id - OWN) as usize + 1)],
        _ if drone_of(h, at).is_some() => vec![Wish::KeepOsd(Box::new(changed_for_drone(&h.osd, at, id, key == Key::Left)))],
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

    #[test]
    fn the_look_of_analog() {
        let mut h = Home::default();
        let ids = |h: &Home, at| page(h, at).rows.iter().map(|r| r.id).filter(|id| *id < OWN).collect::<Vec<_>>();
        assert_eq!(ids(&h, 1), [HUD, PLACE, SIDE, DOWN, ACROSS, SIZE]);
        h.osd = changed(&h.osd, 1, HUD, false);
        assert_eq!(ids(&h, 1), [HUD, HUD_STYLE, HUD_THEME]);
        assert!([0, 2, 3, 4].iter().all(|at| !ids(&h, *at).contains(&HUD)), "only Analog so far");
        let value = |h: &Home, id| page(h, 1).rows.iter().find(|r| r.id == id).map(|r| r.value.to_string()).unwrap();
        assert_eq!([HUD, HUD_STYLE, HUD_THEME].map(|id| value(&h, id)), ["fpvOS", "Arena", "Kestrel"]);
        h.osd = changed(&changed(&h.osd, 1, HUD_STYLE, false), 1, HUD_THEME, true);
        assert_eq!([HUD_STYLE, HUD_THEME].map(|id| value(&h, id)), ["Canopy", "Violet"]);
        assert_eq!((changed(&h.osd, 1, HUD, true).all, h.osd.own), (OsdSet::default().all, OsdSet::default().own));
    }

    /// The drone that is on has its own: its receiver's page is about it, and each press gives it a value
    #[test]
    fn the_page_of_a_drone() {
        let mut h = Home::default();
        h.receiver.running = Some(crate::fleet::Craft { source: Source::Analog, ..Default::default() });
        h.on = Some(crate::on_now::On { at: 0, name: "Kestrel 5".into(), has: [false, false, true], waits: false });
        assert_eq!((page(&h, 1).note, page(&h, 3).note), ("Kestrel 5 only".into(), "This receiver only".into()));
        let id = SIGN + Sign::Battery as i32;
        let mut seen = vec![];
        for _ in 0..4 {
            let [Wish::KeepOsd(set)] = &press(&h, 1, id, Key::Right)[..] else { panic!() };
            h.osd = **set;
            seen.push(set.own[0].when[Sign::Battery as usize].expect("not as for all"));
        }
        assert!(seen.contains(&When::Off) && seen.contains(&When::Always) && seen[0] != seen[1], "{seen:?}");
        let [Wish::KeepOsd(set)] = &press(&h, 1, HUD, Key::Right)[..] else { panic!() };
        assert_eq!((set.hud.look, set.all), (Look::Fpvos, h.osd.all));
        let [Wish::KeepOsd(set)] = &press(&h, 3, DOWN, Key::Right)[..] else { panic!() };
        assert_eq!((set.own[2].down, set.own[0]), (Some(1), h.osd.own[0]), "another receiver's page is as ever");
    }

    #[test]
    fn one_timeout_for_all() {
        let mut h = Home::default();
        let value = |h: &Home, at| page(h, at).rows.iter().find(|r| r.id == TIMEOUT).map(|r| r.value.to_string());
        assert_eq!(value(&h, 0).as_deref(), Some("3 s"));
        assert!((1..=RECEIVERS.len()).all(|at| value(&h, at).is_none()), "not one for each receiver");
        let mut seen = vec![];
        for key in [Key::Right, Key::Right, Key::Right, Key::Right, Key::Left] {
            match &press(&h, 0, TIMEOUT, key)[..] {
                [Wish::KeepOsd(set)] => h.osd = **set,
                other => panic!("{other:?}"),
            }
            seen.push(value(&h, 0).unwrap());
        }
        assert_eq!(seen, ["5 s", "10 s", "Off", "3 s", "Off"]);
        assert_eq!((h.osd.all, h.osd.own), (OsdSet::default().all, OsdSet::default().own));
        // with neither of them there is nothing to hide
        h.parts.known = true;
        assert_eq!(value(&h, 0), None);
        // and no name of one that is not there
        let help = |h: &Home, id| page(h, 0).rows.iter().find(|r| r.id == id).map(|r| r.help.to_string()).unwrap_or_default();
        let level = SIGN + Sign::Level as i32;
        for (missing, timeout, signal) in
            [("", "fpvOS, HDZero", "Analog, HDZero only"), ("open_ofdm", "fpvOS", "Analog only"), ("fpvos", "HDZero", "Analog, HDZero only")]
        {
            let mut h = crate::list::reach_test::installed();
            h.parts.list.retain(|p| p.id != missing);
            assert_eq!((help(&h, TIMEOUT), help(&h, level)), (format!("Hides FC OSD without new data. {timeout}"), signal.into()));
        }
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
