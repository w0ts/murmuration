//! Back while a receiver of ours runs: 1 to 6 presses, fast and slow, and held, from its picture and from Home's first page. A press
//! over the picture comes the long way, as on the goggles: core.display starts another Home, and that one asks this one, so it is
//! late. On Home's page the toolkit says it when the button is let go, and Exit when it was held for 1.5 s.

use super::*;

const ROUND: i64 = 10;
const PRESSES: usize = 6;
const DOWN_MS: i64 = 60;
const TOOLKIT_MS: i64 = 1500;

/// What Back does when it is held over the picture
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    Stops,
    Asks,
    /// Nothing is stopped
    Never,
}

/// How old the receiver's word is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Word {
    Now,
    /// And until 3 s ago there was a picture
    JustLost,
    /// And until 40 s ago
    Lost,
    Old,
    Undated,
    Silent,
}

struct Situation {
    is: &'static str,
    says: &'static str,
    word: Word,
    held: Held,
    air: Air,
}

const fn of(is: &'static str, says: &'static str, word: Word, held: Held, air: Air) -> Situation {
    Situation { is, says, word, held, air }
}

const A_PICTURE: Situation = of("a picture", "video=1\nsignal=3\n", Word::Now, Held::Asks, Air::Nothing);
const NOTHING: Situation = of("nothing received", "video=0\nsignal=0\n", Word::Now, Held::Stops, Air::Nothing);
const SITUATIONS: [Situation; 17] = [
    NOTHING,
    of("nothing received, no bars", "video=0\n", Word::Now, Held::Stops, Air::Nothing),
    of("nothing received, nobody tells of DJI", "video=0\nsignal=0\n", Word::Now, Held::Stops, Air::NobodyKnows),
    of("disarmed", "video=1\nsignal=3\narmed=0\n", Word::Now, Held::Stops, Air::Nothing),
    of("armed", "video=1\nsignal=3\narmed=1\n", Word::Now, Held::Asks, Air::Nothing),
    of("armed, the picture has gone", "video=0\nsignal=0\narmed=1\n", Word::Now, Held::Asks, Air::Nothing),
    A_PICTURE,
    of("a signal", "video=0\nsignal=1\n", Word::Now, Held::Asks, Air::Nothing),
    of("the picture has just gone", "video=0\nsignal=0\n", Word::JustLost, Held::Asks, Air::Nothing),
    of("the picture has gone", "video=0\nsignal=0\n", Word::Lost, Held::Stops, Air::Nothing),
    of("disarmed, the picture has gone", "video=0\nsignal=0\narmed=0\n", Word::Lost, Held::Stops, Air::Nothing),
    of("an old word: disarmed", "video=1\nsignal=3\narmed=0\n", Word::Old, Held::Asks, Air::Nothing),
    of("an old word: nothing received", "video=0\nsignal=0\n", Word::Old, Held::Asks, Air::Nothing),
    of("nothing received, without a time", "video=0\nsignal=0\n", Word::Undated, Held::Asks, Air::Nothing),
    of("no word", "", Word::Silent, Held::Asks, Air::Nothing),
    of("a DJI drone is armed", "video=1\nsignal=3\n", Word::Now, Held::Never, Air::Armed),
    of("disarmed, and a DJI drone is armed", "video=1\nsignal=3\narmed=0\n", Word::Now, Held::Never, Air::Armed),
];

/// An Analog that runs, and lets go when it is not wanted
struct Flight<'a> {
    w: &'a World,
    app: App,
    lock: Option<File>,
    says: &'a Situation,
}

impl<'a> Flight<'a> {
    fn new(w: &'a World, says: &'a Situation) -> Self {
        let (mut app, lock) = w.analog();
        app.next.screen = i64::MAX; // there is no window here
        let f = Self { w, app, lock: Some(lock), says };
        f.speak();
        f
    }

    fn speak(&self) {
        let age = match self.says.word {
            Word::Silent => return self.w.away("run/radio/status"),
            Word::Old => 6000,
            _ => 0,
        };
        let at = if self.says.word == Word::Undated { String::new() } else { format!("at={}\n", self.app.now - age) };
        self.w.put("run/radio/status", &format!("source=analog\nchannel=R5\nmhz=5806\n{}{at}", self.says.says));
    }

