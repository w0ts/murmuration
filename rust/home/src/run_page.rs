//! A receiver that starts, that runs, or that did not start, and the question before the radio is taken or given back.

use home_radio::Phase;
use home_ui::{Canvas, Font, Key, HEIGHT, WIDTH};

use crate::channels::Source;
use crate::dji_off;
use crate::home::{Ground, Place};
use crate::kit::{area, center, left, spot, tile, ACCENT, BACK, DIM, LIT, TEXT, WARN};
use crate::link;
use crate::power::ground_title;
use crate::receive::{About, Crash, Receive, Turn};

fn buttons(c: &mut impl Canvas, sel: i32, x: i32, step: i32, w: i32, words: [&str; 2]) {
    for (i, word) in (0..).zip(words) {
        let b = area(x + i * step, 600, w, 76);
        tile(c, b, 20, sel == i);
        center(c, Font::Small, b, word, TEXT);
        spot(c, b, 0, usize::from(i == 1), word);
    }
}

fn starting(c: &mut impl Canvas, r: &Receive, t: &Turn) {
    let stops = t.phase() == Phase::Stopping;
    let wanted = r.wanted.receiver();
    let holder = || t.radio.look(r.link(t), t.a.now).holder().and_then(|rx| Source::from_id(t.radio.source(rx)).map(|s| s.about().name));
    let (what, who) = match (r.crash, stops) {
        (Crash::No, true) if r.link_end.is_off => ("Starting", "DJI radio"),
        (Crash::No, true) if r.is_listening(t) => ("Stopping", "drone search"),
        (Crash::No, true) => ("Stopping", holder().unwrap_or("the last receiver")),
        (Crash::No, false) => ("Starting", wanted),
        _ => ("Restarting", wanted),
    };
    let time = if r.shown_s >= 3 { format!(", {} s", r.shown_s) } else { String::new() };
    center(c, Font::Title, area(0, 360, WIDTH, 80), r.wanted.said(), TEXT);
    center(c, Font::Body, area(0, 455, WIDTH, 60), &format!("{what} {who}{time}"), DIM);
    c.rect(650, 548, 620, 10, 5, LIT);
    c.rect(650, 548, if stops { 207 } else { 413 }, 10, 5, ACCENT);
    let b = area(860, 620, 200, 76);
    tile(c, b, 20, true);
    center(c, Font::Small, b, "Cancel", TEXT);
    spot(c, b, 0, 0, "Cancel");
}

/// The simulator's picture. On the goggles the receiver, or DJI's user interface, has the screen here
pub fn picture(c: &mut impl Canvas) {
    c.rect(0, 0, WIDTH, 600, 0, 0xff6f_98ad);
    c.rect(0, 520, WIDTH, 560, 0, 0xff3f_5f5c);
    c.rect(0, 640, WIDTH, 440, 0, 0xff33_492f);
    for y in (640..HEIGHT).step_by(8) {
        c.rect(940 - (y - 640), y, 60 + (y - 640) * 2, 8, 0, 0xff6a_6a58);
    }
}

fn live(c: &mut impl Canvas, r: &Receive, place: Place) {
    picture(c);
    let (name, sub, dji) = (r.running.said(), r.running.sub(), r.running.source == Source::Dji);
    let mut plate = |x: Option<i32>, y: i32, w: Option<i32>, font: Font, s: &str| {
        let w = w.unwrap_or_else(|| c.text_width(font, s) + 48);
        let b = area(x.unwrap_or(WIDTH - 70 - w), y, w, 64);
        c.rect(b.x, b.y, b.w, b.h, 12, BACK);
        left(c, font, b, 24, s, TEXT);
    };
    plate(Some(70), 56, None, Font::Strong, name);
    plate(None, 56, None, Font::Small, &sub);
    if place == Place::Live {
        let (w, hint) = if dji { (200, "Back: home") } else { (390, "Back: home. Hold: stop") };
        plate(Some(70), 948, Some(w), Font::Small, hint);
    }
}

fn failed(c: &mut impl Canvas, r: &Receive, t: &Turn, sel: i32) {
    let what = match r.crash {
        Crash::Again => "stopped again",
        Crash::Back if r.comes_by_itself() => "has stopped",
        Crash::Back => "restart failed",
        Crash::No => "did not start",
    };
    center(c, Font::Title, area(0, 360, WIDTH, 80), &format!("{} {what}", r.wanted.said()), TEXT);
    let why = if r.comes_by_itself() { "Restarts when no DJI drone is connected".into() } else { r.failed_why(t.radio) };
    center(c, Font::Body, area(0, 455, WIDTH, 60), &why, DIM);
    buttons(c, sel, 650, 320, 300, ["Try again", "Cancel"]);
}

/// Cancel is in focus
fn question(c: &mut impl Canvas, r: &Receive, sel: i32) {
    let (title, line, warning, words) = match r.asking.about {
        About::Stop(_) => ("Arm state unknown".into(), format!("Stop {}?", r.stoppable().said()), "Video stops.", ["Cancel", "Stop"]),
        About::EndLink => dji_off::question(&r.dji.aircraft),
        About::Settings(_) => (link::NO_ANSWER.into(), "Drone off?".into(), "Settings cover DJI video.", ["Cancel", "Drone off"]),
        About::Camera if r.asking.asked.why == Ground::Unknown => {
            (link::NO_ANSWER.into(), "Drone off?".into(), "Front camera covers DJI video.", ["Cancel", "Drone off"])
        }
        About::Camera => {
            let who = if r.dji.aircraft.is_empty() { "DJI drone" } else { &r.dji.aircraft };
            (format!("{who} lost while armed"), link::ASK.into(), "Front camera covers DJI video.", ["Cancel", link::YES])
        }
        _ => (ground_title(r.asking.asked.why, &r.dji.aircraft), link::ASK.into(), "The DJI remote loses control.", ["Cancel", link::YES]),
    };
    center(c, Font::Title, area(0, 330, WIDTH, 80), &title, TEXT);
    center(c, Font::Body, area(0, 425, WIDTH, 60), &line, TEXT);
    center(c, Font::Body, area(0, 485, WIDTH, 60), warning, WARN);
    buttons(c, sel, 630, 340, 320, words);
}

pub fn draw(c: &mut impl Canvas, r: &Receive, t: &Turn, sel: i32) {
    match t.a.place {
        Place::Ground => question(c, r, sel),
        Place::Starting => starting(c, r, t),
        Place::Live | Place::Bar | Place::Hold => live(c, r, t.a.place),
        _ => failed(c, r, t, sel),
    }
}

/// Not the picture's: those are the bar's
pub fn key(r: &mut Receive, t: &mut Turn, sel: &mut i32, key: Key) {
    match (t.a.place, key) {
        (Place::Ground, Key::Back) => r.answer(t, false),
        (Place::Ground, Key::Ok) => r.answer(t, *sel == 1),
        (Place::Starting, Key::Ok | Key::Back) => r.cancel(t),
        (Place::Starting, _) => {}
        (_, Key::Left) => *sel = 0,
        (_, Key::Right) => *sel = 1,
        (Place::Failed, Key::Ok) if *sel == 0 => r.start(t, r.wanted.clone()),
        (Place::Failed, Key::Ok | Key::Back) => {
            r.give_up();
            t.go(Place::Home, 0);
        }
        _ => {}
    }
}
