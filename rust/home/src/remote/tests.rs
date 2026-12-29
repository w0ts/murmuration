use super::*;

fn said(n: u64, held: Option<Key>) -> Said {
    Said { who: 7, n, held, point: None }
}

fn after(all: &[(u64, Option<Key>)]) -> Remote {
    let mut r = Remote::default();
    all.iter().for_each(|(n, held)| r.hear(said(*n, *held), 1000));
    r
}

#[test]
fn the_words() {
    let read = |text: &str| {
        let mut lines = text.split('\n');
        parse(|| lines.next())
    };
    assert_eq!(read("7\n1\nok"), Some(said(1, Some(Key::Ok))));
    assert_eq!(read("7\n2\n"), Some(said(2, None)));
    let point = Some(Point { x: 1919, y: 0, page: 88 });
    assert_eq!(read("7\n1\nok@1919,0,88").map(|s| (s.held, s.point)), Some((Some(Key::Ok), point)));
    for bad in ["ok@", "ok@1,2", "ok@1,2,3,4", "ok@1920,2,3", "ok@1,1080,3", "ok@-1,2,3", "ok@1,x,3", "up@1,2", "left@1,2,3", "back@1,2,3", "@1,2,3"] {
        assert_eq!(read(&format!("7\n1\n{bad}")), None, "{bad}");
    }
    for (name, key) in [("up", Key::Up), ("down", Key::Down)] {
        let (said, place) = (read(&format!("7\n1\n{name}@1919,0,88")).unwrap(), point.unwrap());
        assert_eq!((said.scroll(), said.held), (Some((key, place)), Some(key)));
        assert_eq!(read(&format!("7\n1\n{name}")).unwrap().scroll(), None);
    }
    assert_eq!(read("7\n1\nok@1919,0,88").unwrap().scroll(), None);
    for bad in ["", "7", "7\n1", "7\n1\nexit", "x\n1\nok", "7\n-1\nok"] {
        assert_eq!(read(bad), None, "{bad:?}");
    }
}

#[test]
fn a_press_and_its_end_each_get_a_round() {
    let mut r = after(&[(1, Some(Key::Ok)), (2, None), (3, Some(Key::Up))]);
    assert_eq!((r.step(1000), r.down()), (Step::Press(Key::Ok), Some(Key::Ok)));
    assert_eq!((r.step(1001), r.down()), (Step::Nothing, None));
    assert_eq!((r.step(1002), r.down()), (Step::Press(Key::Up), Some(Key::Up)));
    assert_eq!((r.step(1003), r.down()), (Step::Nothing, Some(Key::Up)));
}

#[test]
fn an_old_word_does_not_count() {
    let mut r = after(&[(5, Some(Key::Ok)), (6, None), (5, Some(Key::Ok)), (6, Some(Key::Ok))]);
    assert_eq!((r.step(1000), r.step(1001), r.step(1002)), (Step::Press(Key::Ok), Step::Nothing, Step::Nothing));
    assert_eq!(r.down(), None);
}

#[test]
fn it_lets_go_when_the_page_is_gone() {
    let mut r = after(&[(1, Some(Key::Down))]);
    assert_eq!(r.step(1000), Step::Press(Key::Down));
    r.hear(said(2, Some(Key::Down)), 1600);
    assert_eq!((r.step(1600 + LET_GO_MS), r.down()), (Step::Nothing, Some(Key::Down)));
    assert_eq!((r.step(1601 + LET_GO_MS), r.down()), (Step::Lost, None));
    // nor does it come after Home stood still
    let mut late = after(&[(1, Some(Key::Ok))]);
    assert_eq!((late.step(3000), late.down()), (Step::Lost, None));
    let mut tap = after(&[(1, Some(Key::Ok)), (2, None)]);
    assert_eq!((tap.step(3000), tap.step(3001)), (Step::Nothing, Step::Nothing));
}

#[test]
fn another_page_lets_go_of_it() {
    let mut r = after(&[(9, Some(Key::Down))]);
    r.step(1000);
    r.hear(Said { who: 8, n: 1, held: None, point: None }, 1010);
    assert_eq!((r.step(1011), r.down()), (Step::Nothing, None));
}