    /// What screen_step does when it opens one
    fn visible_again(&mut self) {
        let app = &mut self.app;
        if app.screen.is_some() || app.place == Place::Live {
            return;
        }
        app.screen = Screen::unseen(c"home");
        if std::mem::take(&mut app.backs.shows) {
            app.backs.opened = Some(app.now);
        }
    }

    fn round(&mut self) {
        if self.app.now % 1000 < ROUND {
            self.speak();
        }
        self.app.next.screen = i64::MAX;
        self.app.frame = self.app.frame(); // a window of another size would open a real one, with the real time
        self.app.screen_step();
        self.visible_again();
        if self.app.screen.is_some() {
            self.app.hold_tick();
        }
        self.app.now += ROUND;
        if self.app.now % STEP_MS < ROUND {
            self.app.tick();
            if !self.w.want().contains("source=analog\n") {
                self.lock = None;
            }
        }
    }

    fn rounds(&mut self, ms: i64) {
        (0..ms / ROUND).for_each(|_| self.round());
    }

    fn goes_on(&self) -> bool {
        self.w.want().contains("source=analog\n")
    }

    fn begin(&mut self, from: Place) {
        self.w.air(self.says.air);
        self.w.away("back_down");
        self.app.places.hides = true;
        self.app.backs = Default::default();
        self.app.go(from, 0);
        self.rounds(2000);
        self.app.receive.picture_of = None;
        self.app.receive.picture_at = match self.says.word {
            Word::JustLost => Some(self.app.now - 3000),
            Word::Lost => Some(self.app.now - 40_000),
            _ => None,
        };
        self.speak();
    }

    /// Down for so long, with whoever gets it: the page that is on the screen, or core.display
    fn back_for(&mut self, ms: i64, late: i64) {
        let toolkit = self.app.screen.is_some();
        self.w.put("back_down", "");
        for at in (0..ms).step_by(ROUND as usize) {
            if !toolkit && at == late.min(ms - ROUND) {
                self.w.put("run/home/show", "");
            }
            // unseen() was told to end from the start, so here its Exit would never be part of a hold
            if toolkit && at == TOOLKIT_MS && !self.app.backs.hold.eats(self.app.now) {
                self.app.key(Key::Exit);
            }
            self.round();
        }
        self.w.away("back_down");
        if toolkit && ms < TOOLKIT_MS {
            self.app.key(Key::Back);
        }
        self.round();
    }

    /// Short ones, as fast as one likes: over and back, never a stop
    fn presses(&mut self, from: Place, n: usize, gap: i64, late: i64) {
        self.begin(from);
        for _ in 0..n {
            self.back_for(DOWN_MS, late);
            self.rounds(gap - DOWN_MS);
        }
        self.rounds(1000);
        let (place, is) = (self.app.place, self.says.is);
        let how = format!("{is}, from {from:?}, {n} presses each {gap} ms, late by {late}: on {place:?}");
        assert!(self.goes_on(), "{how}: stopped");
        assert!(matches!(place, Place::Live | Place::Home), "{how}");
        if self.says.held != Held::Never {
            assert_eq!(place == Place::Live, (n + usize::from(from == Place::Home)).is_multiple_of(2), "{how}");
        }
    }

    fn held(&mut self, from: Place, seconds: u8) {
        let takes = i64::from(seconds) * 1000;
        self.app.fleet.hold = seconds;
        let how = format!("{}, from {from:?}, {seconds} s", self.says.is);
        // let go before the end: as if it had not been pressed
        self.begin(from);
        self.back_for(takes - 200, 30);
        self.rounds(500);
        assert!(self.goes_on(), "{how}: too early");
        if self.says.held != Held::Never {
            assert_eq!(self.app.place, from, "{how}: let go early");
        }
        self.begin(from);
        self.back_for(takes + 2000, 30);
        self.rounds(500);
        let (stops, there) = match (self.says.held, from) {
            (Held::Never, _) => return assert!(self.goes_on(), "{how}: stopped, and a DJI drone is armed"),
            (Held::Asks, Place::Live) => (false, Place::Stop),
            _ => (true, Place::Home),
        };
        assert_eq!((self.goes_on(), self.app.place, self.app.sel), (!stops, there, 0), "{how}: held");
    }
}

