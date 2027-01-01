//! Settings, Receivers, fpvOS, Region: which rules count for the air unit's power and band. DJI's region file as delivered; another one only
//! after a warning. The goggles' own transmitter is not asked: it always follows DJI's file.

use std::borrow::Cow;

use home_ui::Key;

use crate::home::{Home, Place, Wish};
use crate::kit::WARN;
use crate::region::{Here, Zone};
use crate::rows::{Page, Row};

pub const NAME: &str = "Region";
const DJI: &str = "DJI region file";
const BY_HAND: &str = "Set by hand";
const INVALID: &str = "Region file invalid";
/// A receiver that runs has read it already
pub const RUNS: &str = "Applies at next start";

const AS_DJI: i32 = 1;
const FIRST: i32 = 2;
const CANCEL: i32 = 1;
const YES: i32 = 2;

fn here<'a>(h: &'a Home) -> Option<&'a Here> {
    h.parts.find("fpvos")?.region.as_ref()
}

/// On the receiver's page
pub fn row<'a>(id: i32, r: &'a Here) -> Row<'a> {
    match r.hand {
        _ if r.is_invalid => Row::new(id, NAME).state(format!("{INVALID}. DJI: {}", r.country())).value("Lowest limits").color(WARN),
        None => Row::new(id, NAME).value(format!("DJI: {}", r.country())),
        Some(zone) => Row::new(id, NAME).state(format!("{BY_HAND}. DJI: {}", r.country())).value(zone.name()).color(WARN),
    }
}

pub fn page<'a>(h: &'a Home) -> Page<'a> {
    let Some(r) = here(h) else { return crate::list::gone() };
    let runs = h.receives().is_some();
    let note = match r.is_invalid {
        _ if runs => RUNS.into(),
        true => format!("{INVALID}: {}", r.limits().say()),
        false => "fpvOS air unit: power and band".into(),
    };
    let mut page = Page::new(NAME, note);
    let row = |id, name: Cow<'static, str>, limits: String, is: bool| Row { ..Row::new(id, name).state(limits).value(if is { "Selected" } else { "" }) };
    page.rows.push(row(AS_DJI, format!("{DJI}: {}", r.country()).into(), r.djis_limits().say(), r.hand.is_none() && !r.is_invalid));
    page.rows.extend((FIRST..).zip(Zone::ALL).map(|(id, zone)| row(id, zone.name().into(), zone.limits().say(), r.hand == Some(zone))));
    page
}

pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    let Some(r) = here(h).filter(|_| key == Key::Ok) else { return vec![] };
    let at = usize::try_from(id - FIRST).ok();
    match at.and_then(|at| Some((at, *Zone::ALL.get(at)?))) {
        Some((at, zone)) if r.hand != Some(zone) => vec![Wish::Enter(Place::RegionAsk, at)],
        None if id == AS_DJI && (r.hand.is_some() || r.is_invalid) => vec![Wish::Region(None)],
        _ => vec![],
    }
}

/// The warning. The first answer is the one that changes nothing
pub fn ask<'a>(h: &'a Home, at: usize) -> Page<'a> {
    let (Some(r), Some(zone)) = (here(h), Zone::ALL.get(at)) else { return crate::list::gone() };
    let note = format!("Air unit: not DJI's region ({}). Local rules: pilot", r.country());
    let mut page = Page::new(format!("Set region to {}?", zone.name()), note);
    page.rows = vec![Row::new(CANCEL, "Cancel"), Row::new(YES, format!("Set {}", zone.name())).state(zone.limits().say())];
    page
}

