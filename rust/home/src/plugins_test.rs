//! On/Off on the disk: what the set says then, what is refused, and that nothing is lost when a start fails or the Mac was here.

use super::*;
use crate::channels::Source;
use crate::fleet::Craft;
use crate::home::Receiver;
use crate::testing::Folder;

const API: &str = "offers start 1 1\n";
/// Name, what it needs, what it offers
const ALL: [(&str, &str, &str); 7] = [
    ("core", "needs start 1\n", "offers core 1 1\n"),
    ("home", "needs start 1\nneeds core 1\n", "offers home 1 1\n"),
    ("screencast", "needs start 1\nneeds home 1\n", "offers guard 1 1\n"),
    ("pcdisplay", "needs start 1\nneeds home 1\n", ""),
    ("analog", "needs start 1\nneeds home 1\nneeds guard 1\n", ""),
    ("fpvos", "needs start 1\nneeds home 1\nneeds guard 1\n", ""),
    ("aircraft_list", "needs start 1\nneeds home 1\n", ""),
];
const INCLUDED: [&str; 4] = ["core", "home", "screencast", "aircraft_list"];

fn list_of(name: &str) -> String {
    let (_, needs, offers) = ALL.iter().find(|a| a.0 == name).unwrap();
    format!("tinkerglass-module 1\n{needs}{offers}file start 0644 u:object_r:x:s0 {} 1\n", sum_of(name.get(..1).unwrap()))
}

fn line(name: &str) -> Line {
    Line { name: name.into(), folder: "v1.0-0a1b2c3d".into(), sha: sum_of(&list_of(name)) }
}

fn set(names: &[&str]) -> String {
    text_of(&names.iter().map(|n| line(n)).collect::<Vec<_>>())
}

fn report(names: &[&str]) -> String {
    let lines: String = names.iter().map(|n| format!("module {n} v1.0-0a1b2c3d runs\n")).collect();
    format!("tinkerglass-modules 1\nran set\n{lines}")
}

/// All of them on the disk, these in the set
fn goggles(on: &[&str]) -> Folder {
    let d = Folder::new("plugins");
    for name in names() {
        let file = name.get(..1).unwrap();
        d.put(&format!("{name}/v1.0-0a1b2c3d/list"), list_of(name), 1);
        d.put(&format!("{name}/v1.0-0a1b2c3d/start"), file, 1);
    }
    d.put("set", set(on), 1);
    d
}

fn names() -> Vec<&'static str> {
    ALL.iter().map(|a| a.0).collect()
}

fn read(d: &Folder, ran: &[&str]) -> Plugins {
    Plugins::read(&d.path(""), API, &report(ran))
}

fn switch(d: &Folder, id: &str, on: bool) -> Result<(), String> {
    read(d, &names()).store(&d.path(""), &d.path("tries"), id, on)
}

fn text(d: &Folder, file: &str) -> String {
    fs::read_to_string(d.path(file)).unwrap_or_default()
}

/// For the tests of other pages
pub(crate) fn some() -> Plugins {
    read(&goggles(&names()), &names())
}

fn home(plugins: Plugins) -> Home<'static> {
    Home { plugins, ..Home::default() }
}

fn seen(h: &Home) -> Vec<String> {
    page(h).rows.iter().map(|r| format!("{} {} {}", r.label.as_deref().unwrap(), r.value, r.state).trim().to_owned()).collect()
}

#[test]
fn off_and_on_again_is_the_same_set() {
    let (d, all) = (goggles(&names()), names());
    d.put("tries", "2 old", 1);
    switch(&d, "analog", false).unwrap();
    assert_eq!(text(&d, "set"), set(&["core", "home", "screencast", "pcdisplay", "fpvos", "aircraft_list"]));
    assert_eq!(text(&d, "known"), set(&all), "tgd does not read it: the way back on");
    assert!(!d.path("tries").exists(), "the new set has all its tries");
    switch(&d, "analog", true).unwrap();
    assert_eq!(text(&d, "set"), set(&all), "in its old place: they are loaded in this order");
    assert_eq!(fs::read_dir(d.path("")).unwrap().count(), all.len() + 2, "nothing is left beside them");
}