pub fn pressed(w: &World) {
    for says in &SITUATIONS {
        let mut flight = Flight::new(w, says);
        for n in 1..=PRESSES {
            for (gap, late) in [(100, 30), (150, 30), (250, 30), (350, 30), (450, 180), (900, 180), (1000, 30)] {
                for from in [Place::Live, Place::Home] {
                    flight.presses(from, n, gap, late);
                }
            }
        }
    }
}

pub fn held(w: &World) {
    for says in &SITUATIONS {
        for seconds in home_pages::back::TAKES {
            for from in [Place::Live, Place::Home] {
                Flight::new(w, says).held(from, seconds);
            }
        }
    }
}

/// A receiver that waits keeps Back to itself, for DJI's camera view for one, or DJI's screen has it: nobody asks for Home. Held it
/// counts all the same, for every receiver and whatever that one says; a short press stays that program's
pub fn held_and_nobody_asks(w: &World) {
    for says in &SITUATIONS {
        let mut f = Flight::new(w, says);
        for (ms, long) in [(DOWN_MS, false), (1500, false), (2500, true)] {
            f.begin(Place::Live);
            w.put("back_down", "");
            f.rounds(ms);
            w.away("back_down");
            f.rounds(500);
            let there = match (long, says.held) {
                (true, Held::Stops) => Place::Home,
                (true, Held::Asks) => Place::Stop,
                _ => Place::Live,
            };
            assert_eq!((f.app.place, f.goes_on()), (there, there != Place::Home), "{}, {ms} ms", says.is);
            if there == Place::Home {
                f = Flight::new(w, says);
            }
        }
    }
}

/// Back closes what is open there; the same hold does not go on to stop the receiver
pub fn held_somewhere_else(w: &World) {
    for place in [Place::Stop, Place::System] {
        let mut f = Flight::new(w, &NOTHING);
        f.begin(Place::Live);
        if place == Place::System {
            f.app.settings_from(Place::Home);
        }
        f.app.go(place, 0);
        f.visible_again();
        f.back_for(6000, 30);
        f.rounds(500);
        assert!(f.goes_on(), "held on {place:?}: stopped");
    }
}

/// A panel over the picture: held it stops as over the picture itself, a short press closes the panel and nothing else
pub fn held_in_a_panel(w: &World) {
    for says in &SITUATIONS {
        for (ms, long) in [(DOWN_MS, false), (3000, true)] {
            let mut f = Flight::new(w, says);
            f.begin(Place::Live);
            f.app.go(Place::Bar, 0);
            f.visible_again();
            f.back_for(ms, 30);
            f.rounds(500);
            let goes_on = !long || says.held != Held::Stops;
            assert_eq!(f.goes_on(), goes_on, "{}, {ms} ms in a panel", says.is);
            let there = match (long, says.held) {
                (true, Held::Stops) => Place::Home,
                (true, Held::Asks) => Place::Stop,
                (true, Held::Never) => continue,
                (false, _) => Place::Live,
            };
            assert_eq!(f.app.place, there, "{}, {ms} ms in a panel", says.is);
        }
    }
}

/// An aircraft of DJI's is armed while the bar fills
pub fn armed_meanwhile(w: &World) {
    let mut f = Flight::new(w, &NOTHING);
    f.begin(Place::Live);
    w.put("back_down", "");
    w.put("run/home/show", "");
    f.rounds(1000);
    assert_eq!(f.app.place, Place::Hold);
    w.air(Air::Armed);
    f.rounds(3000);
    assert!(f.goes_on() && f.app.place == Place::Live, "on {:?}", f.app.place);
    w.away("back_down");
}

