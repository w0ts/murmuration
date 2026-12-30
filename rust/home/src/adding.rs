//! The plus behind the drones of the first page: the drone that is active now, or one set up by hand (aircraft.rs).
//!
//! Active is only what is received at this moment: a receiver of ours with a picture, or a drone on DJI's own link. A receiver without
//! a picture tells of no drone, and one that was seen earlier is not there any more. Nothing here asks anything of the radio.

use home_ui::Key;

use crate::channels::{part_of, Source};
use crate::fleet::{Craft, Fleet, MOST, NAME};
use crate::home::{Home, Place, Typed, Wish};
use crate::parts::said;
use crate::rows::{Page, Row};
use crate::settings::name_of;

const CURRENT: i32 = 1;
const MANUAL: i32 = 2;

const SAVE: i32 = 1;
const NAMED: i32 = 2;
const TWIN: i32 = 3;
/// These only say something
const RECEIVER: i32 = 4;
const CHANNEL: i32 = 5;
const BAND: i32 = 6;
const KNOWN: i32 = 7;

/// What each receiver calls it. It is a setting of the receiver, for all of its drones
const BANDS: [&str; 3] = ["bandwidth", "max_bandwidth", "band"];

/// The drone that is active now, or why there is none
fn active(h: &Home) -> Result<Craft, &'static str> {
    if let Some(c) = h.receives() {
        let craft = Craft { source: c.source, channel: c.channel.clone(), name: c.name.clone(), ..Craft::default() };
        return if h.receiver.picture == Some(true) { Ok(craft) } else { Err("No video") };
    }
    match (h.link.linked, &h.calls.on[..]) {
        // the user sees that it is on: not asked about it as soon as it is in the list
        (Some(true), _) => Ok(Craft { name: h.dji.clone(), id: h.dji_id.clone(), here: true, answered: true, ..Craft::default() }),
        // its radio says so, which knows neither receiver nor channel
        (_, [i]) => h.fleet.crafts.get(*i).cloned().ok_or("No drone"),
        _ if h.calls.nameless => Err("Linked, no video"),
        (Some(false), _) => Err("No drone"),
        (None, _) => Err("DJI link unknown"),
    }
}

/// It is still what is received: not another one that came in between. A picture that is gone for a moment does not count
fn is_there(h: &Home, c: &Craft) -> bool {
    h.receives()
        .map_or_else(|| c.source == Source::Dji && h.link.linked == Some(true) && h.dji_id == c.id, |on| (on.source, &on.channel) == (c.source, &c.channel))
}

/// Where it is in the list: the one whose radio says so, DJI's by its number, the others by the tile that they were started from
fn listed(h: &Home, c: &Craft) -> Option<usize> {
    let place = |is: &dyn Fn(&Craft) -> bool| h.fleet.crafts.iter().position(is);
    if let (None, false, [i]) = (h.receives(), h.link.linked == Some(true), &h.calls.on[..]) {
        return Some(*i);
    }
    if c.source == Source::Dji {
        return place(&|o| !c.id.is_empty() && o.source == c.source && o.id == c.id);
    }
    // changed to another channel in flight it is still that one
    place(&|o| o.is_same(c)).or_else(|| place(&|o| !c.name.is_empty() && (o.source, &o.name) == (c.source, &c.name)))
}

/// One of the list that it may be, and nobody can tell
fn twin(h: &Home, c: &Craft) -> Option<usize> {
    let may_be = |o: &Craft| o.source == c.source && o.channel == c.channel && (c.id.is_empty() || (o.id.is_empty() && o.not_id != c.id));
    let named = |o: &Craft| may_be(o) && o.name == c.name;
    h.fleet.crafts.iter().position(named).or_else(|| h.fleet.crafts.iter().position(may_be))
}

fn is_full(h: &Home) -> bool {
    h.fleet.crafts.len() >= MOST
}

fn edit(i: usize) -> Vec<Wish> {
    vec![Wish::Edit(i), Wish::Go(Place::Craft, 0)]
}

// ---- which way ----

