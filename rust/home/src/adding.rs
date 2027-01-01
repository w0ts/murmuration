//! The plus behind the drones of the first page: the drone that is active now, or one set up by hand (aircraft.rs).
//!
//! Active is only what is received at this moment: a receiver of ours with a picture, or a drone on DJI's own link. A receiver without
//! a picture tells of no drone, and one that was seen earlier is not there any more. Nothing here asks anything of the radio.
//!
//! What the drone calls itself (own_name.rs) is proposed as its name, and saved beside the name that the user gives: by it the drone is known
//! when it is on again. It is taken when the page opens. What is heard later changes nothing there.

use home_ui::Key;

use crate::afresh::File;
use crate::channels::Source;
use crate::drone_rows::{self, Whose};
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
const OWN: i32 = 8;
/// And the number of the drone in the list
const RENAMED: i32 = 40;

/// For all drones: only Analog reads a drone's own
const BANDS: [&str; 2] = ["max_bandwidth", "band"];

/// The drone that is active now, or why there is none
fn active(h: &Home) -> Result<Craft, &'static str> {
    if let Some(c) = h.receives() {
        let craft = Craft { source: c.source, channel: c.channel.clone(), name: c.name.clone(), own_name: h.calls.own, ..Craft::default() };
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

/// Both say what they are called, and that is not the same
fn is_other(a: &Craft, b: &Craft) -> bool {
    a.own_name.is_some() && b.own_name.is_some() && a.own_name != b.own_name
}

/// What is saved of it. A tile that it was started from and that is another drone's does not name it
fn draft(c: Craft) -> Craft {
    Craft { name: c.own_name.map_or_else(|| c.name.clone(), |own| own.to_string()), ..c }.called("")
}

/// Where it is in the list: the one whose radio says so, DJI's by its number, the others by what they call themselves, then by the tile
/// that they were started from
fn listed(h: &Home, c: &Craft) -> Option<usize> {
    let place = |is: &dyn Fn(&Craft) -> bool| h.fleet.crafts.iter().position(is);
    if let (None, false, [i]) = (h.receives(), h.link.linked == Some(true), &h.calls.on[..]) {
        return Some(*i);
    }
    if c.source == Source::Dji {
        return place(&|o| !c.id.is_empty() && o.source == c.source && o.id == c.id);
    }
    // two may have the same name in themselves
    let is_it = |o: &Craft| c.own_name.is_some() && (o.source, o.own_name) == (c.source, c.own_name);
    let by_own = place(&|o| is_it(o) && o.is_same(c)).or_else(|| place(&|o| is_it(o) && o.channel == c.channel)).or_else(|| place(&is_it));
    // changed to another channel in flight it is still that one
    let named = |o: &Craft| !c.name.is_empty() && (o.source, &o.name) == (c.source, &c.name) && !is_other(o, c);
    let by_tile = || place(&|o| o.is_same(c) && !is_other(o, c)).or_else(|| place(&named));
    // set up by hand under the name that it has in itself
    let own = c.own_name.map(|own| own.to_string());
    let by_hand = || place(&|o| o.source == c.source && o.own_name.is_none() && own.as_ref().is_some_and(|own| o.name.eq_ignore_ascii_case(own)));
    by_own.or_else(by_hand).or_else(by_tile)
}

/// One of the list that it may be, and nobody can tell
fn twin(h: &Home, c: &Craft) -> Option<usize> {
    let may_be = |o: &Craft| o.source == c.source && o.channel == c.channel && !is_other(o, c) && (c.id.is_empty() || (o.id.is_empty() && o.not_id != c.id));
    let named = |o: &Craft| may_be(o) && o.name == c.name;
    h.fleet.crafts.iter().position(named).or_else(|| h.fleet.crafts.iter().position(may_be))
}

/// Drones of the same receiver and channel that had another craft name: it may be one of them, renamed in Betaflight
fn renamed<'h>(h: &'h Home, c: &'h Craft) -> impl Iterator<Item = (usize, &'h Craft)> {
    let is = |o: &Craft| (o.source, &o.channel) == (c.source, &c.channel) && is_other(o, c);
    h.fleet.crafts.iter().enumerate().filter(move |(_, o)| is(o))
}

