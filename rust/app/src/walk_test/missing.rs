//! A load without a receiver, here fpvOS: its drones are not shown, and stay in the file as they are.

use std::fs;

use home_pages::fleet::{load, parse};
use home_pages::home::Wish;
use home_pages::receive::Doing;

use super::*;
use crate::run::Start;

const LIST: &str = "resume=1\nlast=fpvos|CH 15|Martin\ncraft=fpvos|CH 15|Martin\npaired=1|0|b2\ncraft=none||mini\npaired=0|0|DJI123\n\
                    craft=analog|R5|Swift 75\nradio=77686f6f700000000000\ncraft=analog|R1|wing\n";

pub(super) fn all(w: &World) {
    the_tiles(w);
    after_power_on(w);
    the_one_on(w);
    the_one_that_runs(w);
    w.away("data/home/aircraft");
}

fn without_fpvos(w: &World) -> App {
    let mut app = w.calm(Air::Nothing);
    app.parts.list.retain(|p| p.id != "fpvos");
    w.put("data/home/aircraft", LIST);
    app.fleet = parse(LIST);
    app.go(Place::Home, 0);
    app
}

/// "Martin" as he was, wherever the others went
fn is_kept(w: &World, app: &App) -> bool {
    let file = load(&w.0.join("data/home/aircraft"));
    file == app.fleet && file.last == parse(LIST).last && file.crafts[0] == parse(LIST).crafts[0]
}

fn in_focus(app: &mut App, at: usize) -> String {
    app.focus = Focus { line: Line::Craft, at, ..Focus::default() };
    let focus = app.focus;
    app.with_home(|h| home_pages::first::tells(h, focus)).0
}

fn the_tiles(w: &World) {
    let mut app = without_fpvos(w);
    assert_eq!([0, 1, 2, 3].map(|at| in_focus(&mut app, at)), ["mini", "Swift 75", "wing", "Add drone"]);
    let shown = app.with_home(|h| h.drones().into_iter().filter_map(|i| Some(h.drone(i)?.name.clone())).collect::<Vec<_>>());
    assert_eq!(shown, ["mini", "Swift 75", "wing"]);
    // held, removed: this one, and no other
    in_focus(&mut app, 1);
    hold_ok(&mut app);
    drones::choose(&mut app, "Remove");
    drones::choose(&mut app, "Remove");
    assert_eq!(app.fleet.crafts.iter().map(|c| &*c.name).collect::<Vec<_>>(), ["Martin", "mini", "wing"]);
    assert!(is_kept(w, &app));
    // moved: the two that are seen change places
    in_focus(&mut app, 0);
    hold_ok(&mut app);
    drones::choose(&mut app, "Move");
    press(&mut app, Key::Right);
    press(&mut app, Key::Ok);
    assert_eq!(app.fleet.crafts.iter().map(|c| &*c.name).collect::<Vec<_>>(), ["Martin", "wing", "mini"]);
    assert!(is_kept(w, &app));
    // back from a recording: on the tile of the drone that was stopped
    let wing = app.fleet.crafts[1].clone();
    app.grant(Wish::HomeAt(wing));
    assert_eq!((app.focus.line, app.focus.at), (Line::Craft, 0));
    let page = web::ask(w, &mut app, &format!("sure\npage\n{}\n0", Place::Home as i32));
    assert!(page.contains("wing") && !page.contains("Martin") && !page.contains("fpvOS"), "{page}");
    // a load with it, on the same file
    let file = load(&w.0.join("data/home/aircraft"));
    let mut app = w.calm(Air::Nothing);
    app.fleet = file;
    assert_eq!(in_focus(&mut app, 0), "Martin");
}

/// Auto-start is on, and the last receiver is not there
fn after_power_on(w: &World) {
    let mut app = without_fpvos(w);
    let text = fs::read_to_string(w.0.join("data/home/aircraft")).unwrap();
    app.next.screen = i64::MAX; // without a window here
    app.begin_by_itself(Start::Usual);
    later(&mut app, 10_000);
    assert_eq!((app.notice.as_str(), w.want()), ("", String::new()));
    assert_eq!(fs::read_to_string(w.0.join("data/home/aircraft")).unwrap(), text);
}

/// Its radio says that it is on: the joystick goes to its tile
fn the_one_on(w: &World) {
    let mut app = calls::ready_with(w, LIST);
    app.parts.list.retain(|p| p.id != "fpvos");
    in_focus(&mut app, 0);
    calls::calls(w, &mut app, 1);
    assert_eq!((calls::offered(&mut app), app.focus.line, app.focus.at), (vec![2], Line::Craft, 1));
    // the same radio, for one that is not shown
    let mut app = calls::ready_with(w, &LIST.replace("radio=77686f6f700000000000\n", "").replace("b2\n", "b2\nradio=77686f6f700000000000\n"));
    app.parts.list.retain(|p| p.id != "fpvos");
    in_focus(&mut app, 1);
    calls::calls(w, &mut app, 1);
    assert!(calls::offered(&mut app).is_empty() && app.focus.at == 1);
    assert!(!app.with_home(|h| h.calls.nameless), "its name is known");
    // both have that name: the one that is shown is meant
    let mut app = calls::ready_with(w, &LIST.replace("b2\n", "b2\nradio=77686f6f700000000000\n"));
    app.parts.list.retain(|p| p.id != "fpvos");
    in_focus(&mut app, 0);
    calls::calls(w, &mut app, 1);
    assert_eq!((calls::offered(&mut app), app.focus.at), (vec![2], 1));
    w.away("data/home/radios");
}

/// One that runs is shown until it ends, also without its receiver: for its radio, too
fn the_one_that_runs(w: &World) {
    let mut app = without_fpvos(w);
    let crafts = app.fleet.crafts.clone();
    let seen = |app: &mut App| (app.with_home(|h| h.drones()), (0..crafts.len()).filter(|i| app.is_shown(&crafts[*i])).collect::<Vec<_>>());
    assert_eq!(seen(&mut app), (vec![1, 2, 3], vec![1, 2, 3]));
    (app.receive.running, app.receive.doing) = (crafts[0].clone(), Doing::Running);
    assert_eq!(seen(&mut app), (vec![0, 1, 2, 3], vec![0, 1, 2, 3]));
    app.receive.doing = Doing::Idle;
    assert_eq!(seen(&mut app), (vec![1, 2, 3], vec![1, 2, 3]));
}