/// "Stop it?" is open: Cancel, Stop, the picture goes, the receiver ends, a DJI aircraft is armed
pub fn the_question(w: &World) {
    let there = [Place::Live, Place::Home, Place::Stop, Place::Home, Place::Live];
    for (i, there) in there.into_iter().enumerate() {
        let mut f = Flight::new(w, &A_PICTURE);
        let was = w.want();
        f.begin(Place::Live);
        f.back_for(2100, 30);
        assert_eq!((f.app.place, f.app.sel), (Place::Stop, 0), "no question, or not Cancel first");
        match i {
            0 => f.app.key(Key::Ok),
            1 => {
                f.app.key(Key::Right);
                f.app.key(Key::Ok);
            }
            2 => {
                f.says = &NOTHING;
                f.speak();
                later(&mut f.app, 3000);
            }
            3 => {
                f.lock = None;
                w.put("run/radio/left", "analog");
                later(&mut f.app, 1000);
            }
            _ => {
                w.air(Air::Armed);
                later(&mut f.app, 1000);
            }
        }
        assert_eq!((f.app.place, was == w.want()), (there, i != 1 && i != 3), "question {i}: {}", w.want());
        w.away("run/radio/left");
    }
}

/// Right over the picture: a scan starts by itself only where there is nothing to lose, and Back brings the receiver again
pub fn the_channels(w: &World) {
    let scans = |f: &Flight| f.app.place == Place::Channel && w.want().contains("channel=scan\n");
    for says in &SITUATIONS {
        let nothing = says.says.contains("video=0") && !says.says.contains("signal=1") && !says.says.contains("armed=1");
        let mut f = Flight::new(w, says);
        f.begin(Place::Live);
        let was = w.want();
        f.app.open_bar(Key::Right, Key::Right);
        f.rounds(500);
        assert_eq!((f.app.place, was == w.want()), (Place::Bar, true), "{}: the push may still be held", says.is);
        f.rounds(2500);
        assert_eq!(
            scans(&f),
            nothing && (says.word == Word::Now || (says.word == Word::Lost && says.says.contains("armed=0"))),
            "{}: on {:?}, {}, {}",
            says.is,
            f.app.place,
            w.want(),
            f.app.bar.note
        );
        if scans(&f) {
            f.app.key(Key::Back);
            assert!(w.want().contains("channel=R5\n"), "{}: {}", says.is, w.want());
        } else {
            assert_eq!((f.app.place, was == w.want()), (Place::Bar, true), "{}", says.is);
        }
    }
    // lost, and the receiver is started again: there only, and not for ever
    for (channel, ago, scan) in [("R5", 40_000, false), ("R5", 601_000, true), ("R6", 40_000, true)] {
        let mut f = Flight::new(w, &NOTHING);
        f.begin(Place::Live);
        f.app.receive.picture_of = Some((Source::Analog, channel.into(), f.app.now - ago));
        f.app.open_bar(Key::Right, Key::Right);
        f.rounds(3000);
        assert_eq!(scans(&f), scan, "a picture on {channel}, {ago} ms ago");
    }
    // Home was started again, and there is no receiver yet: what the file says
    let now = tg::now() + 100_000;
    let with = |ago: i64| Some(format!("boot={}\nat={}\nsource=analog\nchannel=R5\n", super::BOOT, now - ago));
    for (file, waited, scan) in
        [(with(40_000), 0, false), (with(601_000), 0, true), (Some(format!("boot={}\n", super::BOOT)), 0, true), (None, 0, false), (None, 600_000, true)]
    {
        let mut f = Flight::new(w, &NOTHING);
        w.away("run/radio/picture");
        if let Some(text) = &file {
            w.put("run/radio/picture", text);
        }
        w.put("run/home/boot", &format!("{}\n", super::BOOT));
        f.app.receive.last_armed = None;
        f.app.receive.picture_of = None;
        f.app.act(|r, _, t, _| r.load_picture(t));
        let of = f.app.receive.picture_of.clone();
        f.begin(Place::Live);
        f.app.receive.picture_of = of;
        f.app.receive.unknown_at = f.app.receive.unknown_at.map(|at| at - waited);
        f.app.open_bar(Key::Right, Key::Right);
        f.rounds(3000);
        assert_eq!(scans(&f), scan, "{file:?}, {waited} ms after");
        if file.is_none() {
            assert!(!f.app.receive.was_lost(f.app.now), "it says that something was lost");
        }
    }
    // somebody chooses a channel
    let mut f = Flight::new(w, &NOTHING);
    f.begin(Place::Live);
    f.app.open_bar(Key::Right, Key::Right);
    f.rounds(300);
    f.app.bar_key(Key::Up, Key::Up);
    f.rounds(3000);
    assert_eq!(f.app.place, Place::Bar);
}