pub fn page<'a>(h: &Home) -> Page<'a> {
    let current = Row::new(CURRENT, "Current drone");
    let (current, manual) = match active(h) {
        _ if h.armed => (current.off("Drone armed"), Some("Drone armed")),
        Ok(c) => match listed(h, &c) {
            Some(i) => (current.state(format!("In list: {}", h.fleet.crafts[i].name)).value("Edit"), None),
            None if is_full(h) => (current.off("List full"), None),
            None => (current.state(c.sub()).value("›"), None),
        },
        Err(why) => (current.off(why), None),
    };
    let row = Row::new(MANUAL, "Manual setup");
    let manual =
        manual.or(is_full(h).then_some("List full")).map_or_else(|| row.clone().help("Receiver, channel, name").value("›"), |why| row.clone().off(why));
    let mut page = Page::new("Add drone", "");
    page.rows = vec![current, manual];
    page
}

pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    if key != Key::Ok || h.armed {
        return vec![];
    }
    if id == MANUAL {
        return if is_full(h) { vec![] } else { vec![Wish::Go(Place::Add, 0)] };
    }
    let Ok(c) = active(h) else { return vec![] };
    match listed(h, &c) {
        Some(i) => edit(i),
        None if is_full(h) => vec![],
        None => vec![Wish::Draft(Box::new(c.called(""))), Wish::Go(Place::Current, 0)],
    }
}

// ---- what is saved ----

/// The receiver's own setting
fn band<'a>(h: &'a Home, source: Source) -> Option<Row<'a>> {
    let part = h.parts.find(part_of(h.engine(source)?))?;
    let field = part.fields.iter().find(|f| BANDS.contains(&&*f.key))?;
    Some(Row::new(BAND, name_of(&part.id, field)).help("Receiver setting, all drones").value(said(field)))
}

pub fn current<'a>(h: &'a Home) -> Page<'a> {
    let Some(c) = &h.draft else { return page(h) };
    let about = c.source.about();
    let mut page = Page::new("Current drone", if h.armed { "Drone armed" } else { "" });
    let save = Row::new(SAVE, "Save");
    let save = match listed(h, c) {
        _ if h.armed => save.off(""),
        Some(i) => Row::new(SAVE, "Edit").state(format!("In list: {}", h.fleet.crafts[i].name)).value("›"),
        None if !is_there(h, c) => save.off("Not active now"),
        None if is_full(h) => save.off("List full"),
        None => save,
    };
    let name = Row { is_off: h.armed, ..Row::new(NAMED, "Name").value(&c.name) };
    page.rows = vec![save, name, Row::new(RECEIVER, "Receiver").value(about.name)];
    page.rows.push(Row::new(CHANNEL, "Channel").value(c.source.mhz(&c.channel).map_or("Automatic".into(), |mhz| format!("{}, {mhz} MHz", c.channel))));
    page.rows.extend(band(h, c.source));
    page.rows.extend((!c.id.is_empty()).then(|| Row::new(KNOWN, "Recognised").value("Yes")));
    if let Some(i) = twin(h, c).filter(|_| listed(h, c).is_none()) {
        let why = if c.source == Source::Dji { "Not recognised yet" } else { "Same receiver and channel" };
        page.rows.push(Row { is_off: h.armed, ..Row::new(TWIN, format!("Edit {}", h.fleet.crafts[i].name)).state(why).value("›") });
    }
    page
}

/// What runs is this one from now on: it is not added twice, and its tile says that it runs. After power-on, too
fn save(h: &Home, c: &Craft) -> Vec<Wish> {
    let last = h.fleet.last.clone().map(|l| if l.name.is_empty() && (l.source, &l.channel) == (c.source, &c.channel) { c.clone() } else { l });
    let fleet = Fleet { last, ..h.fleet.with(h.fleet.crafts.len(), c.clone()) };
    let mut wishes = vec![Wish::Keep(Box::new(fleet))];
    wishes.extend(h.receives().map(|_| Wish::Called(c.name.clone())));
    wishes.push(Wish::HomeAt(c.clone()));
    wishes
}

