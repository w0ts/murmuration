use super::*;
use crate::testing::{Folder, RATES};
use crate::values::Rates;

fn named(name: &str) -> Values {
    Values {
        name: Some(name.into()),
        ..Values::default()
    }
}
fn to(values: Values) -> Begun {
    Begun {
        to: values,
        back: false,
    }
}
fn craft(version: &str) -> Identity {
    Identity {
        uid: "ab".into(),
        variant: "BTFL".into(),
        version: version.into(),
        api: (1, 46),
        board: "../F4".into(),
    }
}
/// In profile `active`, and these are the rates of profile 2: expo.
fn rates(active: u8, expo: u8) -> Values {
    let mut bytes = RATES;
    bytes[1] = expo;
    Values {
        rate_profile: Some(active),
        rates: [(2, Rates::read(&bytes).unwrap())].into(),
        ..Values::default()
    }
}
fn active(profile: u8) -> Values {
    Values {
        rate_profile: Some(profile),
        ..Values::default()
    }
}

#[test]
fn the_first_values_stay_until_a_save() {
    let first = Kept::before(None, &named("a"), to(named("b")));
    let first = first.ended(&named("b"));
    assert_eq!((&first.old, &first.now), (&named("a"), &named("b")));
    let second = Kept::before(Some(first), &named("b"), to(named("c"))).ended(&named("c"));
    assert_eq!((&second.old, &second.now), (&named("a"), &named("c")));
    assert!(second.is_changed());
    let saved = Kept {
        saved: true,
        ..second
    };
    let next = Kept::before(Some(saved), &named("c"), to(named("d")));
    assert_eq!(next.old, named("c"));
}

#[test]
fn each_firmware_has_a_file_of_its_own() {
    let f = Folder::new("keep");
    let (one, other) = (craft("4.5.1"), craft("4.5.2"));
    let kept = Kept::before(None, &named("a"), to(named("b")));
    kept.store(&f.0, &one).unwrap();
    assert_eq!(Kept::load(&f.0, &one), Some(kept));
    assert_eq!(Kept::load(&f.0, &other), None);
    let api = Identity {
        api: (1, 47),
        ..one.clone()
    };
    assert_eq!(Kept::load(&f.0, &api), None);
    fs::write(file(&f.0, &other), "{").unwrap();
    assert_eq!(Kept::load(&f.0, &other), None);
    for _ in 0..2 {
        Kept::forget(&f.0, &one).unwrap();
    }
    assert_eq!(Kept::load(&f.0, &one), None);
    assert_eq!(
        fs::read_dir(&f.0).unwrap().count(),
        1,
        "nothing is left over"
    );
}

#[test]
fn it_is_only_forgotten_when_the_old_values_are_back() {
    let begun = Kept::before(None, &named("a"), to(named("b")));
    // nothing was written, or the flight controller had no power since
    assert_eq!(begun.clone().met(&named("a")), None);
    // it was written, and the service ended before it knew
    let met = begun.clone().met(&named("b")).unwrap();
    assert_eq!((&met.now, &met.begun), (&named("b"), &None));
    assert_eq!(met.old, named("a"));
    // somebody else wrote: in doubt it stays
    let met = begun.clone().met(&named("x")).unwrap();
    assert_eq!((&met.old, met.begun.is_some()), (&named("a"), true));
    let done = begun.ended(&named("b"));
    assert_eq!(done.clone().met(&named("b")), Some(done.clone()));
    assert_eq!(done.met(&named("a")), None);
}

#[test]
fn a_profile_that_cannot_be_seen_is_unknown_and_not_old() {
    let begun = Kept::before(None, &rates(2, 1), to(rates(1, 40)));
    assert_eq!(begun.begun.as_ref().unwrap().to.rate_profile, Some(1));
    let met = begun.met(&active(1)).unwrap();
    assert!(met.now.rates.iter().len() == 0);
    assert!(met.is_changed(), "putting back looks at it");
    // also when the flight controller had no power: what is seen does not prove it
    let done = Kept {
        old: rates(1, 1).with(&named("a")),
        now: rates(1, 40).with(&named("b")),
        ..Kept::default()
    };
    let met = done.met(&active(1).with(&named("a"))).unwrap();
    assert!(met.now.rates.iter().len() == 0 && met.is_changed());
}

#[test]
fn putting_back_after_a_save_that_did_not_begin_can_still_be_finished() {
    let back = Begun {
        to: named("first"),
        back: true,
    };
    let kept = Kept::before(None, &named("saved"), back);
    let met = kept.met(&named("saved")).unwrap();
    assert_eq!(met.begun.unwrap().to, named("first"));
}

#[test]
fn what_cannot_be_read_just_then_is_in_doubt() {
    // the name was begun; whether it is there cannot be seen
    let kept = Kept::before(None, &named("a"), to(named("b")));
    let met = kept.met(&Values::default()).unwrap();
    assert_eq!((&met.old, met.now.name.as_deref()), (&named("a"), None));
    assert!(met.begun.is_some() && met.is_changed());
}
