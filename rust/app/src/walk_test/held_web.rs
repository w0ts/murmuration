//! The air unit's power and bandwidth in a browser. fpvOS's session has them, and gets what is chosen: from whom, and over what was seen.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::sync::{Arc, Mutex};

use home_pages::region::{self, Zone, CHOSEN};
use home_pages::settings;

use super::web::{ask, row};
use super::*;

const ROWS: [(&str, &str); 2] = [("VTX power", "air_power"), ("Max bandwidth", "max_bandwidth")];

/// A made-up session: what it holds, and what it was asked for besides that
#[derive(Default)]
struct Says {
    unit: String,
    mw: u32,
    mhz: u32,
    asked: Vec<String>,
}

fn session(w: &World) -> Arc<Mutex<Says>> {
    w.away("run/fpvos/link.sock");
    let door = UnixListener::bind(w.0.join("run/fpvos/link.sock")).unwrap();
    let says = Arc::new(Mutex::new(Says { unit: "0a1b2c3d".into(), mw: 101, mhz: 20, asked: vec![] }));
    let held = Arc::clone(&says);
    std::thread::spawn(move || {
        for mut line in door.incoming().map_while(Result::ok) {
            let mut text = String::new();
            // one that gave up
            if BufReader::new(&line).read_line(&mut text).is_err() {
                continue;
            }
            let mut s = held.lock().unwrap();
            let words: Vec<&str> = text.trim_end().split(' ').collect();
            let answer = match words[..] {
                ["1", "get"] => format!("1 state linked {} {} saved {} saved\n", s.unit, s.mw, s.mhz),
                ["1", "power", _, _, _, _, to] => {
                    s.mw = to.parse().unwrap();
                    "1 taken\n".into()
                }
                ["1", "width", _, _, _, to] => {
                    s.mhz = to.parse().unwrap();
                    "1 taken\n".into()
                }
                _ => "1 refused form\n".into(),
            };
            if words[1] != "get" {
                let rest = [&words[1..2], &words[4..]].concat();
                s.asked.push(rest.join(" "));
            }
            // who gave up does not hear it
            let _ = line.write_all(answer.as_bytes());
        }
    });
    says
}

