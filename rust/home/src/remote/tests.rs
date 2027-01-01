use super::*;

fn said(n: u64, held: Option<Key>) -> Said {
    Said { who: 7, n, held, point: None, page: None, at: None, known: false }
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
        parse(|| lines.next()).and_then(|all| all.last().copied())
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
    assert_eq!(read("7\n1,-5\nok"), Some(Said { at: Some(-5), ..said(1, Some(Key::Ok)) }));
    for bad in ["", "7", "7\n1", "7\n1\nexit", "x\n1\nok", "7\n-1\nok", "7\n1,\nok", "7\n1,x\nok", "7\n1,2,3\nok"] {
        assert_eq!(read(bad), None, "{bad:?}");
    }
}

/// The page does not wait for an answer: the words before that none came to are in the next one, too
#[test]
fn a_word_that_was_overtaken_is_said_again() {
    let read = |text: &str| {
        let mut lines = text.split('\n');
        parse(|| lines.next())
    };
    let all = read("7\n3\nup\n1 ok\n2 ").unwrap();
    assert_eq!(all, [said(1, Some(Key::Ok)), said(2, None), said(3, Some(Key::Up))]);
    // the newest came first, and the others after it
    let mut r = Remote::default();
    all.iter().for_each(|s| r.hear(*s, 1000));
    r.hear(said(1, Some(Key::Ok)), 1000);
    read("7\n2\n\n1 ok").unwrap().iter().for_each(|s| r.hear(*s, 1000));
    let steps: Vec<_> = (0..5).map(|i| r.step(1000 + i)).collect();
    assert_eq!(steps, [Step::Press(Key::Ok), Step::Nothing, Step::Press(Key::Up), Step::Nothing, Step::Nothing]);
    let point = read("7\n2\n\n1 ok@5,6,7").unwrap();
    assert_eq!(point[0].point, Some(Point { x: 5, y: 6, page: 7 }));
    let most = |n: u64| format!("7\n99\nok{}", (1..=n).map(|i| format!("\n{i} up")).collect::<String>());
    assert_eq!(read(&most(8)).map(|all| all.len()), Some(9));
    for bad in ["7\n3\nup\n3 ok", "7\n3\nup\n4 ok", "7\n3\nup\nok", "7\n3\nup\n1 exit", "7\n3\nup\n", "7\n3\nup\n1 up@1,2,3", &most(9)] {
        assert_eq!(read(bad), None, "{bad:?}");
    }
}

/// As many as one word can bring, each beside the next without letting go between them
#[test]
fn no_press_of_a_full_word_is_lost() {
    let keys = [Key::Down, Key::Up];
    let all: Vec<_> = (1..=9).map(|n| (n, Some(keys[n as usize % 2]))).collect();
    let mut r = after(&all);
    let pressed = (0..40).filter(|i| matches!(r.step(1000 + i), Step::Press(_))).count();
    assert_eq!(pressed, 9);
}

/// Another request with the same word may come when the reason has gone
#[test]
fn what_was_refused_is_not_pressed_later() {
    let mut r = Remote::default();
    r.refuse(&[said(1, Some(Key::Ok)), said(2, None)]);
    r.hear(said(1, Some(Key::Ok)), 1000);
    r.hear(said(2, None), 1000);
    assert_eq!((r.step(1000), r.step(1001)), (Step::Nothing, Step::Nothing));
    // it is still held
    r.refuse(&[said(3, Some(Key::Ok))]);
    r.hear(said(4, Some(Key::Ok)), 1000);
    assert_eq!(r.step(1002), Step::Nothing);
    r.hear(said(5, None), 1000);
    r.hear(said(6, Some(Key::Ok)), 1000);
    assert_eq!(r.step(1003), Step::Press(Key::Ok));
}