/// The drone of the list takes over the craft name, and all that it has stays with it
fn take_over(h: &Home, c: &Craft, id: i32) -> Vec<Wish> {
    let of = usize::try_from(id - RENAMED).ok().and_then(|at| renamed(h, c).find(|(i, _)| *i == at));
    let Some((i, o)) = of.filter(|_| listed(h, c).is_none() && is_there(h, c)) else { return vec![] };
    let fleet = h.fleet.with(i, Craft { own_name: c.own_name, ..o.clone() });
    let called = h.receives().map(|_| Wish::Called(o.name.clone()));
    std::iter::once(Wish::Keep(Box::new(fleet))).chain(called).chain(edit(i)).collect()
}

/// Or nobody knows which ones are in it
pub(crate) fn is_full(h: &Home) -> bool {
    h.fleet.crafts.len() >= MOST || h.fleet.is_unread()
}

/// Those that are not shown count, too: the file holds no more
fn why_full(h: &Home) -> String {
    if h.fleet.is_unread() {
        return h.files.said(File::Drones).into();
    }
    let all = 0..h.fleet.crafts.len();
    let hidden: Vec<Source> = all.filter(|i| h.drone(*i).is_none()).map(|i| h.fleet.crafts[i].source).collect();
    if hidden.is_empty() {
        return "List full".into();
    }
    let missing: Vec<_> = Source::ALL.into_iter().filter(|s| hidden.contains(s)).map(|s| s.about().name).collect();
    format!("List full, {} hidden: {} not loaded", hidden.len(), missing.join(", "))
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
            None if is_full(h) => (current.off(why_full(h)), None),
            None => {
                let sub = c.sub();
                let known: Vec<_> = renamed(h, &c).map(|(_, o)| &*o.name).collect();
                let state = match (c.own_name, &known[..]) {
                    (None, _) => sub,
                    (Some(own), []) => format!("{own}, {sub}"),
                    (Some(own), [one]) => format!("{own}. {one} renamed?"),
                    (Some(own), _) => format!("{own}. Renamed?"),
                };
                (current.state(state).value("›"), None)
            }
        },
        Err(why) => (current.off(why), None),
    };
    let row = Row::new(MANUAL, "Manual setup");
    let manual = manual.map(str::to_owned).or_else(|| is_full(h).then(|| why_full(h)));
    let manual = manual.map_or_else(|| row.clone().help("Receiver, channel, name").value("›"), |why| row.clone().off(why));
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
        None => vec![Wish::Draft(Box::new(drone_rows::with_usual(h, draft(c)))), Wish::Go(Place::Current, 0)],
    }
}

// ---- what is saved ----

