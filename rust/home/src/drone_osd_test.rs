use super::*;

const ANALOG: usize = 0;

fn values(all: &[(&'static str, &str)]) -> Values {
    all.iter().map(|(k, v)| (*k, (*v).to_owned())).collect()
}

fn common() -> OsdSet {
    OsdSet::parse("battery=off\nside=left\ndown=2\nanalog.clock=off\nfpvos.battery=change\n")
}

#[test]
fn what_is_taken_is_what_there_was() {
    let all = common();
    let own = taken(&all, ANALOG);
    assert_eq!([own.get("battery"), own.get("clock"), own.get("side"), own.get("down")], [Some("off"), Some("off"), Some("left"), Some("2")]);
    assert_eq!(own.get("latency").is_some(), Sign::Latency.is_of(Source::Analog), "only the signs that it has");
    // the common ones change, the drone's stay
    let other = OsdSet::parse("battery=always\nside=right\n");
    assert_eq!(taken(&with(&other, ANALOG, &own), ANALOG), own);
    assert_eq!(with(&other, ANALOG, &own).of(Source::Fpvos), other.of(Source::Fpvos), "of this receiver only");
}

#[test]
fn one_that_cannot_be_is_the_common_one() {
    let own = values(&[("battery", "sometimes"), ("side", "right"), ("down", "99"), ("size", ""), ("clock", "always"), ("hud", "x"), ("hud_theme", "ice")]);
    let set = with(&common(), ANALOG, &own);
    assert_eq!((set.hud.look, set.hud.theme), (Look::Murmuration, Theme::Ice));
    let set = set.of(Source::Analog);
    assert_eq!((set.when[Sign::Battery as usize], set.side, set.down, set.when[Sign::Clock as usize]), (When::Off, Side::Right, 2, When::Always));
}

/// What a page changes of the drone's goes there, all else is common
#[test]
fn where_a_change_goes() {
    let all = common();
    let own = taken(&all, ANALOG);
    let mut page = with(&all, ANALOG, &own);
    page.own[ANALOG].side = Some(Side::Right);
    let (left, drone) = split(&page, &all, ANALOG, &own);
    assert_eq!((left, drone.get("side"), drone.get("down")), (all, Some("right"), Some("2")));
    // for all receivers, on another page
    let mut page = with(&all, ANALOG, &own);
    (page.all.down, page.own[2].side) = (5, Some(Side::Middle));
    let (left, drone) = split(&page, &all, ANALOG, &own);
    assert_eq!((left.all.down, left.own[2].side, left.own[ANALOG], drone), (5, Some(Side::Middle), all.own[ANALOG], own));
}

#[test]
fn not_over_djis_picture() {
    assert_eq!([place(Source::Analog), place(Source::Fpvos), place(Source::Dji)], [Some(0), Some(2), None]);
}

/// Each line of the table: what it says is what it sets, and nonsense changes nothing
#[test]
fn a_setting_is_a_line_in_the_table() {
    let other = OsdSet::parse(
        "analog.place=bottom\nanalog.side=right\nanalog.down=3\nanalog.across=-2\nanalog.size=large\nhud=fpvos\nhud_style=canopy\nhud_theme=ice\n",
    );
    for k in more(ANALOG) {
        let mut set = common();
        let (was, is) = ((k.get)(&set, ANALOG), (k.get)(&other, ANALOG));
        assert_ne!(was, is, "{}", k.key);
        (k.put)(&mut set, ANALOG, "nonsense");
        assert_eq!((k.get)(&set, ANALOG), was, "{}", k.key);
        (k.put)(&mut set, ANALOG, &is);
        assert_eq!((k.get)(&set, ANALOG), is, "{}", k.key);
    }
}

/// The drone lacks a value: a change of the common one is not the drone's
#[test]
fn a_common_change_stays_common() {
    let (all, own) = (common(), values(&[("side", "right")]));
    let mut page = with(&all, ANALOG, &own);
    page.all.down = 4;
    let (left, drone) = split(&page, &all, ANALOG, &own);
    assert_eq!((left.all.down, drone), (4, own));
}

/// The look is Analog's only: with a drone of another receiver on, a change of it is no matter of that drone
#[test]
fn the_look_is_for_whom_it_is_drawn() {
    let all = common();
    for at in [ANALOG, 2] {
        let own = taken(&all, at);
        let mut page = with(&all, at, &own);
        page.hud.look = Look::Fpvos;
        let (left, drone) = split(&page, &all, at, &own);
        let is_drones = at == ANALOG;
        assert_eq!((left.hud.look == Look::Fpvos, drone.get("hud")), (!is_drones, is_drones.then_some("fpvos")));
    }
}
