//! Home was started again: what it still knows of the last picture

use super::*;

impl World {
    fn kept(&self) -> Option<String> {
        fs::read_to_string(self.d.path("run/radio/picture")).ok()
    }

    /// `file`: as the Home before has left it
    fn begins(&mut self, now: i64, file: Option<&str>) {
        let _ = fs::remove_file(self.d.path("run/radio/picture"));
        if let Some(text) = file {
            self.d.put("run/radio/picture", text, 1);
        }
        self.now = now;
        self.again();
    }

    fn again(&mut self) {
        self.r = Receive::new(self.d.path(""));
        self.turn(|r, _, t, _| r.load_picture(t));
    }

    fn only_looks(&mut self) -> bool {
        self.turn(|r, _, t, _| r.why_only_look(t)).is_some()
    }
}

#[test]
fn what_is_known_after_a_restart_of_home() {
    let mut w = World::new("rx-kept");
    fs::create_dir_all(w.d.path("run/home")).unwrap();
    w.d.put("run/home/boot", "b1\n", 1);
    let now = 1_000_000;
    let with = |ago: i64, armed: &str| Some(format!("boot=b1\nat={}\nsource=analog\nchannel=R5\n{armed}", now - ago));
    let none = |text: &str| Some(text.to_owned());
    for (file, looks, for_ms) in [
        (none("boot=b1\n"), false, 0),
        (with(40_000, ""), true, 560_000),
        (with(40_000, "armed=1\n"), true, 560_000),
        (with(40_000, "armed=0\n"), false, 0),
        (with(20_000, "armed=0\n"), true, 10_000),
        (with(600_000, ""), false, 0),
        // later than now: just now
        (with(-9_000, ""), true, 600_000),
        (None, true, 600_000),
        (none(""), true, 600_000),
        (none("boot=b0\n"), true, 600_000),
        (none("boot=b1\nat=x\nsource=analog\nchannel=R5\n"), true, 600_000),
        (none("boot=b1\nat=5\nsource=analog\n"), true, 600_000),
        (none("boot=b1\nat=5\nsource=analog\nchannel=R5\narmed=2\n"), true, 600_000),
    ] {
        w.begins(now, file.as_deref());
        assert_eq!(w.only_looks(), looks, "{file:?}");
        if looks {
            w.now = now + for_ms - 1;
            assert!(w.only_looks(), "{file:?}");
            w.now += 1;
            assert!(!w.only_looks(), "{file:?}");
        }
    }
}

#[test]
fn the_goggles_were_just_switched_on() {
    let mut w = World::new("rx-first");
    fs::create_dir_all(w.d.path("run/home")).unwrap();
    // the first Home, soon after
    w.begins(60_000, None);
    assert!(!w.only_looks());
    assert_eq!(w.kept().as_deref(), Some("boot=b1\n"));
    // the second one finds the note
    w.d.put("run/home/boot", "b1\n", 1);
    w.again();
    assert!(!w.only_looks());
    // it is lost
    w.begins(61_000, None);
    assert!(w.only_looks());
    // the first one, but long after
    w.d.put("run/home/boot", "b0\n", 1);
    w.begins(300_000, None);
    assert!(w.only_looks());
}

#[test]
fn it_is_written_while_there_is_one_and_when_it_goes() {
    let mut w = World::new("rx-keeps");
    w.begins(0, Some("boot=b1\n"));
    w.analog_runs();
    let at = |w: &World| -> i64 { w.kept().unwrap().lines().find_map(|l| l.strip_prefix("at=")?.parse().ok()).unwrap() };
    assert!(w.kept().unwrap().ends_with("source=analog\nchannel=R5\n"));
    let mut written = vec![at(&w)];
    for _ in 0..200 {
        w.wait(100);
        if *written.last().unwrap() != at(&w) {
            written.push(at(&w));
        }
    }
    assert!(written.windows(2).all(|two| (5000..=6100).contains(&(two[1] - two[0]))), "{written:?}");
    // gone: the last moment is there within a second, and stays
    let gone = w.now;
    w.d.put("run/radio/status", "source=analog\nchannel=R5\nvideo=0\n", 1);
    w.wait(1100);
    let last = at(&w);
    assert!((gone - 1000..=gone).contains(&last), "{last}, gone at {gone}");
    w.wait(20_000);
    assert_eq!(at(&w), last);
    // disarmed is said later
    w.d.put("run/radio/status", "source=analog\nchannel=R5\nvideo=0\narmed=0\n", 1);
    w.wait(1100);
    assert!(at(&w) == last && w.kept().unwrap().ends_with("armed=0\n"));
}