/// Back from the web page, over the picture: only what says itself that its drone is disarmed, or has heard nothing for long, lets it
/// through
pub(super) fn from_the_page(w: &World) {
    let back = |app: &mut App| {
        let answer = super::web::ask(w, app, "change\nkeys\n7\n1\nback");
        super::web::ask(w, app, "change\nkeys\n7\n2\n");
        answer.contains("\"off\":\"\"")
    };
    for says in &SITUATIONS {
        let mut f = Flight::new(w, says);
        f.app.receive.last_armed = None;
        f.begin(Place::Live);
        let is_free = back(&mut f.app);
        f.rounds(200);
        // the picture has gone 40 s ago: a drone may be out there, unless it was disarmed
        let is_lost = says.word == Word::Lost && !says.says.contains("armed=0");
        let counts = says.held == Held::Stops && says.air == Air::Nothing && !is_lost;
        assert_eq!(is_free, counts, "{}", says.is);
        assert_eq!(f.app.place, if counts { Place::Home } else { Place::Live }, "{}", says.is);
        assert!(f.goes_on(), "{}: the receiver was stopped", says.is);
    }
    // a drone in the air has lost its video, and the receiver was started again since, there or on another channel
    for (channel, ago, armed, is_free) in [
        ("R5", 40_000, None, false),
        ("R6", 40_000, None, false),
        ("R5", 599_000, Some(true), false),
        ("R5", 29_000, Some(false), false),
        ("R5", 31_000, Some(false), true),
        ("R5", 601_000, None, true),
    ] {
        let mut f = Flight::new(w, &NOTHING);
        f.begin(Place::Live);
        f.app.receive.picture_of = Some((Source::Analog, channel.into(), f.app.now - ago));
        f.app.receive.last_armed = armed;
        assert_eq!(back(&mut f.app), is_free, "a picture on {channel}, {ago} ms ago, {armed:?}");
        f.rounds(200);
        assert_eq!(f.app.place, if is_free { Place::Home } else { Place::Live });
    }
    // the mouse on a picture is one button, OK: held for long it does not stop the receiver, as Back would
    for (page, is_pressed) in [(0, true), (1, false)] {
        let mut f = Flight::new(w, &NOTHING);
        f.begin(Place::Live);
        let mut asks = 0;
        let word = format!("ok@960,540,{}", f.app.spots.page() + page);
        for n in 1..20 {
            super::web::ask(w, &mut f.app, &format!("change\nkeys\n7\n{n}\n{word}"));
            for _ in 0..5 {
                f.round();
                asks += usize::from(f.app.remote_asks == Some(home_ui::Key::Ok));
            }
        }
        super::web::ask(w, &mut f.app, "change\nkeys\n7\n20\n");
        assert_eq!(asks, usize::from(is_pressed), "page + {page}");
        f.rounds(200);
        assert!(f.app.place == Place::Live && f.goes_on(), "page + {page}: {:?}", f.app.place);
    }
    // the same, and no receiver runs any more
    for (ago, is_free) in [(40_000, false), (601_000, true)] {
        let mut app = w.calm(Air::Nothing);
        app.screen = Screen::unseen(c"home");
        app.receive.picture_of = Some((Source::Analog, "R5".into(), app.now - ago));
        assert_eq!(back(&mut app), is_free, "stopped, a picture {ago} ms ago");
    }
}