pub fn press_current(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    let Some(c) = h.draft.as_ref().filter(|_| key == Key::Ok && !h.armed) else { return vec![] };
    match id {
        SAVE => match listed(h, c) {
            Some(i) => edit(i),
            None if is_full(h) || !is_there(h, c) => vec![],
            None => save(h, c),
        },
        NAMED => vec![Wish::Type { title: "Name".into(), text: c.name.clone(), key: String::new(), most: NAME, typed: Typed::Name }],
        TWIN => twin(h, c).map_or(vec![], edit),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::parse;
    use crate::home::Dji;
    use crate::list::reach_test::installed;

    const LIST: &str = "craft=none||mini\ncraft=analog|R5|Swift 75\ncraft=fpvos|CH 15|Martin\n";

    fn with(text: &str) -> Home<'static> {
        Home { fleet: parse(text), link: Dji { linked: Some(false), ..Dji::default() }, ..installed() }
    }

    fn runs(h: &mut Home, source: Source, channel: &str, name: &str, picture: Option<bool>) {
        h.receiver.running = Some(Craft { source, channel: channel.into(), name: name.into(), ..Craft::default() });
        h.receiver.picture = picture;
    }

    fn linked(h: &mut Home, name: &str, id: &str) {
        h.link.linked = Some(true);
        (h.dji, h.dji_id) = (name.into(), id.into());
    }

    /// The first row: whether it is grey, and what it says
    fn first(h: &Home) -> (bool, String, String) {
        let row = page(h).rows.swap_remove(0);
        (row.is_off, row.state.into(), row.value.into())
    }

    fn off(why: &str) -> (bool, String, String) {
        (true, why.into(), String::new())
    }

    /// What the page of the current drone is about after the press
    fn draft(h: &mut Home) -> Craft {
        let [Wish::Draft(c), Wish::Go(Place::Current, 0)] = &press(h, CURRENT, Key::Ok)[..] else { panic!("{:?}", first(h)) };
        h.draft = Some((**c).clone());
        (**c).clone()
    }

    fn saved(h: &Home) -> Fleet {
        match &press_current(h, SAVE, Key::Ok)[..] {
            [Wish::Keep(f), Wish::Called(name), Wish::HomeAt(c)] if h.receives().is_some() && *name == c.name => (**f).clone(),
            [Wish::Keep(f), Wish::HomeAt(_)] if h.receives().is_none() => (**f).clone(),
            other => panic!("{other:?}"),
        }
    }

    fn rows(h: &Home) -> Vec<String> {
        current(h).rows.iter().map(|r| format!("{}: {}", r.label.as_deref().unwrap(), r.value)).collect()
    }

    #[test]
    fn without_a_drone_it_says_why() {
        let mut h = with(LIST);
        assert_eq!((first(&h), press(&h, CURRENT, Key::Ok)), (off("No drone"), vec![]));
        assert_eq!(press(&h, MANUAL, Key::Ok), [Wish::Go(Place::Add, 0)]);
        h.link.linked = None;
        assert_eq!(first(&h), off("DJI link unknown"));
        // the Backpack tells neither which one nor on what
        h.calls.nameless = true;
        assert_eq!((first(&h), press(&h, CURRENT, Key::Ok)), (off("Linked, no video"), vec![]));
        for picture in [None, Some(false)] {
            runs(&mut h, Source::Analog, "F4", "", picture);
            assert_eq!((first(&h), press(&h, CURRENT, Key::Ok)), (off("No video"), vec![]));
        }
        assert_eq!(press(&h, MANUAL, Key::Left), []);
    }

    #[test]
    fn what_is_received_is_filled_in() {
        for (source, channel, sub, shown) in [
            (Source::Analog, "F4", "Analog, F4", "Channel: F4, 5800 MHz"),
            (Source::Hdzero, "R1", "HDZero, R1", "Channel: R1, 5658 MHz"),
            (Source::Fpvos, "CH 25", "fpvOS, CH 25", "Channel: CH 25, 5805 MHz"),
        ] {
            let mut h = with(LIST);
            runs(&mut h, source, channel, "", Some(true));
            assert_eq!(first(&h), (false, sub.into(), "›".into()));
            let c = draft(&mut h);
            assert_eq!((c.source, &*c.channel, &*c.name, &*c.id), (source, channel, &*format!("{} drone", source.about().name), ""));
            let rows = rows(&h);
            assert!(rows.contains(&shown.to_owned()) && rows.iter().any(|r| r.starts_with("Bandwidth: ") || r.starts_with("Max bandwidth: ")), "{rows:?}");
            // the name can be another one before it is saved
            h.draft = Some(c.called("whoop"));
            let f = saved(&h);
            assert_eq!((f.crafts.len(), &*f.crafts[3].name, &f.crafts[..3]), (4, "whoop", &h.fleet.crafts[..]));
        }
    }

    #[test]
    fn a_linked_dji_drone() {
        let mut h = with("craft=none||mini\npaired=0|0|a1\n");
        linked(&mut h, "Avata 2", "b2");
        let c = draft(&mut h);
        assert_eq!((c.source, &*c.name, &*c.id, c.by_itself, c.answered), (Source::Dji, "Avata 2", "b2", false, true));
        assert_eq!(rows(&h), ["Save: ", "Name: Avata 2", "Receiver: DJI", "Channel: Automatic", "Recognised: Yes"]);
        h.fleet = saved(&h);
        assert_eq!(first(&h), (false, "In list: Avata 2".into(), "Edit".into()));
        // it says neither its name nor its number
        linked(&mut h, "", "");
        let c = draft(&mut h);
        assert_eq!((&*c.name, &*c.id), ("DJI drone", ""));
        assert!(!rows(&h).iter().any(|r| r.starts_with("Recognised")));
    }

    #[test]
    fn one_of_the_list_is_edited() {
        let mut h = with(&format!("craft=analog|F4|Swift 75\n{LIST}"));
        // of two with the name the one on that channel
        for (channel, at) in [("R5", 2), ("F4", 0), ("R3", 0)] {
            runs(&mut h, Source::Analog, channel, "Swift 75", Some(true));
            assert_eq!(press(&h, CURRENT, Key::Ok), [Wish::Edit(at), Wish::Go(Place::Craft, 0)], "{channel}");
        }
        assert_eq!(first(&h), (false, "In list: Swift 75".into(), "Edit".into()));
        // its radio says that it is on
        h.receiver.running = None;
        h.calls.on = vec![3];
        assert_eq!((first(&h).1, press(&h, CURRENT, Key::Ok)), ("In list: Martin".into(), vec![Wish::Edit(3), Wish::Go(Place::Craft, 0)]));
        h.calls.on = vec![9];
        assert_eq!(first(&h), off("No drone"));
    }

    #[test]
    fn one_that_it_may_be_is_offered() {
        let mut h = with(LIST);
        runs(&mut h, Source::Analog, "R5", "", Some(true));
        draft(&mut h);
        assert_eq!((current(&h).rows.last().unwrap().state.as_ref(), rows(&h).last().unwrap().as_str()), ("Same receiver and channel", "Edit Swift 75: ›"));
        assert_eq!(press_current(&h, TWIN, Key::Ok), [Wish::Edit(1), Wish::Go(Place::Craft, 0)]);
        h.receiver.running = None;
        linked(&mut h, "Avata 2", "b2");
        draft(&mut h);
        assert_eq!(rows(&h).last().unwrap(), "Edit mini: ›");
        // the user said that it is another one
        h.fleet.crafts[0].not_id = "b2".into();
        assert_eq!((twin(&h, h.draft.as_ref().unwrap()), press_current(&h, TWIN, Key::Ok)), (None, vec![]));
    }

    #[test]
    fn a_full_list() {
        let mut h = with(&LIST.repeat(MOST / 3));
        assert_eq!((h.fleet.crafts.len(), page(&h).rows[1].is_off, press(&h, MANUAL, Key::Ok)), (MOST, true, vec![]));
        runs(&mut h, Source::Analog, "F4", "", Some(true));
        assert_eq!((first(&h), press(&h, CURRENT, Key::Ok)), (off("List full"), vec![]));
        h.draft = Some(Craft::default());
        assert_eq!(press_current(&h, SAVE, Key::Ok), []);
        runs(&mut h, Source::Analog, "R5", "Swift 75", Some(true));
        assert_eq!(press(&h, CURRENT, Key::Ok), [Wish::Edit(1), Wish::Go(Place::Craft, 0)]);
    }

    /// While its page was open the list or the link has changed
    #[test]
    fn what_changed_before_it_was_saved() {
        // the question "Is this mini?" was answered over the page
        let mut h = with(LIST);
        linked(&mut h, "Avata 2", "b2");
        draft(&mut h);
        h.fleet.crafts[0].id = "b2".into();
        assert_eq!(press_current(&h, SAVE, Key::Ok), [Wish::Edit(0), Wish::Go(Place::Craft, 0)]);
        assert_eq!((rows(&h)[0].as_str(), current(&h).rows.last().unwrap().id), ("Edit: ›", KNOWN));
        // another one, or none
        for (on, id) in [(Some(true), "c3"), (Some(false), ""), (None, "")] {
            let mut h = with(LIST);
            linked(&mut h, "Avata 2", "b2");
            draft(&mut h);
            (h.link.linked, h.dji_id) = (on, id.into());
            assert_eq!((current(&h).rows[0].is_off, press_current(&h, SAVE, Key::Ok)), (true, vec![]), "{on:?} {id}");
        }
        let mut h = with(LIST);
        runs(&mut h, Source::Analog, "F4", "", Some(true));
        draft(&mut h);
        h.receiver.picture = Some(false);
        assert_eq!(saved(&h).crafts.len(), 4, "only the picture is gone");
        runs(&mut h, Source::Analog, "F5", "", Some(true));
        assert_eq!(press_current(&h, SAVE, Key::Ok), []);
        h.receiver.running = None;
        assert_eq!((current(&h).rows[0].state.as_ref(), press_current(&h, SAVE, Key::Ok)), ("Not active now", vec![]));
    }

    /// Started after power-on as it is called now
    #[test]
    fn the_last_one_has_its_name() {
        for (last, name) in [("last=analog|F4|\n", "Analog drone"), ("last=analog|R5|Swift 75\n", "Swift 75")] {
            let mut h = with(&format!("{last}{LIST}"));
            runs(&mut h, Source::Analog, "F4", "", Some(true));
            draft(&mut h);
            assert_eq!(saved(&h).last.unwrap().name, name);
        }
    }

    /// One with a number is offered, too, when what is received has none
    #[test]
    fn a_recognised_one_may_be_it() {
        let mut h = with("craft=none||mini\npaired=0|0|a1\ncraft=none||Avata 2\npaired=0|0|b2\ncraft=fpvos|CH 15|Martin\npaired=0|0|c3\n");
        runs(&mut h, Source::Fpvos, "CH 15", "", Some(true));
        draft(&mut h);
        assert_eq!(press_current(&h, TWIN, Key::Ok), [Wish::Edit(2), Wish::Go(Place::Craft, 0)]);
        h.receiver.running = None;
        linked(&mut h, "Avata 2", "");
        draft(&mut h);
        assert_eq!(press_current(&h, TWIN, Key::Ok), [Wish::Edit(1), Wish::Go(Place::Craft, 0)]);
    }

    #[test]
    fn nothing_while_armed() {
        let mut h = with(LIST);
        runs(&mut h, Source::Hdzero, "R1", "", Some(true));
        draft(&mut h);
        h.armed = true;
        assert!(first(&h) == off("Drone armed") && page(&h).rows[1].is_off && current(&h).rows[0].is_off);
        for id in 0..9 {
            assert_eq!((press(&h, id, Key::Ok), press_current(&h, id, Key::Ok)), (vec![], vec![]));
        }
        assert_eq!(crate::aircraft::press_add(&h, 2, Key::Ok), []);
    }
}