/// The receiver's own setting
fn band<'a>(h: &'a Home, source: Source) -> Option<Row<'a>> {
    let part = h.parts.find(h.engine(source)?)?;
    let field = part.fields.iter().find(|f| BANDS.contains(&&*f.key) && f.turns())?;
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
        None if is_full(h) => save.off(why_full(h)),
        None => save,
    };
    let name = Row { is_off: h.armed, ..Row::new(NAMED, "Name").value(&c.name) };
    let of = renamed(h, c).filter(|_| listed(h, c).is_none() && is_there(h, c));
    let renamed = of.map(|(i, o)| {
        let was = o.own_name.map_or(String::new(), |own| format!("Craft name was {own}"));
        Row { is_off: h.armed, ..Row::new(RENAMED + i as i32, format!("Update {}", o.name)).state(was).value("›") }
    });
    page.rows = std::iter::once(save).chain(renamed).chain([name, Row::new(RECEIVER, "Receiver").value(about.name)]).collect();
    page.rows.push(Row::new(CHANNEL, "Channel").value(c.source.mhz(&c.channel).map_or("Automatic".into(), |mhz| format!("{}, {mhz} MHz", c.channel))));
    page.rows.extend(band(h, c.source));
    page.rows.extend(drone_rows::rows(h, c, Whose::New).into_iter().map(|row| Row { is_off: h.armed || row.is_off, ..row }));
    page.rows.extend((!c.id.is_empty()).then(|| Row::new(KNOWN, "Recognised").value("Yes")));
    page.rows.extend(c.own_name.map(|own| Row::new(OWN, "Craft name").value(own.to_string())));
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
            None => save(h, &drone_rows::again(h, c.clone(), Whose::New.from(h))),
        },
        NAMED => vec![Wish::Type { title: "Name".into(), text: c.name.clone(), key: String::new(), most: NAME, typed: Typed::Name }],
        TWIN => twin(h, c).map_or(vec![], edit),
        RENAMED.. => take_over(h, c, id),
        _ => drone_rows::pressed(h, c, id, Whose::New).map_or(vec![], |c| vec![Wish::Draft(Box::new(c))]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::parse;
    use crate::home::Dji;
    use crate::list::reach_test::installed;
    use crate::own_name::OwnName;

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

    /// Without what the drones keep for themselves: that is in another file
    fn bare(f: &Fleet) -> Fleet {
        let crafts = f.crafts.iter().map(|c| Craft { own: Default::default(), ..c.clone() }).collect();
        Fleet { crafts, ..f.clone() }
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

    fn says(h: &mut Home, name: &str) {
        h.calls.own = OwnName::new(name.as_bytes());
    }

    /// The drone's own name with all that is received: one press saves it
    #[test]
    fn its_own_name_is_proposed() {
        for (source, channel, sub) in [
            (Source::Analog, "F4", "Kestrel 5, Analog, F4"),
            (Source::Hdzero, "R1", "Kestrel 5, HDZero, R1"),
            (Source::Fpvos, "CH 25", "Kestrel 5, fpvOS, CH 25"),
        ] {
            let mut h = with(LIST);
            says(&mut h, "Kestrel 5");
            runs(&mut h, source, channel, "", Some(true));
            assert_eq!(first(&h), (false, sub.into(), "›".into()));
            draft(&mut h);
            let all = rows(&h);
            assert_eq!((all[0].as_str(), all[1].as_str(), all.last().unwrap().as_str()), ("Save: ", "Name: Kestrel 5", "Craft name: Kestrel 5"));
            assert!(current(&h).rows.iter().any(|r| r.label.as_deref().unwrap().to_lowercase().contains("bandwidth")));
            let f = saved(&h);
            let c = &f.crafts[3];
            assert_eq!((c.source, &*c.channel, &*c.name, c.own_name), (source, channel, "Kestrel 5", h.calls.own));
            assert_eq!(parse(&f.text()), bare(&f), "and it is in the file");
        }
    }

    /// Under another name it is that one still: by its name in itself, on any channel, after power-on without a tile
    #[test]
    fn known_by_its_own_name() {
        let mut h = with(LIST);
        says(&mut h, "Kestrel 5");
        runs(&mut h, Source::Analog, "F4", "", Some(true));
        let c = draft(&mut h);
        h.draft = Some(c.called("whoop"));
        h.fleet = saved(&h);
        assert_eq!(press_current(&h, SAVE, Key::Ok), [Wish::Edit(3), Wish::Go(Place::Craft, 0)], "not twice");
        assert_eq!((&*h.fleet.crafts[3].name, h.fleet.crafts[3].own_name), ("whoop", h.calls.own));
        for (channel, tile) in [("F4", ""), ("R5", ""), ("R5", "Swift 75"), ("E1", "gone")] {
            runs(&mut h, Source::Analog, channel, tile, Some(true));
            assert_eq!(press(&h, CURRENT, Key::Ok), [Wish::Edit(3), Wish::Go(Place::Craft, 0)], "{channel} {tile}");
            assert_eq!(first(&h).1, "In list: whoop");
        }
        // another receiver is another drone
        runs(&mut h, Source::Hdzero, "R1", "", Some(true));
        assert_eq!(first(&h).1, "Kestrel 5, HDZero, R1");
        // of two with the name the one on this channel, or the tile
        let twin = Craft { name: "pico".into(), channel: "R1".into(), ..h.fleet.crafts[3].clone() };
        h.fleet = h.fleet.with(4, twin);
        for (channel, tile, at) in [("R1", "", 4), ("F4", "", 3), ("E1", "", 3)] {
            runs(&mut h, Source::Analog, channel, tile, Some(true));
            assert_eq!(press(&h, CURRENT, Key::Ok)[0], Wish::Edit(at), "{channel} {tile}");
        }
    }

    /// Set up by hand under that name, or without a craft name: it is offered as itself. One with another craft name is another one
    #[test]
    fn one_of_the_list_without_a_craft_name() {
        let mut h = with("craft=analog|R5|KESTREL 5\ncraft=analog|R3|Swift 75\ncraft=analog|F4|Merlin\nown_name=Merlin 3\n");
        says(&mut h, "Kestrel 5");
        runs(&mut h, Source::Analog, "E1", "", Some(true));
        assert_eq!(press(&h, CURRENT, Key::Ok)[0], Wish::Edit(0));
        runs(&mut h, Source::Analog, "R3", "Swift 75", Some(true));
        assert_eq!(press(&h, CURRENT, Key::Ok)[0], Wish::Edit(0), "its name is better than the tile");
        says(&mut h, "Pico");
        assert_eq!(press(&h, CURRENT, Key::Ok)[0], Wish::Edit(1), "the tile");
        runs(&mut h, Source::Analog, "R3", "", Some(true));
        draft(&mut h);
        assert_eq!(rows(&h).last().unwrap(), "Edit Swift 75: ›", "it may be that one");
        // started from Merlin's tile, and it says that it is another one
        runs(&mut h, Source::Analog, "F4", "Merlin", Some(true));
        let c = draft(&mut h);
        assert_eq!((&*c.name, rows(&h).last().unwrap().as_str()), ("Pico", "Craft name: Pico"));
        assert_eq!(saved(&h).crafts.len(), 4);
    }

    /// What comes, changes or goes while the page is open changes nothing of what is saved
    #[test]
    fn a_name_that_comes_and_goes() {
        for (before, after) in [("", "Kestrel 5"), ("Kestrel 5", "Merlin"), ("Kestrel 5", "")] {
            let mut h = with(LIST);
            says(&mut h, before);
            runs(&mut h, Source::Analog, "F4", "", Some(true));
            let c = draft(&mut h);
            let (page, was) = (rows(&h), saved(&h));
            says(&mut h, after);
            assert_eq!((rows(&h), saved(&h)), (page, was.clone()), "{before} {after}");
            assert_eq!((&was.crafts[3], c.own_name), (&c, OwnName::new(before.as_bytes())));
        }
    }

    /// Without one, or with one that is none, all is as it was before there were any. DJI's link names its drones itself
    #[test]
    fn without_a_craft_name() {
        for junk in ["", "   ", "12345678901234567", "a\nb", "a\tb", "\u{1b}[2J", "café", "\u{202e}abc"] {
            let mut h = with(LIST);
            says(&mut h, junk);
            runs(&mut h, Source::Analog, "F4", "", Some(true));
            assert_eq!((first(&h).1.as_str(), &*draft(&mut h).name), ("Analog, F4", "Analog drone"), "{junk:?}");
            assert!(rows(&h).iter().all(|r| !r.starts_with("Craft name")) && !saved(&h).text().contains("own_name"));
        }
        let mut h = with(LIST);
        says(&mut h, "Kestrel 5");
        linked(&mut h, "Avata 2", "b2");
        let c = draft(&mut h);
        assert_eq!((&*c.name, c.own_name), ("Avata 2", None));
    }

    /// Signs that mean something in the file, in a path or on a web page
    #[test]
    fn a_name_is_only_text() {
        for name in ["a|b=c|d", "own_name=x", "../../etc", "..", "<b>\"x\"</b>", "a\\b'c;$(x)", "craft=analog|R5|", "~~~~~~~~~~~~~~~~"] {
            let mut h = with(LIST);
            says(&mut h, name);
            runs(&mut h, Source::Analog, "F4", "", Some(true));
            draft(&mut h);
            let f = saved(&h);
            assert_eq!((f.crafts.len(), &*f.crafts[3].name, f.crafts[3].own_name), (4, name, h.calls.own));
            assert_eq!(parse(&f.text()), bare(&f), "{name}");
        }
    }

    /// The field left empty: its own name again
    #[test]
    fn an_empty_name() {
        let own = Craft { source: Source::Analog, own_name: OwnName::new(b"Kestrel 5"), ..Craft::default() };
        assert_eq!((own.called("").name, own.called("whoop").name), ("Kestrel 5".into(), "whoop".into()));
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
