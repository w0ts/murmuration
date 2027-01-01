//! Who is logged in, or on the cable, ends a receiver from the web page: always, with the goggles' own question before it.

use super::super::remote::{rounds, Page};
use super::*;

/// Beside Analog, whatever is known of drones
const AIRS: [Air; 6] = [Air::Nothing, Air::Armed, Air::ArmedUnknown, Air::StateUnknown, Air::NobodyKnows, Air::Lost];
const SAYS: [(&str, &str, Word, Held); 3] =
    [("armed not told", "", Word::Now, Held::Stops), ("armed", "", Word::Radio, Held::Asks), ("disarmed", "armed=0\n", Word::Now, Held::Stops)];

/// Back is held on the page for so long, and let go
fn hold_back(f: &mut Flight, page: &mut Page, ms: i64) {
    for _ in 0..ms / 200 {
        page.says(f.w, &mut f.app, "back");
        f.rounds(200);
    }
    page.says(f.w, &mut f.app, "");
    // what comes over the picture is on the screen now, and hears of it as Home does
    if f.app.screen.is_some() {
        rounds(&mut f.app, 2);
    }
    f.rounds(100);
}

fn stops(w: &World, says: &Situation) {
    let how = format!("{}, {:?}", says.is, says.air);
    let mut f = Flight::new(w, says);
    let mut page = Page::default();
    f.begin(Place::Live);
    hold_back(&mut f, &mut page, 3000);
    let asks = f.app.place == Place::Stop;
    assert!(asks || !f.goes_on(), "{how}: neither a question nor stopped, on {:?}: {}", f.app.place, f.app.notice);
    // only when something says that it is armed it is asked, and Cancel comes first
    let is_calm = says.held == Held::Stops && matches!(says.air, Air::Nothing | Air::NobodyKnows | Air::StateUnknown | Air::Lost);
    assert!(if is_calm { !asks } else { asks && f.app.sel == 0 }, "{how}: asked: {asks}");
    // and it says why
    let why = f.app.receive.why_it_asks(f.app.says_armed(), f.app.now);
    assert!(!asks || why == "Drone armed", "{how}: {why:?}");
    // the page takes its time
    f.rounds(3000);
    // where nobody tells of DJI's drone there is one more
    for _ in 0..2 {
        if matches!(f.app.place, Place::Stop | Place::Ground) {
            page.tap(w, &mut f.app, "right");
            page.tap(w, &mut f.app, "ok");
            rounds(&mut f.app, 20);
        }
    }
    assert!(!f.goes_on(), "{how}: it goes on, on {:?}: {}", f.app.place, f.app.notice);
}

pub fn from_the_page_always(w: &World) {
    SITUATIONS.iter().for_each(|says| stops(w, says));
    for air in AIRS {
        for (is, armed, word, held) in SAYS {
            let text = format!("video=1\nsignal=3\n{armed}");
            stops(w, &Situation { is, says: String::leak(text), word, held, air });
        }
    }
}

/// Cancel, and Back, keep it: nothing is ended without the Yes
pub fn only_with_the_yes(w: &World) {
    for air in AIRS {
        for keys in [&["ok"][..], &["back"], &["right", "left", "ok"]] {
            let says = Situation { air, ..ARMED };
            let mut f = Flight::new(w, &says);
            let mut page = Page::default();
            f.begin(Place::Live);
            hold_back(&mut f, &mut page, 3000);
            assert_eq!(f.app.place, Place::Stop, "{air:?}");
            // Back right after it was held is still part of that
            f.rounds(3000);
            keys.iter().for_each(|key| page.tap(w, &mut f.app, key));
            f.rounds(3000);
            assert!(f.goes_on() && f.app.place == Place::Live, "{air:?}, {keys:?}: on {:?}", f.app.place);
        }
    }
}