/// They are always included, and no plugins
#[test]
fn what_is_always_included_is_no_plugin() {
    let d = goggles(&names());
    let was = text(&d, "set");
    assert!(always().eq(INCLUDED));
    for id in INCLUDED {
        assert_eq!(switch(&d, id, false).unwrap_err(), "Always included", "{id}: whoever asks for it");
    }
    assert_eq!((switch(&d, "none", false).unwrap_err(), text(&d, "set"), d.path("known").exists()), ("Not available".into(), was, false));
    let h = home(read(&d, &names()));
    assert_eq!(seen(&h), ["Analog On", "fpvOS On", "PC display On"]);
    let web = crate::web::show(&h, crate::web::May::Change, crate::home::Place::Plugins, 0, "");
    let web = web.split("\"rows\"").last().unwrap();
    assert!(web.contains("Analog") && !["Core", "Home\"", "Network", "Aircraft"].iter().any(|n| web.contains(n)), "{web}");
    // nor is a number that a browser makes up one of theirs
    let theirs = (PLUGIN..PLUGIN + 20).flat_map(|id| press(&h, id, Key::Ok));
    assert!(theirs.into_iter().all(|w| matches!(w, Wish::Plugin(id, _) if !INCLUDED.contains(&&*id))));
}

/// A version before this one could switch them off
#[test]
fn one_that_was_off_comes_back() {
    let without = ["core", "home", "pcdisplay"];
    let old = || {
        let d = goggles(&without);
        d.put("known", set(&names()), 1);
        d.put("tries", "2 old", 1);
        d
    };
    let bring = |d: &Folder| read(d, &without).bring(&d.path(""), &d.path("tries")).unwrap();
    // at the start of Home, for the next start of the screen
    let d = old();
    assert!(bring(&d));
    assert_eq!(text(&d, "set"), set(&["core", "home", "screencast", "pcdisplay", "aircraft_list"]));
    assert_eq!((text(&d, "known"), d.path("tries").exists()), (set(&names()), false));
    let p = read(&d, &without);
    assert!(p.is_changed() && !bring(&d), "Restart screen is offered, and nothing is left to do");
    // or with a change
    let d = old();
    switch(&d, "pcdisplay", false).unwrap();
    assert_eq!(text(&d, "set"), set(&["core", "home", "screencast", "aircraft_list"]));
    // never when that start would fail: a file that is not whole, a need that nobody meets
    let d = old();
    d.put("screencast/v1.0-0a1b2c3d/start", "x", 1);
    d.put("aircraft_list/v1.0-0a1b2c3d/list", "x", 1);
    assert!(!bring(&d));
    switch(&d, "pcdisplay", false).unwrap();
    assert_eq!(text(&d, "set"), set(&["core", "home"]), "and the change is made all the same");
    // tgd took it out again after a failed start: not a second time, unless it is another version of it
    let d = old();
    assert!(bring(&d));
    d.put("set", set(&without), 1);
    assert!(!bring(&d));
    let newer = Line { folder: "v2.0-0a1b2c3d".into(), ..line("aircraft_list") };
    for file in ["list", "start"] {
        d.put(&format!("aircraft_list/v2.0-0a1b2c3d/{file}"), text(&d, &format!("aircraft_list/v1.0-0a1b2c3d/{file}")), 1);
    }
    d.put("known", text_of(&[line("core"), line("home"), line("pcdisplay"), newer.clone()]), 1);
    assert!(bring(&d) && text(&d, "set").contains("aircraft_list v2.0-"));
}

/// tgd puts the good set in the place of the failed one a moment later: written in between, the failed one would have all its tries again
#[test]
fn nothing_comes_back_while_the_good_set_runs() {
    let without = ["core", "home", "pcdisplay"];
    let d = goggles(&without);
    d.put("known", set(&names()), 1);
    d.put("tries", "2 old", 1);
    let good = Plugins::read(&d.path(""), API, &report(&["core", "home"]).replace("ran set", "ran good"));
    assert_eq!(good.bring(&d.path(""), &d.path("tries")), Ok(false));
    assert_eq!((text(&d, "set"), text(&d, "tries"), d.path("brought").exists()), (set(&without), "2 old".into(), false));
    assert!(read(&d, &without).bring(&d.path(""), &d.path("tries")).unwrap(), "the start after that one");
}

