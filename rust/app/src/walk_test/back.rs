//! Back while a receiver of ours runs: 1 to 6 presses, fast and slow, and held, from its picture and from Home's first page. A press
//! over the picture comes the long way, as on the goggles: core.display starts another Home, and that one asks this one, so it is
//! late. On Home's page the toolkit says it when the button is let go, and Exit when it was held for 1.5 s.

use home_pages::auto_record::Backpack;
use home_pages::link::Said;
use home_pages::services::BACKPACK;

use super::*;

#[path = "back_chosen.rs"]
pub(super) mod chosen;
#[path = "back_known.rs"]
mod known;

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

/// What is said, and how old it is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Word {
    Now,
    Old,
    Undated,
    Silent,
    /// The receiver's now, and the radio says "armed" through ELRS Backpack
    Radio,
    /// The same, and the radio's is older than its age limit
    RadioOld,
    /// The radio says "disarmed"
    RadioDown,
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

const A_PICTURE: Situation = of("a picture", "video=1\nsignal=3\n", Word::Now, Held::Stops, Air::Nothing);
const ARMED: Situation = of("armed", "video=1\nsignal=3\n", Word::Radio, Held::Asks, Air::Nothing);
const NOTHING: Situation = of("nothing received", "video=0\nsignal=0\n", Word::Now, Held::Stops, Air::Nothing);
/// Held, it asks only of a drone that is surely armed now
const SITUATIONS: [Situation; 18] = [
    NOTHING,
    of("nothing received, no bars", "video=0\n", Word::Now, Held::Stops, Air::Nothing),
    of("nothing received, nobody tells of DJI", "video=0\nsignal=0\n", Word::Now, Held::Stops, Air::NobodyKnows),
    of("disarmed", "video=1\nsignal=3\narmed=0\n", Word::Now, Held::Stops, Air::Nothing),
    ARMED,
    of("armed, the picture has gone", "video=0\nsignal=0\n", Word::Radio, Held::Asks, Air::Nothing),
    of("disarmed, says the radio", "video=1\nsignal=3\n", Word::RadioDown, Held::Stops, Air::Nothing),
    of("a word is missing in its text", "video=1\nsignal=3\narmed=1\n", Word::Now, Held::Stops, Air::Nothing),
    A_PICTURE,
    of("a signal", "video=0\nsignal=1\n", Word::Now, Held::Stops, Air::Nothing),
    of("disarmed, the picture has gone", "video=0\nsignal=0\narmed=0\n", Word::Now, Held::Stops, Air::Nothing),
    of("an old word: disarmed", "video=1\nsignal=3\narmed=0\n", Word::Old, Held::Stops, Air::Nothing),
    of("an old word: armed", "video=1\nsignal=3\n", Word::RadioOld, Held::Stops, Air::Nothing),
    of("an old word: nothing received", "video=0\nsignal=0\n", Word::Old, Held::Stops, Air::Nothing),
    of("nothing received, without a time", "video=0\nsignal=0\n", Word::Undated, Held::Stops, Air::Nothing),
    of("no word", "", Word::Silent, Held::Stops, Air::Nothing),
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
        app.core.now.list = vec![Service { id: BACKPACK.into(), phase: Phase::On, ..Service::default() }];
        let f = Self { w, app, lock: Some(lock), says };
        f.speak();
        f
    }

    fn speak(&self) {
        match self.says.word {
            Word::Radio => self.radio_says(1, 0),
            Word::RadioOld => self.radio_says(1, 11_000),
            Word::RadioDown => self.radio_says(0, 0),
            _ => self.w.away("run/radio/backpack.arm"),
        }
        let age = match self.says.word {
            Word::Silent => return self.w.away("run/radio/status"),
            Word::Old => 6000,
            _ => 0,
        };
        let at = if self.says.word == Word::Undated { String::new() } else { format!("at={}\n", self.app.now - age) };
        self.w.put("run/radio/status", &format!("source=analog\nchannel=R5\nmhz=5806\n{}{at}", self.says.says));
    }

    fn radio_says(&self, armed: i32, age: i64) {
        self.w.put("run/radio/backpack.arm", &format!("boot={BOOT}\npid={}\narmed={armed}\nat={}\nend=1\n", std::process::id(), self.app.now - age));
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
        self.app.hold_rest();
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

    /// Down for `ms`, and Home looks only every `gap` ms, the first time `early` ms after it went down
    fn starved(&mut self, ms: i64, gap: i64, early: i64) {
        let (toolkit, mut said) = (self.app.screen.is_some(), false);
        let from = self.app.now;
        self.app.now += early;
        while self.app.now < from + ms {
            self.w.put("back_down", &from.to_string());
            self.speak();
            // the toolkit's own word comes before Home looks
            if toolkit && !said && self.app.now >= from + TOOLKIT_MS {
                said = true;
                self.app.key(Key::Exit);
            }
            self.round();
            self.app.now += gap - ROUND;
        }
        self.w.away("back_down");
        self.w.put("back_was", &format!("{from} {}", from + ms));
        self.speak();
        if toolkit && !said {
            self.app.key(Key::Back);
        }
        self.round();
        self.rounds(500);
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

/// A receiver that takes all cores: Home comes to look only every 700 to 1500 ms (Raven, 2026-12-30: "not looked at for 733 ms"). How long
/// Back was down the kernel knows: held it stops as ever, also when it is let go between two looks, and a shorter one does nothing
pub fn held_while_starved(w: &World) {
    for says in &SITUATIONS {
        for gap in [700, 733, 1000, 1500] {
            for (from, ms) in [(Place::Live, 3075), (Place::Home, 3075), (Place::Live, 6000), (Place::Live, 1700), (Place::Home, 1700), (Place::Home, 1200)] {
                for early in [0, 300, 650, 1600] {
                    let mut f = Flight::new(w, says);
                    f.app.fleet.hold = 2;
                    f.begin(from);
                    f.starved(ms, gap, early);
                    let how = format!("{}, from {from:?}, {ms} ms, a look each {gap} ms, the first after {early}", says.is);
                    let stops = ms >= 2000 && says.held != Held::Never;
                    let asks = stops && from == Place::Live && says.held == Held::Asks;
                    assert_eq!(f.goes_on(), !stops || asks, "{how}");
                    let there = if asks {
                        Place::Stop
                    } else if stops {
                        Place::Home
                    } else {
                        from
                    };
                    if says.held != Held::Never {
                        assert_eq!(f.app.place, there, "{how}");
                    }
                }
            }
        }
    }
}

/// How the kernel's word of a press comes: with its time, or only that it is down
fn is_down(w: &World, from: i64, is_known: bool) {
    w.put("back_down", &if is_known { from.to_string() } else { String::new() });
}

fn is_let_go(f: &Flight, from: i64, is_known: bool) {
    f.w.away("back_down");
    if is_known {
        f.w.put("back_was", &format!("{from} {}", f.app.now));
    }
}

/// And held anew it stops as ever
fn still_stops(mut f: Flight, how: &str) {
    f.rounds(3000);
    f.app.go(Place::Home, 0);
    f.rounds(500);
    f.w.put("back_down", &f.app.now.to_string());
    f.rounds(2500);
    f.w.away("back_down");
    f.rounds(500);
    assert!(!f.goes_on(), "{how}: held anew it does not stop");
}

/// A press of long ago that nobody has read is none: not for the receiver on the screen, and not for the one that starts an hour later
pub fn an_old_press(w: &World) {
    for from in [Place::Live, Place::Home] {
        for ago in [4000, 3_600_000] {
            let mut f = Flight::new(w, &NOTHING);
            f.app.fleet.hold = 2;
            f.begin(from);
            w.put("back_was", &format!("{} {}", f.app.now - ago - 4000, f.app.now - ago));
            f.rounds(500);
            assert_eq!((f.goes_on(), f.app.place), (true, from), "from {from:?}, {ago} ms ago");
            still_stops(f, "an old press");
        }
    }
    // read and thrown away while no receiver runs, and in a round that is DJI's panel's
    let mut app = w.calm(Air::Nothing);
    for is_panel in [false, true] {
        w.put("back_was", &format!("{} {}", app.now - 4000, app.now));
        if !is_panel {
            app.hold_tick();
        }
        app.hold_rest();
        assert!(!w.0.join("back_was").exists(), "panel: {is_panel}");
    }
}

/// Back is down before the receiver starts: it has to be let go first
pub fn held_across_a_start(w: &World) {
    for is_known in [true, false] {
        for goes_on_for in [0, 4000] {
            let mut app = w.calm(Air::Nothing);
            app.next.screen = i64::MAX;
            app.fleet.hold = 2;
            app.places.hides = true;
            let mut f = Flight { w, app, lock: None, says: &NOTHING };
            f.app.start(r5());
            f.rounds(3000);
            let from = f.app.now;
            is_down(w, from, is_known);
            f.rounds(3000);
            f.lock = Some(w.hold());
            f.speak();
            while !f.app.receive.receives() {
                f.round();
                assert!(f.app.now < from + 20_000, "it does not start");
            }
            f.rounds(goes_on_for);
            is_let_go(&f, from, is_known);
            f.rounds(500);
            let how = format!("known: {is_known}, held for {goes_on_for} ms after the start");
            assert!(f.goes_on() && f.app.place != Place::Stop, "{how}: on {:?}, {}", f.app.place, w.want());
            still_stops(f, &how);
        }
    }
}

/// Pressed while DJI's panel is up, whose rounds do not look at Back
pub fn held_across_djis_panel(w: &World) {
    for is_known in [true, false] {
        for goes_on_for in [0, 4000] {
            for place in [Place::Live, Place::Home] {
                let mut f = Flight::new(w, &NOTHING);
                f.app.fleet.hold = 2;
                f.begin(place);
                let from = f.app.now + 100;
                for _ in 0..300 {
                    f.app.now += ROUND;
                    if f.app.now == from {
                        is_down(w, from, is_known);
                    }
                    f.app.hold_rest();
                }
                f.rounds(goes_on_for);
                is_let_go(&f, from, is_known);
                f.rounds(500);
                let how = format!("known: {is_known}, from {place:?}, held for {goes_on_for} ms after the panel");
                assert_eq!((f.goes_on(), f.app.place), (true, place), "{how}");
                still_stops(f, &how);
            }
        }
    }
}

/// Home is started anew while a receiver runs and Back is down
pub fn held_across_homes_restart(w: &World) {
    for is_known in [true, false] {
        for goes_on_for in [0, 4000] {
            let mut f = Flight::new(w, &NOTHING);
            f.begin(Place::Live);
            let from = f.app.now;
            is_down(w, from, is_known);
            f.rounds(1000);
            let old = std::mem::replace(&mut f.app.backs, Default::default());
            f.app.back = home_ui::button::Button::new(&w.0);
            assert!(old.hold.counts());
            f.app.fleet.hold = 2;
            f.rounds(goes_on_for);
            is_let_go(&f, from, is_known);
            f.rounds(500);
            let how = format!("known: {is_known}, held for {goes_on_for} ms after the start");
            assert!(f.goes_on() && f.app.place != Place::Stop, "{how}: on {:?}", f.app.place);
            still_stops(f, &how);
        }
    }
}

/// More of the processor only while a hold counts and for the first seconds of the question, never beside another program's picture
pub fn hurries_only_then(w: &World) {
    let mut f = Flight::new(w, &ARMED);
    f.app.fleet.hold = 2;
    f.begin(Place::Live);
    assert!(!f.app.backs.hurries);
    w.put("back_down", &f.app.now.to_string());
    f.rounds(1000);
    assert!(f.app.backs.hurries, "a hold");
    f.rounds(1500);
    assert_eq!((f.app.place, f.app.backs.hurries), (Place::Stop, true), "the question");
    f.rounds(6000);
    assert_eq!((f.app.place, f.app.backs.hurries), (Place::Stop, false), "the question waits, and Back is still down");
    w.away("back_down");
    f.rounds(500);
    f.app.key(Key::Back);
    f.rounds(500);
    w.put("back_down", &f.app.now.to_string());
    f.rounds(1000);
    assert!(f.app.backs.hurries, "a hold");
    f.app.hold_rest();
    f.app.hold_rest();
    assert!(!f.app.backs.hurries, "DJI's panel, or a program");
    w.away("back_down");
}

/// Then the question, with a look only every 1.5 s: Right and OK stop it, Back does not
pub fn the_question_while_starved(w: &World) {
    for yes in [true, false] {
        let mut f = Flight::new(w, &ARMED);
        f.app.fleet.hold = 2;
        f.begin(Place::Live);
        f.starved(3075, 1000, 0);
        assert_eq!((f.app.place, f.app.sel), (Place::Stop, 0));
        for key in if yes { [Key::Right, Key::Ok] } else { [Key::Right, Key::Back] } {
            f.app.now += 1500;
            f.speak();
            f.app.key_down(key);
            f.round();
        }
        assert_eq!((f.goes_on(), f.app.place), (!yes, if yes { Place::Home } else { Place::Live }), "yes: {yes}");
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
        let mut f = Flight::new(w, &ARMED);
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

/// The picture has gone. As long as the radio says "armed" it is asked; when that got old it is not known, and nothing is asked
pub fn armed_until_the_picture_went(w: &World) {
    const GONE: [Situation; 2] = [
        of("gone", "video=0\nsignal=0\n", Word::RadioOld, Held::Stops, Air::Nothing),
        of("weak", "video=0\nsignal=1\n", Word::RadioOld, Held::Stops, Air::Nothing),
    ];
    const STILL: Situation = of("gone, and armed", "video=0\nsignal=0\n", Word::Radio, Held::Asks, Air::Nothing);
    for (says, there) in [(&GONE[0], Place::Home), (&GONE[1], Place::Home), (&ARMED, Place::Stop), (&STILL, Place::Stop)] {
        let mut f = Flight::new(w, &ARMED);
        f.begin(Place::Live);
        f.rounds(2000);
        f.says = says;
        f.speak();
        f.rounds(2000);
        f.back_for(2100, 30);
        assert_eq!((f.app.place, f.goes_on()), (there, there == Place::Stop), "{}", says.is);
    }
}

/// Right over the picture: their panel never takes the radio from a receiver that runs, whatever it receives, and whoever looks
/// at it for how long.
pub fn the_channels(w: &World) {
    for says in &SITUATIONS {
        let mut f = Flight::new(w, says);
        f.begin(Place::Live);
        let was = w.want();
        f.app.open_bar(Key::Right);
        f.rounds(3000);
        assert_eq!((f.app.place, w.want()), (Place::Bar, was.clone()), "{}", says.is);
        // over all channels, nothing pressed
        for key in [Key::Up, Key::Left, Key::Down, Key::Right] {
            f.app.bar_key(key);
            f.rounds(1500);
        }
        assert_eq!((f.app.place, w.want()), (Place::Bar, was.clone()), "{}: somebody moves in it", says.is);
        f.rounds(20_000);
        assert_eq!(w.want(), was, "{}: left open", says.is);
        assert_ne!(f.app.place, Place::Channel, "{}", says.is);
    }
}

/// The same with fpvOS, for which Analog would have to scan: with a picture, without one, and for long. It is not asked to listen beside
/// its picture: it transmits, and would have to know
pub fn the_channels_of_fpvos(w: &World) {
    let craft = Craft { source: Source::Fpvos, channel: "CH 15".into(), ..Craft::default() };
    for says in ["video=1\nsignal=3\n", "video=0\nsignal=0\n", "video=0\nsignal=0\narmed=0\n"] {
        let (mut app, _lock) = w.receives(w.fresh(Air::Nothing), craft.clone(), "fpvos", "run/fpvos/view.lock");
        let was = w.want();
        assert!(was.contains("source=fpvos\n") && !was.contains("channel=scan"), "{was}");
        app.open_bar(Key::Right);
        for key in [Key::Up, Key::Left, Key::Down, Key::Right] {
            app.screen = Screen::unseen(c"home");
            for _ in 0..30 {
                w.put("run/radio/status", &format!("source=fpvos\nchannel=CH 15\n{says}at={}\n", app.now));
                later(&mut app, STEP_MS);
                app.beside_step();
            }
            app.bar_key(key);
        }
        assert_eq!((app.place, w.want()), (Place::Bar, was), "{says}");
        assert!(!w.0.join("run/radio/beside").exists(), "asked to listen");
    }
}

/// The receiver may listen on the other channels while their panel is open, and only then: closing it takes the word back at once,
/// and it is not said while a DJI drone is there, lost, armed or not known
pub fn beside_the_picture(w: &World) {
    let word = || fs::read_to_string(w.0.join("run/radio/beside")).is_ok();
    for (air, may) in [(Air::Nothing, true), (Air::NobodyKnows, false), (Air::StateUnknown, false), (Air::Lost, false), (Air::Armed, false)] {
        for says in [&NOTHING, &A_PICTURE] {
            let mut f = Flight::new(w, says);
            f.begin(Place::Live);
            w.air(air);
            let round = |f: &mut Flight| {
                f.round();
                f.app.beside_step();
            };
            round(&mut f);
            assert!(!word(), "{air:?}, {}: no panel is open", says.is);
            f.app.open_bar(Key::Right);
            f.app.screen = Screen::unseen(c"home");
            f.app.beside_step();
            assert_eq!(word(), may, "{air:?}, {}", says.is);
            assert!(w.want().contains("channel=R5\n"), "{air:?}, {}: {}", says.is, w.want());
            // another panel, or none
            f.app.key(Key::Back);
            f.app.beside_step();
            assert!(!word(), "{air:?}, {}: closed", says.is);
        }
    }
}

/// Backpack says "armed" with the panel open: the word is taken back in that very round. It does not wait until it would be said again,
/// nor for Auto-record's next look
pub fn home_as_soon_as_it_is_armed(w: &World) {
    let word = || fs::read_to_string(w.0.join("run/radio/beside")).is_ok();
    let mut f = Flight::new(w, &A_PICTURE);
    f.begin(Place::Live);
    w.air(Air::Nothing);
    f.radio_says(0, 0);
    f.app.look_at_backpack();
    f.app.open_bar(Key::Right);
    f.app.screen = Screen::unseen(c"home");
    for (armed, age, stays) in [(0, 0, true), (1, 11_000, true), (1, 0, false)] {
        // written this moment, so it is not due
        f.app.beside.say(&w.0, false, tg::now()).unwrap();
        f.app.beside_step();
        assert!(word(), "{armed} {age}");
        f.app.now = tg::now();
        f.radio_says(armed, age);
        f.app.beside_step();
        assert_eq!((word(), f.app.beside.armed), (stays, !stays), "{armed} {age}");
    }
    assert!(w.0.join("run/radio/beside.armed").exists());
    // and it stays away until Backpack says otherwise
    f.app.beside_step();
    assert!(!word());
    f.radio_says(0, 0);
    f.app.look_at_backpack();
    f.app.beside_step();
    assert!(word() && !f.app.beside.armed);
    f.w.away("run/radio/backpack.arm");
    f.app.look_at_backpack();
    f.app.key(Key::Back);
    f.app.beside_step();
    assert!(!word());
}

/// The receiver's own drone is armed: all antennas stay on the picture, the panel says why, and the scan goes on after it
pub fn not_while_armed(w: &World) {
    let word = || fs::read_to_string(w.0.join("run/radio/beside")).is_ok();
    let disarmed = || fs::read_to_string(w.0.join("run/radio/beside")).is_ok_and(|text| text.contains("\ndisarmed=1\n"));
    let flown = |says: &str, backpack| {
        let mut f = Flight::new(w, &A_PICTURE);
        f.begin(Place::Live);
        w.air(Air::Nothing);
        f.app.open_bar(Key::Right);
        f.app.screen = Screen::unseen(c"home");
        f.app.beside_step();
        assert!(word() && !disarmed() && !f.app.beside.armed);
        // it is armed with the panel open: the word is taken back when it would be said again
        f.app.receive.said = Said::parse(says);
        f.app.receive.armed.backpack = backpack;
        std::thread::sleep(std::time::Duration::from_millis(450));
        f.app.beside_step();
        let says = f.app.with_bar(false, |f, _| f.levels.say.clone());
        // Analog's scan is off as delivered: nothing of it is said
        assert_eq!((word(), &*says), (!f.app.beside.armed, ""));
        // what is not known is not disarmed
        assert!(!disarmed());
        let armed = f.app.beside.armed;
        // and on, as soon as it is disarmed: that is said only out of a word of Backpack's of this second
        for (armed, age, says) in [(0, 3_000, false), (0, 0, true), (0, 1_100, false), (0, 0, true), (1, 0, false), (0, 100, true)] {
            f.app.receive.armed.backpack = Backpack::On(Some(false));
            std::thread::sleep(std::time::Duration::from_millis(450));
            f.app.now = tg::now();
            f.radio_says(armed, age);
            f.app.beside_step();
            let flies = armed == 1;
            assert_eq!((word(), disarmed(), f.app.beside.armed), (!flies, says, flies), "{armed} {age}");
        }
        // and the armed one, with the panel closed too
        for (armed, says) in [(1, true), (0, false), (1, true)] {
            f.radio_says(armed, 0);
            f.app.look_at_backpack();
            assert_eq!(w.0.join("run/radio/beside.armed").exists(), says);
        }
        f.w.away("run/radio/backpack.arm");
        f.app.look_at_backpack();
        assert!(!w.0.join("run/radio/beside.armed").exists(), "not known is not armed");
        f.app.key(Key::Back);
        f.app.beside_step();
        assert!(!word());
        armed
    };
    assert!(flown("video=1\n", Backpack::On(Some(true))));
    // nobody knows: the receiver guards its picture itself
    assert!(!flown("video=1\n", Backpack::On(None)));
    assert!(!flown("video=1\narmed=1\n", Backpack::Off));
}

/// Home stands still with the panel open. Linux keeps the first calls, "disarmed", and refuses the "armed" ones: those that waited are no
/// news of now
pub fn home_stood_still(w: &World) {
    w.put("data/home/radios", &format!("radio=1|0|{}\n", "5a".repeat(32)));
    let mut f = Flight::new(w, &A_PICTURE);
    f.begin(Place::Live);
    w.air(Air::Nothing);
    let wait = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
    let says = || fs::read_to_string(w.0.join("run/radio/beside")).unwrap_or_default().contains("\ndisarmed=1\n");
    // in the order of run()
    let round = |f: &mut Flight| {
        f.app.now = tg::now();
        f.app.beside_step();
        f.app.calls_tick();
        f.app.look_at_backpack();
    };
    let mut n = 100;
    let mut call = |is_armed: bool| {
        n += 1;
        super::calls::send(w, &super::calls::made(n, if is_armed { 3 } else { 1 }, "whoop"))
    };
    round(&mut f);
    // it is believed only after it has said "armed" once
    assert!(call(true));
    round(&mut f);
    f.app.open_bar(Key::Right);
    f.app.screen = Screen::unseen(c"home");
    let on_the_ground = |f: &mut Flight, call: &mut dyn FnMut(bool) -> bool| {
        for _ in 0..4 {
            wait(200);
            assert!(call(false));
            round(f);
        }
        wait(220);
        round(f);
        assert!(says());
    };
    on_the_ground(&mut f, &mut call);
    // more than a second passes, and it is armed
    let waiting = (0..2000).take_while(|_| call(false)).count();
    assert!(waiting < 2000, "the queue has an end");
    wait(2500);
    assert!((0..3).all(|_| !call(true)), "refused");
    // how many wait is the computer's setting (max_dgram_qlen): all of them are read before new ones count
    for _ in 0..waiting / crate::calls::AT_ONCE + 2 {
        round(&mut f);
        assert!(!says() && !f.app.is_surely_disarmed(tg::now()));
        wait(50);
    }
    // and on, with what comes now
    on_the_ground(&mut f, &mut call);
    w.away("data/home/radios");
    w.away("run/radio/beside.armed");
}

/// Back from the web page, over the picture: a guest's is let through unless DJI's link says no, or the drone is surely armed
pub(super) fn from_the_page(w: &World) {
    known::from_the_page_always(w);
    known::only_with_the_yes(w);
    known::not_by_a_guest(w);
    known::not_by_the_wearers_yes(w);
    known::not_for_long_in_flight(w);
    known::the_wearer_as_before(w);
    let back = |app: &mut App| {
        let answer = super::web::ask(w, app, "change\nkeys\n7\n1\nback");
        super::web::ask(w, app, "change\nkeys\n7\n2\n");
        answer.contains("\"off\":\"\"")
    };
    for says in &SITUATIONS {
        let mut f = Flight::new(w, says);
        f.begin(Place::Live);
        let is_free = back(&mut f.app);
        f.rounds(200);
        let counts = says.air == Air::Nothing && says.word != Word::Radio;
        assert_eq!(is_free, counts, "{}", says.is);
        assert_eq!(f.app.place, if counts { Place::Home } else { Place::Live }, "{}", says.is);
        assert!(f.goes_on(), "{}: the receiver was stopped", says.is);
    }
    // the mouse on a picture is one button, OK: held for long it does not stop the receiver, as Back would
    for (page, is_pressed) in [(0, true), (1, false)] {
        let mut f = Flight::new(w, &NOTHING);
        f.begin(Place::Live);
        let mut asks = 0;
        f.app.spots_step(None);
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
}
