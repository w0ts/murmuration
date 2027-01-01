use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};

use super::super::power::{POWER, WIDTH};
use super::*;
use crate::testing::Folder;

/// fpvOS's session: it says what it is told to
struct Session(UnixListener);

impl Session {
    fn new(d: &Folder) -> Self {
        fs::create_dir_all(d.path("run/fpvos")).unwrap();
        let _ = fs::remove_file(d.path(SOCKET));
        Self(UnixListener::bind(d.path(SOCKET)).unwrap())
    }

    fn asked(&self) -> (String, UnixStream) {
        let (line, _) = self.0.accept().unwrap();
        let mut text = String::new();
        BufReader::new(line.try_clone().unwrap()).read_line(&mut text).unwrap();
        (text, line)
    }

    fn says(&self, h: &mut Held, now: i64, answer: &str) -> String {
        let (asked, mut line) = self.asked();
        line.write_all(answer.as_bytes()).unwrap();
        h.step(now);
        asked
    }
}

fn value(h: &Held, key: &str) -> (String, &'static str) {
    let what = power::what(key).unwrap();
    (h.shown().field(what).value, h.shown().news(what))
}

fn choose(h: &mut Held, key: &str, text: &str, now: i64) -> bool {
    let choice = h.shown().choice(power::what(key).unwrap(), text);
    choice.map(|c| h.choose(c, now)).is_some()
}

/// The line without who asks: the kind, the number, and the rest
fn words(line: &str) -> String {
    let mut w: Vec<&str> = line.trim_end().split(' ').collect();
    assert!(w.len() > 3 && w[2].len() == 8, "{line}");
    w.remove(2);
    w.join(" ")
}

const LINKED: &str = "1 state linked 0a1b2c3d 201 saved 20 never\n";

#[test]
fn only_what_the_session_writes_is_a_state() {
    let all = state(LINKED.trim_end()).unwrap();
    assert_eq!((all.unit, &*all.address, all.mw, all.mw_kept, all.mhz, all.mhz_kept), (Unit::Linked, "0a1b2c3d", 201, Kept::Saved, 20, Kept::Never));
    let none = state("1 state none - 0 - 40 notsaved").unwrap();
    assert_eq!((none.unit, none.mhz, none.mhz_kept), (Unit::None, 40, Kept::NotSaved));
    for bad in [
        "",
        "2 state linked 0a1b2c3d 201 saved 20 never",
        "1 state linked 0a1b2c3d 201 saved 20",
        "1 state linked 0a1b2c3d 201 saved 20 never x",
        "1 state linked 0A1b2c3d 201 saved 20 never",
        "1 state linked 0a1b2c3 201 saved 20 never",
        "1 state linked 0a1b2c3d 26 saved 20 never",
        "1 state linked 0a1b2c3d 0201 saved 20 never",
        "1 state linked 0a1b2c3d 201 kept 20 never",
        "1 state linked 0a1b2c3d 201 saved 21 never",
        "1 state none 0a1b2c3d 201 saved 20 never",
        "1 state near 0a1b2c3d 201 saved 20 never",
    ] {
        assert_eq!(state(bad), None, "{bad}");
    }
}

#[test]
fn without_a_session_nothing_can_be_chosen() {
    let d = Folder::new("held-off");
    let mut h = Held::new(&d.path(""));
    h.step(0);
    assert_eq!((value(&h, POWER).0, value(&h, WIDTH).0), ("fpvOS off".into(), "fpvOS off".into()));
    assert!(!choose(&mut h, POWER, "25 mW", 1) && !choose(&mut h, WIDTH, "10 MHz", 1));
    // no unit yet: only the bandwidth
    let s = Session::new(&d);
    h.step(1000);
    assert_eq!(s.says(&mut h, 1001, "1 state none - 0 - 20 never\n"), "1 get\n");
    assert_eq!((value(&h, POWER).0, value(&h, WIDTH).0), ("No VTX linked".into(), "20 MHz".into()));
    assert!(!choose(&mut h, POWER, "25 mW", 1002) && choose(&mut h, WIDTH, "40 MHz", 1002));
    assert_eq!(words(&s.says(&mut h, 1003, "1 taken\n")), "1 width 1 20 40");
    // it ends
    drop(s);
    fs::remove_file(d.path(SOCKET)).unwrap();
    h.step(3000);
    assert_eq!(value(&h, WIDTH).0, "fpvOS off");
}