/// Nor by hand in that moment, with whatever else is switched; afterwards everything can be
#[test]
fn nothing_is_switched_while_the_failed_set_is_there() {
    let (failed, good) = (set(&names()), set(&["core", "home", "aircraft_list", "pcdisplay"]));
    let d = goggles(&names());
    d.put("known", set(&names()), 1);
    d.put("tries", format!("3 {}\n", sum_of(&failed)), 1);
    let ran = report(&["core", "home", "aircraft_list", "pcdisplay"]).replace("ran set", "ran good");
    let press = |id: &str, on: bool| Plugins::read(&d.path(""), API, &ran).store(&d.path(""), &d.path("tries"), id, on);
    assert_eq!(press("pcdisplay", false).unwrap_err(), "Changed meanwhile. Try again");
    assert_eq!(text(&d, "set"), failed);
    d.put("set", &good, 1);
    d.put("tries", format!("0 {}\n", sum_of(&good)), 1);
    press("screencast", true).unwrap();
    press("pcdisplay", false).unwrap();
}

/// It came back once, and tgd took it out again, or the power went twice: from Status it is switched on by hand
#[test]
fn one_that_stays_off_is_switched_on_in_status() {
    let without = ["core", "home", "pcdisplay"];
    let d = goggles(&without);
    d.put("known", set(&names()), 1);
    assert!(read(&d, &without).bring(&d.path(""), &d.path("tries")).unwrap());
    d.put("set", set(&without), 1);
    let h = home(read(&d, &without));
    assert!(!h.plugins.bring(&d.path(""), &d.path("tries")).unwrap());
    let press = |h: &Home, name: &str| {
        let id = crate::status::page(h).rows.iter().find(|r| r.label.as_deref() == Some(name)).unwrap().id;
        crate::status::press(h, id, Key::Ok)
    };
    assert_eq!(press(&h, "Network and web page"), [Wish::Plugin("screencast".into(), true)]);
    switch(&d, "screencast", true).unwrap();
    assert!(text(&d, "set").contains("screencast"));
    // it is on, and its files are gone: nothing to switch
    let h = home(read(&d, &without));
    assert!(matches!(press(&h, "Network and web page")[..], [Wish::OpenLog { .. }]));
    fs::remove_file(d.path("aircraft_list/v1.0-0a1b2c3d/list")).unwrap();
    assert!(matches!(press(&home(read(&d, &without)), "Aircraft list filter")[..], [Wish::OpenLog { .. }]));
}

/// The wearer still learns of it: in Status
#[test]
fn one_that_does_not_run_is_told() {
    let d = goggles(&names());
    let of = |report: &str| Plugins::read(&d.path(""), API, report);
    let words = |p: &Plugins| p.missing().into_iter().map(|m| format!("{} {}", m.name, m.word)).collect::<Vec<_>>();
    assert_eq!(words(&of(&report(&names()))), [""; 0]);
    assert_eq!(words(&of("")), [""; 0], "a version with its parts inside");
    let p = of(&report(&names()).replace("screencast v1.0-0a1b2c3d runs", "screencast v1.0-0a1b2c3d damaged"));
    assert_eq!(words(&p), ["Network and web page Not running"]);
    let h = home(p);
    let status = crate::status::page(&h);
    assert_eq!(status.rows.iter().map(|r| (r.label.as_deref().unwrap(), &*r.value)).collect::<Vec<_>>(), [("Network and web page", "Not running")]);
    assert_eq!((crate::status::color(&h), crate::status::press(&h, status.rows[0].id, Key::Ok).len()), (crate::kit::BAD, 1));
    assert_eq!(words(&of(&report(&["core", "home", "screencast"]))), ["Aircraft list filter After restart"]);
    d.put("known", set(&names()), 1);
    d.put("set", set(&["core", "home", "aircraft_list"]), 1);
    assert_eq!(words(&of(&report(&["core", "home", "aircraft_list"]))), ["Network and web page Off"]);
    fs::remove_file(d.path("known")).unwrap();
    assert_eq!(words(&of(&report(&["core", "home", "aircraft_list"]))), ["Network and web page Missing"]);
}