/// The word of a click that is held is said again: its page may have changed since, as it was meant
#[test]
fn only_a_new_click_can_miss_its_page() {
    // a click, a button and a wordless one are each asked about
    let on = |page| move |s: &Said| s.point.map(|p| p.page).or(s.page) == Some(page);
    let click = |n, page| Said { point: Some(Point { x: 1, y: 1, page }), ..said(n, Some(Key::Ok)) };
    let mut r = Remote::default();
    assert!(!r.misses(&[click(1, 5)], on(5)) && r.misses(&[click(1, 5)], on(6)));
    r.hear(click(1, 5), 1000);
    assert!(!r.misses(&[click(1, 5), click(2, 5)], on(6)));
    assert!(r.misses(&[click(2, 5), said(3, None), click(4, 5)], on(6)), "let go and clicked again");
    let press = |n, page| Said { page, ..said(n, Some(Key::Right)) };
    let r = Remote::default();
    assert!(!r.misses(&[press(1, Some(5))], on(5)) && r.misses(&[press(1, Some(5))], on(6)) && r.misses(&[press(1, None)], on(5)));
    // the older one of two, too; and to let go is for any page
    assert!(r.misses(&[press(1, Some(5)), said(2, None), press(3, Some(6))], on(6)) && !r.misses(&[said(1, None)], on(6)));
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
fn who_has_let_go() {
    let mut r = after(&[(1, Some(Key::Back)), (2, None)]);
    r.step(1000);
    assert!(!r.was_let_go());
    r.step(1001);
    assert!(r.was_let_go(), "the page");
    let mut r = after(&[(1, Some(Key::Back))]);
    r.step(1000);
    r.step(1001 + 2 * LET_GO_MS);
    assert!(r.down().is_none() && !r.was_let_go(), "nobody: the page is gone");
    let mut r = after(&[(1, Some(Key::Back))]);
    r.step(1000);
    r.let_go();
    assert!(!r.was_let_go(), "a real button");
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

/// It was on its way for long: Home itself has it only now
#[test]
fn a_press_that_comes_late_is_none() {
    let at = |at, held| Said { at: Some(at), ..said(1, held) };
    for (when, is_done) in [(i64::MIN, false), (-1, false), (3999, false), (4000, true), (5000, true), (9999, true), (i64::MAX, true)] {
        let mut r = Remote::default();
        r.hear(at(when, Some(Key::Ok)), 5000);
        assert_eq!(r.step(5000) == Step::Press(Key::Ok), is_done, "{when}");
        let row = Said { point: Some(Point { x: 1, y: 1, page: 5 }), ..at(when, Some(Key::Down)) };
        assert_eq!(Remote::default().scrolls(row, 5000), is_done, "{when}");
    }
    // nor is it one that is still to come: the wearer's own would never be newer
    assert_eq!([i64::MIN, 4000, i64::MAX].map(|when| at(when, None).when(5000)), [0, 4000, 5000]);
}

/// Home stood still between: what was pressed after the one that is dropped was meant for where that one leads
#[test]
fn nothing_is_pressed_after_one_that_is_dropped() {
    let mut r = Remote::default();
    for (n, at, held) in [(1, 1000, Some(Key::Down)), (2, 1050, None), (3, 1900, Some(Key::Ok)), (4, 1950, None)] {
        r.hear(Said { at: Some(at), ..said(n, held) }, 1950);
    }
    let steps: Vec<_> = (0..5).map(|i| r.step(2100 + i)).collect();
    assert_eq!(steps, [Step::Nothing; 5]);
    r.hear(said(5, Some(Key::Ok)), 2200);
    assert_eq!(r.step(2200), Step::Press(Key::Ok));
}

/// What was refused last is what the page holds: a release ends it
#[test]
fn a_refused_release_is_one() {
    let mut r = after(&[(1, Some(Key::Down))]);
    r.let_go();
    r.refuse(&[said(2, None)]);
    r.hear(said(3, Some(Key::Down)), 1000);
    assert_eq!(r.step(1000), Step::Press(Key::Down));
}

#[test]
fn another_page_lets_go_of_it() {
    let mut r = after(&[(9, Some(Key::Down))]);
    r.step(1000);
    r.hear(Said { who: 8, n: 1, held: None, point: None, page: None, at: None, known: false }, 1010);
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
    r.hear(Said { who: 99, n: 1, held: Some(Key::Ok), point: None, page: None, at: None, known: false }, 1000);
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

/// Of a button the page that was in the picture, too
#[test]
fn a_button_says_its_page() {
    let read = |text: &str| {
        let mut lines = text.split('\n');
        parse(|| lines.next())?.pop()
    };
    let press = Said { page: Some(500), ..said(1, Some(Key::Right)) };
    assert_eq!(read("7\n1\nright#500"), Some(press));
    // and when it was, in its own place
    assert_eq!(read("7\n1,1000\nright#500"), Some(Said { at: Some(1000), ..press }));
    assert_eq!(read("7\n2,1100\n\n1,1000 right#500").map(|s| (s.n, s.held)), Some((2, None)));
    for bad in ["7\n1\n#500", "7\n1\nright#", "7\n1\nright#x", "7\n1\nexit#5", "7\n1\nok@1,2,3#5"] {
        assert_eq!(read(bad), None, "{bad:?}");
    }
    let mut r = Remote::default();
    r.hear(press, 1000);
    // held on it is the same press, whatever page it names since
    r.hear(Said { n: 2, page: Some(600), ..press }, 1000);
    assert_eq!((r.step(1000), r.page(), r.step(1001)), (Step::Press(Key::Right), Some(500), Step::Nothing));
}

/// The press that is down keeps its right, whoever speaks; and the same number with another right is another browser
#[test]
fn each_press_has_its_right() {
    let of = |who, n, known, held| Said { who, known, ..said(n, held) };
    let mut r = Remote::default();
    r.hear(of(7, 1, true, Some(Key::Back)), 1000);
    r.step(1000);
    r.hear(of(8, 1, false, Some(Key::Ok)), 1001);
    assert_eq!((r.acts_known(), r.next_known(), r.asks_known(), r.down()), (true, false, false, None));
    assert_eq!((r.step(1001), r.acts_known()), (Step::Press(Key::Ok), false));
    r.hear(of(7, 1, true, Some(Key::Back)), 1002);
    assert_eq!((r.step(1002), r.acts_known(), r.next_known()), (Step::Nothing, false, false), "said again");
    // held on under a stolen number: not with the login's right
    let mut r = Remote::default();
    r.hear(of(7, 1, true, Some(Key::Back)), 1000);
    r.step(1000);
    r.hear(of(7, 2, false, Some(Key::Back)), 1001);
    assert_eq!((r.down(), r.next_known()), (None, false));
}

/// Two browsers that are logged in press in turn. A word that is said again after the other one's is still the same one
#[test]
fn two_browsers_and_nothing_twice() {
    let of = |who, n, held| Said { who, ..said(n, held) };
    let mut r = Remote::default();
    r.hear(of(7, 5, Some(Key::Ok)), 1000);
    assert_eq!(r.step(1000), Step::Press(Key::Ok));
    // the other one only looks: what is held goes on
    assert!(r.is_an_onlooker(&[of(8, 90, None)]) && !r.is_an_onlooker(&[of(8, 91, Some(Key::Up))]) && !r.is_an_onlooker(&[of(7, 6, None)]));
    r.hear(of(8, 91, Some(Key::Up)), 1001);
    assert_eq!((r.step(1001), r.down()), (Step::Press(Key::Up), Some(Key::Up)));
    // no answer had come to the first one's word
    assert!(!r.is_new(&of(7, 5, Some(Key::Ok))));
    r.hear(of(7, 5, Some(Key::Ok)), 1002);
    assert_eq!((r.step(1002), r.down()), (Step::Nothing, Some(Key::Up)));
    r.hear(of(7, 6, Some(Key::Ok)), 1003);
    assert_eq!(r.step(1003), Step::Press(Key::Ok));
}