pub fn press_ask(h: &Home, at: usize, id: i32, key: Key) -> Vec<Wish> {
    match (key, id, Zone::ALL.get(at)) {
        (Key::Ok, YES, Some(zone)) if here(h).is_some() => vec![Wish::Region(Some(*zone)), Wish::Leave],
        (Key::Ok, YES, _) => vec![],
        (Key::Ok, ..) => vec![Wish::Leave],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::tests::{part, parts};
    use crate::parts::Part;
    use crate::region::tests::here as made;

    fn home(country: &str, hand: Option<Zone>) -> Home<'static> {
        Home { parts: parts(vec![Part { region: Some(made(country, hand)), ..part("fpvos", vec![]) }]), ..Home::default() }
    }

    fn rows(p: &Page) -> Vec<(String, String, String)> {
        p.rows.iter().map(|r| (r.label.clone().unwrap_or_default().into(), r.state.to_string(), r.value.to_string())).collect()
    }

    #[test]
    fn as_delivered_and_by_hand() {
        let h = home("CN", None);
        let r = row(7, here(&h).unwrap());
        assert_eq!((&*r.value, &*r.state, r.color), ("DJI: CN", "", None));
        assert_eq!(row(7, &made("", None)).value, "DJI: unknown");
        let all = rows(&page(&h));
        assert_eq!(all[0], ("DJI region file: CN".into(), "25 mW, 5725-5850 MHz".into(), "Selected".into()));
        assert_eq!(all[2], ("USA and Canada".into(), "1 W, 5725-5850 MHz".into(), "".into()));
        assert_eq!(all.iter().map(|r| &*r.0).collect::<Vec<_>>()[1..], ["Europe", "USA and Canada", "Other"]);
        let h = home("CN", Some(Zone::Europe));
        let r = row(7, here(&h).unwrap());
        assert_eq!((&*r.value, &*r.state, r.color), ("Europe", "Set by hand. DJI: CN", Some(WARN)));
        assert_eq!(rows(&page(&h)).iter().map(|r| &*r.2).collect::<Vec<_>>(), ["", "Selected", "", ""]);
    }

    /// It says so, nothing is selected, and DJI's file can be chosen again
    #[test]
    fn an_invalid_file() {
        let with = |r| Home { parts: parts(vec![Part { region: Some(r), ..part("fpvos", vec![]) }]), ..Home::default() };
        let mut h = with(crate::region::tests::invalid("US"));
        let r = row(7, here(&h).unwrap());
        assert_eq!((&*r.value, &*r.state, r.color), ("Lowest limits", "Region file invalid. DJI: US", Some(WARN)));
        let p = page(&h);
        assert_eq!(p.note, "Region file invalid: 25 mW, 5725-5850 MHz");
        assert!(rows(&p).iter().all(|r| r.2.is_empty()));
        assert_eq!(press(&h, AS_DJI, Key::Ok), [Wish::Region(None)]);
        assert_eq!(press(&h, FIRST, Key::Ok), [Wish::Enter(Place::RegionAsk, 0)]);
        h.receiver.running = Some(crate::fleet::Craft { source: crate::channels::Source::Analog, ..Default::default() });
        assert_eq!((&*page(&h).note, press(&h, AS_DJI, Key::Ok)), (RUNS, vec![Wish::Region(None)]));
    }

    #[test]
    fn nothing_without_the_warning() {
        for hand in [None, Some(Zone::Europe), Some(Zone::Usa), Some(Zone::Other)] {
            let h = home("CN", hand);
            for id in -1..9 {
                for key in [Key::Ok, Key::Left, Key::Right] {
                    let wishes = press(&h, id, key);
                    let fine = match &wishes[..] {
                        [] => true,
                        [Wish::Enter(Place::RegionAsk, at)] => key == Key::Ok && Zone::ALL.get(*at).is_some_and(|z| Some(*z) != hand),
                        [Wish::Region(None)] => key == Key::Ok && id == AS_DJI && hand.is_some(),
                        _ => false,
                    };
                    assert!(fine, "{hand:?} {id} {key:?}: {wishes:?}");
                }
            }
        }
    }

    #[test]
    fn the_warning() {
        let h = home("CN", None);
        assert_eq!(press(&h, FIRST + 1, Key::Ok), [Wish::Enter(Place::RegionAsk, 1)]);
        let p = ask(&h, 1);
        assert_eq!(p.title, "Set region to USA and Canada?");
        assert_eq!(p.note, "Air unit: not DJI's region (CN). Local rules: pilot");
        assert_eq!(rows(&p), [("Cancel".into(), "".into(), "".into()), ("Set USA and Canada".into(), "1 W, 5725-5850 MHz".into(), "".into())]);
        assert_eq!(press_ask(&h, 1, CANCEL, Key::Ok), [Wish::Leave]);
        assert_eq!(press_ask(&h, 1, YES, Key::Ok), [Wish::Region(Some(Zone::Usa)), Wish::Leave]);
        for (at, id, key) in [(1, YES, Key::Right), (1, YES, Key::Left), (1, CANCEL, Key::Right), (3, YES, Key::Ok)] {
            assert_eq!(press_ask(&h, at, id, key), [], "{at} {id} {key:?}");
        }
        assert_eq!(ask(&h, 3).title, "Not available");
        assert_eq!((page(&Home::default()).title, press(&Home::default(), FIRST, Key::Ok)), ("Not available".into(), vec![]));
    }

    #[test]
    fn chosen_while_a_receiver_runs() {
        use crate::channels::Source;
        use crate::fleet::Craft;
        let mut h = home("CN", Some(Zone::Usa));
        h.receiver.running = Some(Craft { source: Source::Analog, ..Craft::default() });
        assert!(page(&h).rows.iter().all(|r| !r.is_off) && page(&h).note == RUNS);
        // it is saved, after its warning as ever
        let still = home("CN", Some(Zone::Usa));
        assert!((0..9).all(|id| press(&h, id, Key::Ok) == press(&still, id, Key::Ok)));
        assert!(matches!(press_ask(&h, 0, YES, Key::Ok)[..], [Wish::Region(Some(_)), ..]));
    }
}