#[test]
fn what_others_need_stays() {
    let d = goggles(&names());
    d.put("pcdisplay/v1.0-0a1b2c3d/list", "tinkerglass-module 1\noffers screen 1 1\n", 1);
    d.put("analog/v1.0-0a1b2c3d/list", "tinkerglass-module 1\nneeds screen 1\n", 1);
    assert_eq!(switch(&d, "pcdisplay", false).unwrap_err(), "Needed by Analog");
    switch(&d, "analog", false).unwrap();
    switch(&d, "pcdisplay", false).unwrap();
    assert_eq!(switch(&d, "analog", true).unwrap_err(), "Needs PC display");
    // whatever a press or a browser says
    let h = home(read(&d, &names()));
    let off = page(&h).rows.into_iter().filter(|r| r.is_off).map(|r| r.id).collect::<Vec<_>>();
    assert!(!off.is_empty() && off.iter().all(|id| [Key::Ok, Key::Left, Key::Right].iter().all(|k| press(&h, *id, *k).is_empty())));
    switch(&d, "pcdisplay", true).unwrap();
    switch(&d, "analog", true).unwrap();
    assert_eq!(text(&d, "set"), set(&names()));
}

/// tgd puts the last good set in the place of one that fails: the plugin of the failed one is off, and still there
#[test]
fn after_a_failed_start_it_can_be_tried_again() {
    let d = goggles(&names());
    switch(&d, "fpvos", false).unwrap();
    let good = text(&d, "set");
    switch(&d, "fpvos", true).unwrap();
    d.put("set", &good, 1);
    let on = ["core", "home", "screencast", "pcdisplay", "analog", "aircraft_list"];
    let h = home(Plugins::read(&d.path(""), API, &report(&on).replace("ran set", "ran good")));
    assert_eq!(&*page(&h).note, "Start failed: last good plugins loaded.");
    assert!(seen(&h).contains(&"fpvOS Off".to_owned()), "{:?}", seen(&h));
    switch(&d, "fpvos", true).unwrap();
    assert_eq!(text(&d, "set"), set(&names()));
}

#[test]
fn a_break_between_the_two_files_changes_nothing() {
    let d = goggles(&names());
    let (_, known) = read(&d, &names()).with("analog", false, &[]).unwrap();
    d.put("known", known, 1);
    let p = read(&d, &names());
    assert!(p.list.iter().all(|p| p.on) && !p.is_changed());
}

#[test]
fn another_hand_is_not_written_over() {
    let d = goggles(&names());
    let mine = read(&d, &names());
    let theirs = set(&["core", "home"]);
    d.put("set", &theirs, 1);
    assert_eq!(mine.store(&d.path(""), &d.path("tries"), "analog", false).unwrap_err(), "Changed meanwhile. Try again");
    assert_eq!((text(&d, "set"), d.path("known").exists()), (theirs, false));
}

/// The version in the set counts, and one whose files the Mac has removed cannot be switched on
#[test]
fn the_mac_was_here() {
    let d = goggles(&["core", "home"]);
    let old = |l: Line| Line { folder: "v0.9-00000000".into(), ..l };
    d.put("known", text_of(&[line("core"), old(line("home")), old(line("analog"))]), 1);
    let p = read(&d, &["core", "home"]);
    assert_eq!(seen(&home(p.clone())), ["Analog Off Files missing"]);
    assert_eq!(p.with("analog", true, &[]).unwrap_err(), "Files missing");
}

#[test]
fn without_modules_or_with_a_broken_set_there_is_no_page() {
    let d = goggles(&names());
    assert!(Plugins::read(&d.path(""), API, "").is_empty(), "the version has its parts inside");
    let whole = text(&d, "set");
    let twice = whole.replace("end\n", "module home v1-a b\nend\n");
    for broken in [&whole[..whole.len() - 3], &twice, "", &whole.replace("module home ", "module ../x ")] {
        d.put("set", broken, 1);
        let h = home(read(&d, &names()));
        assert!(h.plugins.is_empty() && page(&h).rows.is_empty(), "{broken}");
        assert!(switch(&d, "analog", false).is_err());
        assert_eq!(text(&d, "set"), broken);
    }
}