#[test]
fn back_held_is_exit_once() {
    let mut r = after(&[(1, Some(Key::Back))]);
    assert_eq!(r.step(1000), Step::Press(Key::Back));
    r.hear(said(2, Some(Key::Back)), 1000 + EXIT_MS);
    assert_eq!((r.step(999 + EXIT_MS), r.step(1000 + EXIT_MS), r.step(1001 + EXIT_MS)), (Step::Nothing, Step::Press(Key::Exit), Step::Nothing));
}

#[test]
fn whose_press_it_is() {
    let mut r = after(&[(1, Some(Key::Ok)), (2, None)]);
    assert!(!r.acts(1000));
    r.step(1000);
    assert!(r.acts(9000), "it is still down");
    r.step(1100);
    assert!(r.acts(1100 + AFTER_MS) && !r.acts(1101 + AFTER_MS));
    r.step(1200);
    r.yields();
    assert!(!r.acts(1200), "a real button was pressed");
}

/// The page goes on saying it: that is no new press, until it was let go there
#[test]
fn what_was_dropped_stays_dropped() {
    for drop in [Remote::yields, Remote::let_go, |r: &mut Remote| assert_eq!(r.step(1000 + 701), Step::Lost)] {
        let mut r = after(&[(1, Some(Key::Ok))]);
        assert_eq!(r.step(1000), Step::Press(Key::Ok));
        drop(&mut r);
        for n in 2..5 {
            r.hear(said(n, Some(Key::Ok)), 1800);
            assert_eq!((r.step(1800), r.down()), (Step::Nothing, None));
        }
        r.hear(said(5, None), 1800);
        r.hear(said(6, Some(Key::Ok)), 1800);
        assert!((0..3).any(|_| r.step(1800) == Step::Press(Key::Ok)), "let go and pressed again");
    }
    // another button is a new press, and so is anything of another page
    let mut r = after(&[(1, Some(Key::Ok))]);
    r.yields();
    r.hear(said(2, Some(Key::Down)), 1000);
    assert_eq!(r.step(1000), Step::Press(Key::Down));
    let mut r = after(&[(1, Some(Key::Ok))]);
    r.yields();
    r.hear(Said { who: 99, n: 1, held: Some(Key::Ok), point: None }, 1000);
    assert_eq!(r.step(1000), Step::Press(Key::Ok));
}

/// It is done at once or not at all, and nothing is held afterwards
#[test]
fn scrolling_is_never_kept() {
    let row = |n| Said { point: Some(Point { x: 1, y: 1, page: 5 }), ..said(n, Some(Key::Down)) };
    let mut r = after(&[(1, None)]);
    assert!(r.scrolls(row(2), 1000) && !r.scrolls(row(2), 1000), "the same word again");
    assert!(!r.acts(1000), "nothing has moved yet");
    r.scrolled(1000);
    assert!(r.acts(1000), "it is the page's");
    assert_eq!((r.step(1000), r.down(), r.step(5000)), (Step::Nothing, None, Step::Nothing));
    // a button is held, or still to come
    let mut r = after(&[(1, Some(Key::Ok))]);
    assert!(!r.scrolls(row(2), 1000));
    let mut r = after(&[(1, Some(Key::Ok))]);
    r.step(1000);
    assert!(!r.scrolls(row(2), 1000));
    r.step(1001);
    assert!(r.down().is_none() && r.scrolls(row(3), 1001));
}

/// Every page: a question that ends something is only left
#[test]
fn no_question_is_answered() {
    for place in [
        Place::ClipDelete,
        Place::Delete,
        Place::Sure,
        Place::Power,
        Place::PlayAsk,
        Place::Stop,
        Place::Ground,
        Place::DjiAsk,
        Place::VtxAsk,
        Place::Dji,
        Place::DjiPair,
    ] {
        for key in [Key::Ok, Key::Left, Key::Right, Key::Up, Key::Down] {
            assert!(!fits(place, key, false), "{place:?} {key:?}");
        }
        assert!(fits(place, Key::Back, false));
    }
    assert!(fits(Place::Home, Key::Ok, false) && fits(Place::Name, Key::Ok, false));
    assert!(!fits(Place::Name, Key::Ok, true) && !fits(Place::Name, Key::Up, true) && fits(Place::Name, Key::Back, true));
}
