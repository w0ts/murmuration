//! Beside a receiver: which rows are refused.

use std::collections::BTreeSet;

use super::tests::{home, number, with_remote};
use super::*;
use crate::auto_record;
use crate::behind::{BLUR, DARKNESS, THROUGH};
use crate::channels::Source;
use crate::field::Field;
use crate::fleet::{Craft, Fleet};
use crate::list::reach_test::{installed, walk};
use crate::osd_set::{OsdSet, Sign, Timeout, When};
use crate::parts::HOME;
use crate::recordings::Wish as OfClip;

fn with(running: Option<Source>) -> Home<'static> {
    let mut h = with_remote(Home { fleet: crate::fleet::parse("craft=fpvos|CH 15|mini\n"), craft: Some(0), ..installed() }, "on");
    h.receiver.running = running.map(|source| Craft { source, ..Craft::default() });
    // what the list of the simulator has not: the panels
    let home = h.parts.place(HOME).unwrap();
    let panels = [(BLUR, "Blur"), (DARKNESS, "Panel darkness"), (THROUGH, "Panel transparency")];
    let slider = |(key, label): (&str, &str)| Field { label: label.into(), ..number(key, 50) };
    h.parts.list[home].fields.retain(|f| panels.iter().all(|(key, _)| f.key != *key));
    h.parts.list[home].fields.extend(panels.map(slider));
    // there is something to reset
    h.tones = h.tones.step(0, 1);
    h
}

/// What may be changed beside a receiver, all of it: by the names of the rows, as they are installed
const ALLOWED: [&str; 32] = [
    // Display and Sound
    "Background",
    "Blur",
    "Button volume",
    "Panel darkness",
    "Panel transparency",
    "Power-on sound",
    "Status icons",
    // the signs over the picture: where, how large, and their letters
    "DJI OSD font",
    "Horizontal offset",
    "Horizontal position",
    "OSD font, Betaflight",
    "OSD font, INAV",
    "Size",
    "Vertical offset",
    "Vertical position",
    // receivers
    "Show on Home",
    // Analog
    "Brightness",
    "Camera preset",
    "Channel filter",
    "Click filter",
    "Colour",
    "Contrast",
    "Cross-colour filter",
    "Grain filter",
    "Noise reduction",
    "Reset camera preset",
    "Sharpness",
    "Weak signal filter",
    // HDZero
    "Gamma",
    "Image preset",
    "Saturation",
    "Warmth",
];

/// Every row of every page that a press changes something in, and whether it is refused beside a receiver
fn all_rows(h: &Home) -> Vec<(String, bool)> {
    let mut all = vec![];
    walk(h, |nav, row, wishes| {
        if !wishes.is_empty() && pages::leads(h, nav.place, nav.at, wishes).is_none() {
            // its page has a row for each
            let name = if nav.place == Place::Background { "Background" } else { row.label.as_deref().unwrap_or("") };
            all.push((name.to_owned(), rights::off(h, nav.place, nav.at, wishes) == Some(RECEIVES)));
        }
    });
    all
}

/// For a guest: the wearer is in flight. A row that is not in the list is refused. Who is logged in changes all of them
#[test]
fn only_what_is_in_the_list() {
    assert!(all_rows(&with(None)).iter().all(|(_, is_refused)| !is_refused));
    for source in [Source::Analog, Source::Fpvos, Source::Hdzero] {
        let known = with(Some(source));
        assert!(all_rows(&known).iter().all(|(_, is_refused)| !is_refused), "{source:?}");
        walk(&known, |nav, row, wishes| assert_eq!(rights::off(&known, nav.place, nav.at, wishes), None, "{source:?} {:?}", row.label));
        {
            let all = all_rows(&Home { is_guest: true, ..known });
            let free: BTreeSet<_> = all.iter().filter(|(_, is_refused)| !is_refused).map(|(name, _)| &**name).collect();
            assert_eq!(free, BTreeSet::from(ALLOWED), "{source:?}");
            for refused in ["Button sounds", "Black level lock", "Antennas", "Bandwidth", "Aspect ratio", "VTX power", "Auto-record", "Goggles battery"] {
                assert!(all.iter().any(|(name, is_refused)| name == refused && *is_refused), "{refused}");
            }
        }
    }
}