#[test]
fn the_page() {
    let d = goggles(&names());
    let of = |ran: &[&str]| home(read(&d, ran));
    let h = of(&names());
    assert_eq!(seen(&h), ["Analog On", "fpvOS On", "PC display On"]);
    let id = |h: &Home, name: &str| page(h).rows.iter().find(|r| r.label.as_deref() == Some(name)).map(|r| r.id);
    assert_eq!(id(&h, "Restart screen"), None, "nothing is different");
    assert_eq!(press(&h, id(&h, "Analog").unwrap(), Key::Left), [Wish::Plugin("analog".into(), false)]);
    switch(&d, "analog", false).unwrap();
    let h = of(&names());
    assert!(seen(&h).contains(&"Analog Off After restart".to_owned()));
    assert_eq!(press(&h, id(&h, "Restart screen").unwrap(), Key::Ok), [Wish::Power(Do::Plugins)]);
    let djis = Craft { source: Source::Dji, ..Craft::default() };
    let on = Home { receiver: Receiver { running: Some(djis), ..Receiver::default() }, ..h };
    assert_eq!(press(&on, APPLY, Key::Ok), [Wish::Power(Do::Plugins)], "DJI's own link");
    // a receiver, or a scan, a start, an end
    let busy = Home { receiver: Receiver { busy: true, ..Receiver::default() }, ..on };
    assert_eq!((press(&busy, APPLY, Key::Ok), &*page(&busy).rows[0].state), (vec![], "Receiver on"));
    // the start after that one
    assert_eq!(id(&of(&["core", "home", "screencast", "pcdisplay", "fpvos", "aircraft_list"]), "Restart screen"), None);
    // tgd says why one does not run
    let damaged = report(&names()).replace("fpvos v1.0-0a1b2c3d runs", "fpvos v1.0-0a1b2c3d damaged: list is missing");
    let h = home(Plugins::read(&d.path(""), API, &damaged));
    assert!(seen(&h).contains(&"fpvOS On Not running".to_owned()), "{:?}", seen(&h));
}

/// Those that are delivered as modules without a `mod` line of their own would show the name of their folder
#[test]
fn each_has_a_name() {
    let d = goggles(&names());
    for id in ["core", "screencast", "listener", "backpack", "realview_wide"] {
        assert_ne!(called(id, &d.path("")), id);
    }
    d.put("raven/settings", "mod\traven\tRaven Analog\n", 1);
    assert_eq!(called("raven", &d.path("raven")), "Raven Analog");
}

/// Made anew without those that are off, `clean` on the Mac would delete them
#[test]
fn a_damaged_list_of_all_is_left_as_it_is() {
    let d = goggles(&names());
    switch(&d, "analog", false).unwrap();
    let (was, whole) = (text(&d, "set"), text(&d, "known"));
    for broken in [&whole[..whole.len() - 3], ""] {
        d.put("known", broken, 1);
        assert_eq!(switch(&d, "fpvos", false).unwrap_err(), "List damaged. Repair from computer");
        assert_eq!((text(&d, "set"), text(&d, "known")), (was.clone(), broken.to_owned()));
        let h = home(read(&d, &names()));
        assert!(page(&h).note.contains("List damaged") && page(&h).rows.iter().filter(|r| r.id >= PLUGIN).all(|r| r.is_off), "{:?}", seen(&h));
    }
}

/// tgd counts only the starts at power-on. A set that does not come up after "Restart screen" has used one of its two tries
#[test]
fn a_restart_counts_as_a_try() {
    let d = goggles(&names());
    let sum = "a".repeat(64);
    count_try(&d.path("set"), &d.path("tries")).unwrap();
    let said = text(&d, "tries");
    assert_eq!((said.len(), &said[..2], said.ends_with('\n')), (sum.len() + 3, "1 ", true));
    assert_eq!(said[2..66], crate::plugins::sum_of(&text(&d, "set")));
    assert_eq!(sum_of("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    switch(&d, "analog", false).unwrap();
    assert!(!d.path("tries").exists(), "another set has all of its own");
}
