use super::*;

pub(crate) fn linked(address: &str, mw: u32, mhz: u32) -> Shown {
    shown(Unit::Linked, address, mw, mhz)
}

fn shown(unit: Unit, address: &str, mw: u32, mhz: u32) -> Shown {
    let state = State { unit, address: address.into(), mw, mw_kept: Kept::Saved, mhz, mhz_kept: Kept::Saved };
    Shown { seen: Seen::Is(state), said: [""; 2] }
}

#[test]
fn the_numbers_and_their_texts() {
    for (n, said) in [(25, "25 mW"), (101, "Up to 100 mW"), (316, "316 mW"), (501, "Up to 500 mW"), (1001, "Up to 1000 mW")] {
        assert_eq!((text(What::Power, n), number(What::Power, said)), (said.into(), Some(n)));
    }
    for bad in ["", "25", "26 mW", "Up to 25 mW", "4001 mW", "-1 mW", "20 MHz", "fpvOS off", "No VTX linked", "Up to 4294967295 mW"] {
        assert_eq!(number(What::Power, bad), None, "{bad}");
    }
    assert_eq!((number(What::Width, "40 MHz"), number(What::Width, "Up to 20 MHz"), number(What::Width, "30 MHz")), (Some(40), None, None));
}

#[test]
fn the_levels_are_fpvoss() {
    let header = include_str!("../../../../forks/fpvos/include/fpvos_air.h");
    let list = header.split("k_fpvos_air[] = {").nth(1).and_then(|t| t.split("};").next()).unwrap();
    let all: Vec<u32> = list.split("{ ").skip(1).map(|t| t.split(',').next().unwrap().parse().unwrap()).collect();
    assert_eq!(all, LEVELS);
}

/// One of fpvOS's own list has its place between the others: a step down is never a higher power
#[test]
fn the_choices_go_up() {
    let f = shown(Unit::Linked, "0a1b2c3d", 316, 20).field(What::Power);
    assert_eq!(f.choices, ["25 mW", "Up to 100 mW", "Up to 200 mW", "316 mW", "Up to 500 mW"]);
    assert_eq!((f.next(false).as_deref(), f.next(true).as_deref()), (Some("Up to 200 mW"), Some("Up to 500 mW")));
    for seen in [Seen::Off, Seen::Silent] {
        let f = Shown { seen, ..Shown::default() }.field(What::Width);
        assert_eq!((f.next(true), f.next(false), f.turns()), (None, None, false));
    }
}

#[test]
fn what_was_seen_counts() {
    let was = shown(Unit::Linked, "0a1b2c3d", 101, 20);
    let (higher, lower) = (was.choice(What::Power, "Up to 500 mW").unwrap(), was.choice(What::Power, "25 mW").unwrap());
    let is = |now: &Shown| (now.still(&higher), now.still(&lower));
    assert_eq!(is(&was), (true, true));
    assert_eq!(is(&shown(Unit::Lost, "0a1b2c3d", 101, 20)), (true, true), "it is still the last one");
    assert_eq!(is(&shown(Unit::Linked, "0a1b2c3d", 201, 20)), (false, true));
    assert_eq!(is(&shown(Unit::Linked, "0a1b2c3e", 101, 20)), (false, false));
    assert_eq!(is(&shown(Unit::None, "", 0, 20)), (false, false));
    assert_eq!(is(&Shown::default()), (false, false));
    // another unit has the same bandwidth
    let wide = was.choice(What::Width, "40 MHz").unwrap();
    assert!(shown(Unit::Linked, "0a1b2c3e", 501, 20).still(&wide) && !shown(Unit::Linked, "0a1b2c3d", 101, 10).still(&wide));
}