/// What was seen goes with it, and it is there at once: until the session says no
#[test]
fn a_choice_and_its_answers() {
    let d = Folder::new("held-choice");
    let (s, mut h) = (Session::new(&d), Held::new(&d.path("")));
    h.step(0);
    s.says(&mut h, 1, LINKED);
    assert_eq!(value(&h, POWER), ("Up to 200 mW".into(), ""));
    assert!(choose(&mut h, POWER, "Up to 500 mW", 2));
    assert_eq!(value(&h, POWER), ("Up to 500 mW".into(), "Saving"));
    assert_eq!(words(&s.says(&mut h, 3, "1 taken\n")), "1 power 1 0a1b2c3d 201 501");
    assert_eq!(value(&h, POWER), ("Up to 500 mW".into(), "Saving"));
    h.step(203);
    s.says(&mut h, 204, "1 state linked 0a1b2c3d 501 notsaved 20 never\n");
    assert_eq!(value(&h, POWER), ("Up to 500 mW".into(), "Not saved"));
    for (answer, why) in [
        ("1 refused changed\n", "Not accepted by fpvOS"),
        ("1 refused old\n", "Not accepted by fpvOS"),
        ("1 refused other\n", "Changed meanwhile"),
        ("1 refused none\n", "No VTX linked"),
        ("1 saved\n", "Not accepted by fpvOS"),
        ("rubbish", "Not accepted by fpvOS"),
    ] {
        let now = h.look_at;
        assert!(choose(&mut h, POWER, "25 mW", now));
        assert_eq!(value(&h, POWER).0, "25 mW");
        s.says(&mut h, now + 1, answer);
        h.step(now + ANSWER_MS);
        assert_eq!(value(&h, POWER), ("Up to 500 mW".into(), why), "{answer}");
        // and what counts is asked for at once
        h.step(now + ANSWER_MS);
        assert_eq!(s.says(&mut h, now + ANSWER_MS + 1, "1 state linked 0a1b2c3d 501 saved 20 never\n"), "1 get\n");
        assert_eq!(value(&h, POWER).1, why);
        h.step(now + ANSWER_MS + SAID_MS);
        assert_eq!(value(&h, POWER).1, "");
        s.says(&mut h, now + ANSWER_MS + SAID_MS, "1 state linked 0a1b2c3d 501 saved 20 never\n");
    }
}

/// Without an answer it is closed first: then the session drops a higher one
#[test]
fn no_answer_in_time() {
    let d = Folder::new("held-silent");
    let (s, mut h) = (Session::new(&d), Held::new(&d.path("")));
    h.step(0);
    s.says(&mut h, 1, LINKED);
    choose(&mut h, POWER, "Up to 500 mW", 10);
    let (_, mut line) = s.asked();
    line.set_nonblocking(true).unwrap();
    h.step(10 + ANSWER_MS - 1);
    assert_eq!(line.read(&mut [0; 9]).unwrap_err().kind(), ErrorKind::WouldBlock, "still open");
    h.step(10 + ANSWER_MS);
    assert_eq!(line.read(&mut [0; 9]).unwrap(), 0, "closed");
    assert_eq!(value(&h, POWER), ("Up to 200 mW".into(), "Not accepted by fpvOS"));
    // one silent look is no news, two are
    let mut now = 2000;
    for said in ["Up to 200 mW", "No answer"] {
        h.step(now);
        let line = s.asked();
        h.step(now + ANSWER_MS);
        drop(line);
        assert_eq!(value(&h, POWER).0, said);
        now += 3000;
    }
    assert!(!choose(&mut h, POWER, "25 mW", now));
}

/// Pressed faster than it answers: the last one of each kind, over what counts then
#[test]
fn two_presses_at_once() {
    let d = Folder::new("held-fast");
    let (s, mut h) = (Session::new(&d), Held::new(&d.path("")));
    h.step(0);
    s.says(&mut h, 1, LINKED);
    choose(&mut h, POWER, "Up to 500 mW", 2);
    choose(&mut h, WIDTH, "40 MHz", 2);
    choose(&mut h, POWER, "25 mW", 2);
    choose(&mut h, POWER, "Up to 100 mW", 2);
    assert_eq!((value(&h, POWER).0, value(&h, WIDTH).0), ("Up to 100 mW".into(), "40 MHz".into()));
    let mut all = vec![];
    for now in 3..6 {
        all.push(words(&s.says(&mut h, now, "1 taken\n")));
        h.step(now);
    }
    assert_eq!(all, ["1 power 1 0a1b2c3d 201 501", "1 width 2 20 40", "1 power 3 0a1b2c3d 501 101"]);
    assert_eq!((value(&h, POWER).0, value(&h, WIDTH).0), ("Up to 100 mW".into(), "40 MHz".into()));
    // the first is refused: what was chosen over it is not asked for, and the other kind is
    choose(&mut h, POWER, "Up to 500 mW", 10);
    choose(&mut h, POWER, "Up to 200 mW", 10);
    choose(&mut h, WIDTH, "10 MHz", 10);
    s.says(&mut h, 11, "1 refused changed\n");
    h.step(11);
    assert_eq!(words(&s.says(&mut h, 12, "1 taken\n")), "1 width 5 40 10");
    assert_eq!((value(&h, POWER), value(&h, WIDTH).0), (("Up to 100 mW".into(), "Not accepted by fpvOS"), "10 MHz".into()));
}