/// The page has opened the question over an armed drone's picture
fn asked<'a>(w: &'a World, says: &'a Situation, page: &mut Page) -> Flight<'a> {
    let mut f = Flight::new(w, says);
    f.begin(Place::Live);
    hold_back(&mut f, page, 3000);
    assert_eq!(f.app.place, Place::Stop, "{}, {:?}", says.is, says.air);
    f
}

const FLIES: [Situation; 2] = [Situation { air: Air::Armed, ..A_PICTURE }, ARMED];

/// With DJI's drone armed the wearer's OK has not the right of the page that has asked. Of our own receiver's drone he is asked himself
pub fn not_by_the_wearers_yes(w: &World) {
    for says in &FLIES[..1] {
        let mut page = Page::default();
        let mut f = asked(w, says, &mut page);
        f.rounds(3000);
        for key in [Key::Right, Key::Ok] {
            f.app.wearer_presses();
            f.app.key(key);
            f.rounds(200);
        }
        f.rounds(3000);
        assert!(f.goes_on() && f.app.place == Place::Live, "{}, {:?}: on {:?}", says.is, says.air, f.app.place);
        // and the page's own still does, right after it
        hold_back(&mut f, &mut page, 3000);
        f.rounds(3000);
        page.tap(w, &mut f.app, "right");
        page.tap(w, &mut f.app, "ok");
        rounds(&mut f.app, 20);
        assert!(!f.goes_on(), "{}, {:?}: on {:?}: {}", says.is, says.air, f.app.place, f.app.notice);
    }
}

/// It does not stay over the picture of who flies: 10 s after the last press it goes, and the receiver goes on
pub fn not_for_long_in_flight(w: &World) {
    for says in &FLIES {
        let mut page = Page::default();
        let mut f = asked(w, says, &mut page);
        f.rounds(6000);
        page.tap(w, &mut f.app, "right");
        f.rounds(8000);
        assert_eq!(f.app.place, Place::Stop, "{}, {:?}", says.is, says.air);
        f.rounds(3000);
        assert!(f.goes_on() && f.app.place == Place::Live, "{}, {:?}: on {:?}", says.is, says.air, f.app.place);
    }
    // disarmed since: it waits
    const LANDED: Situation = Situation { is: "landed", says: "video=1\nsignal=3\narmed=0\n", word: Word::Now, held: Held::Stops, air: Air::Nothing };
    let mut f = asked(w, &ARMED, &mut Page::default());
    f.says = &LANDED;
    f.speak();
    f.rounds(30_000);
    assert!(f.goes_on() && f.app.place == Place::Stop, "on {:?}", f.app.place);
}

/// A guest: not with a DJI drone about, or where nobody tells of one, nor while the drone is surely armed
pub fn not_by_a_guest(w: &World) {
    for says in AIRS.into_iter().map(|air| if air == Air::Nothing { ARMED } else { Situation { air, ..A_PICTURE } }) {
        let air = says.air;
        let mut f = Flight::new(w, &says);
        let mut page = Page { is_guest: true, ..Page::default() };
        f.begin(Place::Live);
        assert!(page.says(w, &mut f.app, "back").contains("drone"), "{air:?}");
        hold_back(&mut f, &mut page, 3000);
        assert!(f.goes_on() && f.app.place == Place::Live, "{air:?}: on {:?}", f.app.place);
    }
}

/// The wearer's own Back is as it was: with a DJI drone armed it ends nothing, also right after a press of the page
pub fn the_wearer_as_before(w: &World) {
    let says = Situation { air: Air::Armed, ..A_PICTURE };
    let mut f = Flight::new(w, &says);
    let mut page = Page::default();
    f.begin(Place::Live);
    page.says(w, &mut f.app, "up");
    page.says(w, &mut f.app, "");
    f.rounds(2000);
    f.app.go(Place::Live, 0);
    f.rounds(200);
    f.back_for(4000, 30);
    f.rounds(500);
    assert!(f.goes_on() && f.app.place != Place::Stop, "on {:?}", f.app.place);
}