/// Home asks each second, in its rounds; the session's thread needs a moment
fn hears(app: &mut App) {
    for _ in 0..40 {
        later(app, STEP_MS);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

fn value(app: &App, key: &str) -> String {
    app.parts.find("fpvos").unwrap().field(key).unwrap().value.clone()
}

fn page(w: &World, app: &mut App, may: &str) -> String {
    let part = app.parts.place("fpvos").unwrap();
    ask(w, app, &format!("{may}\npage\n{}\n{part}", Place::Part as i32))
}

/// As the page sends it: with its mark
fn turn(w: &World, app: &mut App, may: &str, page: &str, label: &str) -> String {
    let part = app.parts.place("fpvos").unwrap();
    let mark = page.split("\"mark\":\"").nth(1).and_then(|t| t.split('"').next()).unwrap();
    ask(w, app, &format!("{may}\nright\n{}\n{part}.{mark}\n{}", Place::Part as i32, row(page, label)))
}

/// Over Wi-Fi without the password: none. Who is logged in, and on the cable ("sure" both): always, also while the receiver runs
fn who_may(w: &World, says: &Mutex<Says>) {
    let craft = Craft { source: Source::Fpvos, channel: "CH 15".into(), ..Craft::default() };
    let (mut app, _lock) = w.receives(w.fresh(Air::Nothing), craft, "fpvos", "run/fpvos/view.lock");
    hears(&mut app);
    for (label, key) in ROWS {
        let was = value(&app, key);
        let guest = page(w, &mut app, "beside\nguest");
        let said = turn(w, &mut app, "beside\nguest", &guest, label);
        hears(&mut app);
        assert!(said.contains("\"said\":\"Receiver on\""), "{said}");
        assert_eq!((value(&app, key), says.lock().unwrap().asked.len()), (was.clone(), 0), "{label}");
    }
    for (label, key) in ROWS {
        let was = value(&app, key);
        let known = page(w, &mut app, "beside sure");
        turn(w, &mut app, "beside sure", &known, label);
        assert_ne!(value(&app, key), was, "{label}: at once");
        hears(&mut app);
        assert_ne!(value(&app, key), was, "{label}");
    }
    let asked = std::mem::take(&mut says.lock().unwrap().asked);
    assert_eq!(asked, ["power 0a1b2c3d 101 201", "width 20 40"]);
    assert!(app.place == Place::Live && app.is_running(), "the picture stays");
}

/// A page of before it was another air unit, or another value: nothing is asked for
fn what_was_seen(w: &World, says: &Mutex<Says>) {
    let mut app = w.calm(Air::Nothing);
    hears(&mut app);
    for change in [|s: &mut Says| s.unit = "0a1b2c3e".into(), |s: &mut Says| s.mw = 25] {
        let old = page(w, &mut app, "sure");
        change(&mut says.lock().unwrap());
        hears(&mut app);
        let said = turn(w, &mut app, "sure", &old, "VTX power");
        hears(&mut app);
        assert!(said.contains("Changed meanwhile") && says.lock().unwrap().asked.is_empty(), "{said}");
    }
}

/// On the goggles too: what a press of the row sets goes to the session, for the unit and over the value that were seen, and not into the page's file
fn on_the_goggles(w: &World, says: &Mutex<Says>) {
    let file = w.0.join("data/tinkerglass/config/fpvos.conf");
    let before = fs::read(&file).ok();
    *says.lock().unwrap() = Says { unit: "0a1b2c3e".into(), mw: 101, mhz: 20, asked: vec![] };
    let mut app = w.calm(Air::Nothing);
    hears(&mut app);
    let part = app.parts.place("fpvos").unwrap();
    let mut press = |key: Key| {
        let wishes = settings::turn(part, app.parts.list[part].field("air_power").unwrap(), key);
        wishes.into_iter().for_each(|wish| app.grant(wish));
        hears(&mut app);
        (value(&app, "air_power"), std::mem::take(&mut says.lock().unwrap().asked))
    };
    assert_eq!(press(Key::Left), ("25 mW".into(), vec!["power 0a1b2c3e 101 25".to_owned()]));
    // one more from the least is not the most
    assert_eq!(press(Key::Left), ("25 mW".into(), vec![]));
    assert_eq!(press(Key::Right), ("Up to 100 mW".into(), vec!["power 0a1b2c3e 25 101".to_owned()]));
    assert_eq!(fs::read(&file).ok(), before);
}

/// The same in a browser: Left at the least asks for nothing
fn ends_in_a_browser(w: &World, says: &Mutex<Says>) {
    *says.lock().unwrap() = Says { unit: "0a1b2c3e".into(), mw: 25, mhz: 20, asked: vec![] };
    let mut app = w.calm(Air::Nothing);
    hears(&mut app);
    let now = page(w, &mut app, "sure");
    let part = app.parts.place("fpvos").unwrap();
    let mark = now.split("\"mark\":\"").nth(1).and_then(|t| t.split('"').next()).unwrap();
    for (label, asks) in [("VTX power", None), ("Max bandwidth", Some("width 20 10"))] {
        ask(w, &mut app, &format!("sure\nleft\n{}\n{part}.{mark}\n{}", Place::Part as i32, row(&now, label)));
        hears(&mut app);
        assert_eq!(std::mem::take(&mut says.lock().unwrap().asked), Vec::from_iter(asks.map(str::to_owned)), "{label}");
    }
}

/// Without a session the rows say so, and nothing of ours is written in its place
fn without_one(w: &World) {
    w.away("run/fpvos/link.sock");
    let file = w.0.join("data/tinkerglass/config/fpvos.conf");
    let before = fs::read(&file).ok();
    let mut app = w.calm(Air::Nothing);
    hears(&mut app);
    let now = page(w, &mut app, "sure");
    for (label, key) in ROWS {
        assert_eq!(value(&app, key), "fpvOS off");
        turn(w, &mut app, "sure", &now, label);
    }
    app.web_rests();
    assert_eq!(fs::read(&file).ok(), before);
}

pub(super) fn all(w: &World) {
    region::choose(&tg::path(CHOSEN), Some(Zone::Usa)).unwrap();
    let says = session(w);
    who_may(w, &says);
    what_was_seen(w, &says);
    on_the_goggles(w, &says);
    ends_in_a_browser(w, &says);
    without_one(w);
    region::choose(&tg::path(CHOSEN), None).unwrap();
    w.away("run/fpvos/view.lock");
}
