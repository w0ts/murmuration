//! "Ignore" to a DJI drone: what ends its link, and what never does (dji_off.rs)

use super::*;

/// The question "DJI drone connected" is there. `more`: about the link, besides `linked=1`
fn asked(name: &str, may: bool, more: &str) -> World {
    let mut w = World::new(name);
    w.fleet = fleet::parse("craft=analog|R5|quad\n");
    w.r.link_end.may = may;
    w.dji(&format!("boot=b1\npid=1\nlinked=1\nlosses=0\naircraft=Mini 4 Pro\n{more}"));
    w.d.put("run/radio/seen.dji", D1, 1);
    w.wait(200);
    assert!(w.s.is_open(), "{more}");
    w.wait(900);
    w
}

fn ignore(w: &mut World) -> Vec<Wish> {
    w.turn(|r, s, t, _| {
        s.key(r, t, Busy::default(), Key::Right);
        s.key(r, t, Busy::default(), Key::Ok);
        t.wishes.clone()
    })
}

fn answer(w: &mut World, yes: bool) -> bool {
    w.turn(|r, _, t, _| {
        r.answer(t, yes);
        t.wishes.iter().any(|wish| matches!(wish, Wish::EndLink(_)))
    })
}

const ON: &str = "armed=-1\nlost=0\n";

#[test]
fn off_as_delivered_it_only_hides() {
    let mut w = asked("end-off", false, ON);
    ignore(&mut w);
    assert_eq!((w.place, &*w.said, w.wants()), (Place::Home, "Connected in background", "  ".into()));
}

#[test]
fn never_with_an_armed_drone() {
    for backpack in [false, true] {
        let mut w = asked("end-armed", true, ON);
        if backpack {
            w.d.put("run/radio/flying", "1\n", 1);
        } else {
            w.dji("boot=b1\npid=1\nlinked=1\nlosses=0\narmed=1\nlost=0\n");
        }
        let wishes = ignore(&mut w);
        assert!(w.place == Place::Home && !wishes.iter().any(|x| matches!(x, Wish::EndLink(_))), "{backpack}");
        assert_eq!(&*w.said, "Drone armed: link stays");
    }
}

#[test]
fn not_known_asks_and_cancel_keeps_it() {
    let mut w = asked("end-ask", true, ON);
    ignore(&mut w);
    assert_eq!((w.place, w.sel), (Place::Ground, 0), "Keep link is in focus");
    assert!(!answer(&mut w, false));
    assert_eq!((w.place, &*w.said), (Place::Home, "Connected in background"));
}

#[test]
fn yes_ends_it_and_answers_for_that_loss_alone() {
    let mut w = asked("end-yes", true, ON);
    ignore(&mut w);
    assert!(answer(&mut w, true));
    w.r.link_end.is_off = true;
    w.r.listened = Some(w.now);
    w.dji("boot=b1\npid=1\nlinked=-1\narmed=-1\nlost=1\nlosses=1\n");
    w.wait(300);
    assert_eq!(w.answered().as_deref(), Some("boot=b1\nlost=1\n"));
    assert_eq!(w.turn(|r, _, t, _| r.ground(t)), Ground::Free, "a receiver may start without another question");
    w.dji("boot=b1\npid=1\nlinked=0\narmed=-1\nlost=2\nlosses=2\n");
    w.wait(300);
    assert_eq!(w.turn(|r, _, t, _| r.ground(t)), Ground::Lost, "the next one is another drone's");
}

#[test]
fn what_happens_while_the_question_stands() {
    for (now, said) in [
        ("linked=1\narmed=1\nlost=0\nlosses=0\n", "Drone armed: link stays"),
        ("linked=0\narmed=-1\nlost=1\nlosses=1\n", "DJI drone connection lost"),
        ("linked=-1\narmed=-1\nlost=0\nlosses=0\n", "DJI drone status unknown"),
    ] {
        let mut w = asked("end-meanwhile", true, ON);
        ignore(&mut w);
        w.dji(&format!("boot=b1\npid=1\n{now}"));
        assert!(!answer(&mut w, true), "{now}");
        assert_eq!(&*w.said, said);
        assert_eq!(w.answered(), None);
    }
    // gone and there again: another connection, so it is asked again
    let mut w = asked("end-again", true, ON);
    ignore(&mut w);
    w.dji("boot=b1\npid=1\nlinked=1\narmed=-1\nlost=0\nlosses=1\n");
    assert!(!answer(&mut w, true));
    assert_eq!((w.place, w.sel), (Place::Ground, 0));
}

#[test]
fn a_cut_that_failed_answers_for_nothing() {
    let mut w = asked("end-failed", true, ON);
    ignore(&mut w);
    assert!(answer(&mut w, true));
    w.r.link_end_failed();
    w.dji(&lost(1));
    w.wait(300);
    assert_eq!((w.answered(), w.turn(|r, _, t, _| r.ground(t))), (None, Ground::Lost));
}