/// One of each kind, for a guest
#[test]
fn one_of_each_kind_is_refused() {
    let setting = |h: &Home, part: &str, key: &str| Wish::Set(h.parts.place(part).unwrap(), vec![(key.into(), "1".into())]);
    {
        let h = Home { is_guest: true, ..with(Some(Source::Analog)) };
        let ask = |a: &str| Wish::Ask { what: "set", a: a.into(), b: "0".into() };
        let mut signs = h.osd;
        signs.all.when[Sign::Battery as usize] = When::Off;
        let timeout = OsdSet { timeout: Timeout::Off, ..h.osd };
        let mut own = h.osd;
        own.own[0].when[Sign::Antennas as usize] = Some(When::Off);
        let all = [
            setting(&h, "analog", "antennas"),
            setting(&h, "analog", "bandwidth"),
            setting(&h, "analog", "picture_shape"),
            setting(&h, "analog", "weak_recovery"),
            setting(&h, "fpvos", "air_power"),
            setting(&h, "fpvos", "low_power"),
            setting(&h, "home", "sound"),
            setting(&h, "home", "see_through"),
            // a setting that comes tomorrow
            setting(&h, "analog", "made_up"),
            setting(&h, "home", "made_up"),
            Wish::Set(99, vec![]),
            // services and the network
            ask("power_on"),
            Wish::Type { title: String::new(), text: String::new(), key: "name".into(), most: 9, typed: Typed::Service },
            Wish::Region(None),
            Wish::KeepOsd(Box::new(signs)),
            Wish::KeepOsd(Box::new(own)),
            Wish::KeepOsd(Box::new(timeout)),
            // "Hold Back", and what is recorded
            Wish::Keep(Box::new(Fleet { hold: h.fleet.hold + 1, ..h.fleet.clone() })),
            Wish::Keep(Box::new(Fleet { record: auto_record::turn_all(h.fleet.record, Key::Right, h.backpack), ..h.fleet.clone() })),
            Wish::Power(crate::power::Do::Off),
            Wish::Look,
            Wish::Pair,
            Wish::DjiLegacy,
            Wish::Card(OfClip::Make(0)),
            Wish::Card(OfClip::Play(0)),
        ];
        for wish in all {
            assert_eq!(rights::off(&h, Place::Part, 0, std::slice::from_ref(&wish)), Some(RECEIVES), "{wish:?}");
            assert_eq!(rights::off(&with(Some(Source::Analog)), Place::Part, 0, std::slice::from_ref(&wish)), None, "{wish:?}");
            // nor behind one that may be
            assert_eq!(rights::off(&h, Place::Part, 0, &[setting(&h, "home", "panel_shade"), wish.clone()]), Some(RECEIVES), "{wish:?}");
        }
        assert_eq!(rights::off(&h, Place::Part, 0, &[setting(&h, "home", "panel_shade"), Wish::Leave]), None);
        let two = Wish::Set(h.parts.place("analog").unwrap(), vec![("click_filter".into(), "Off".into()), ("bandwidth".into(), "1".into())]);
        assert_eq!(rights::off(&h, Place::Part, 0, &[two]), Some(RECEIVES));
    }
}

/// Without it anybody near shows a picture there
#[test]
fn a_guest_does_not_turn_the_pairing_code_off() {
    let mut h = with_remote(home(), "on");
    let at = h.services.list.len();
    h.services.list.push(super::tests::of_core("airplay", vec![], &[]));
    let need = |key: &str| rights::need(&h, Place::Service, at, &Wish::Ask { what: "set", a: key.into(), b: "0".into() });
    assert_eq!((need("code"), need("power_on")), (May::Sure, May::Change));
}
