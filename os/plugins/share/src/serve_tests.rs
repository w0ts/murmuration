//! The others as they ask, over the real socket.

use std::sync::atomic::{AtomicU32, Ordering};

use tg_sys::mdc::{Buffer, Receive, Service, What};

use super::*;
use crate::client::{is_late, Share, NOT_THERE};
use crate::reel::CHANNEL;
use crate::rules::{NEEDS_PASSWORD, OFF};
use crate::source;
use crate::testing::{until, Goggles, Studio, SOON};

const WORD: &str = "abcdefghjkmn";
const FEED_WORD: &str = "nmkjhgfedcba";

struct Bench {
    server: Option<Server>,
    share: Share,
    studio: Arc<Studio>,
    g: Goggles,
}

fn set(mode: Mode, as_before: bool) -> Set {
    Set {
        rules: Rules {
            view: mode,
            feed: mode,
            as_before,
        },
        view: Ticket {
            word: WORD.into(),
            link: 7,
            address: format!("http://attic.local/live/{WORD}.mp4"),
        },
        feed: Ticket {
            word: FEED_WORD.into(),
            link: 8,
            address: String::new(),
        },
    }
}

impl Bench {
    fn new(name: &str, mode: Mode) -> Self {
        let (g, studio) = (Goggles::new(name), Arc::new(Studio::default()));
        fs::create_dir_all(g.root().join("run/share")).unwrap();
        let own = g.root().join("run/airdrop");
        let config = Config {
            idle: Duration::from_millis(600),
            lingers: Duration::from_millis(200),
            rests: Duration::from_millis(300),
            ..Config::usual(
                g.root().join("run/share").join(crate::SOCKET),
                g.root().into(),
                studio.clone(),
                LOOK,
            )
        };
        Bench {
            server: Some(Server::start(config, set(mode, false)).unwrap()),
            share: Share::beside(&own),
            studio,
            g,
        }
    }
    fn set(&self, mode: Mode, as_before: bool) {
        self.server.as_ref().unwrap().set(set(mode, as_before));
    }
    fn watch(&self, who: Who) -> Result<Viewer, String> {
        self.see(who, Picture::View)
    }
    fn see(&self, who: Who, picture: Picture) -> Result<Viewer, String> {
        let seen = Arc::new(Seen::default());
        let mut service = self.share.view(who, picture).connect(seen.clone())?;
        service.receive(&CHANNEL)?;
        Ok(Viewer { seen, service })
    }
}

#[derive(Default)]
struct Seen {
    all: Mutex<Vec<(Vec<u8>, bool)>>,
    died: AtomicU32,
}

struct Viewer {
    seen: Arc<Seen>,
    service: Box<dyn Service>,
}

impl Viewer {
    fn has(&self, data: &[u8]) -> bool {
        self.seen.all.lock().unwrap().iter().any(|(d, _)| d == data)
    }
    fn gets(&self, data: &[u8]) {
        until("the picture", || self.has(data));
    }
    fn ends(&self) -> String {
        until("over", || self.seen.died.load(Ordering::Relaxed) == 1);
        self.service.why().unwrap()
    }
}

impl Receive for Seen {
    fn came(&self, buffer: &dyn Buffer) {
        let What::Encoded {
            len,
            extra_at,
            extra_len,
        } = buffer.what()
        else {
            panic!("no video");
        };
        let mut data = vec![0; len as usize];
        let mut extra = vec![0; extra_len as usize];
        buffer.open(&mut |memory| {
            assert!(memory.read(0, &mut data) && memory.read(extra_at as usize, &mut extra));
            assert!(!memory.read(extra_at as usize, &mut vec![0; extra_len as usize + 1]));
        });
        let is_key = extra == crate::testing::KEY;
        self.all.lock().unwrap().push((data, is_key));
    }
    fn died(&self) {
        self.died.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn many_watch_and_it_is_read_once() {
    let b = Bench::new("many", Mode::Password);
    let one = b.watch(Who::Page).unwrap();
    b.studio.key(b"one");
    b.studio.next(b"two");
    one.gets(b"two");
    // from the last key picture on, at once
    let others: Vec<_> = (0..5).map(|_| b.watch(Who::PcUsb).unwrap()).collect();
    for viewer in &others {
        viewer.gets(b"two");
        assert!(viewer.seen.all.lock().unwrap()[0].1, "a key picture first");
    }
    b.studio.next(b"six");
    others.iter().chain([&one]).for_each(|v| v.gets(b"six"));
    assert_eq!(b.studio.begun.load(Ordering::Relaxed), 1);
    drop((one, others));
    until("nobody reads", || !b.studio.is_read());
    // and again
    let one = b.watch(Who::Page).unwrap();
    b.studio.key(b"new");
    one.gets(b"new");
}

#[test]
fn a_stuck_one_holds_up_nobody_and_goes() {
    let b = Bench::new("stuck", Mode::Password);
    let mut stuck = UnixStream::connect(b.g.root().join("run/share").join(crate::SOCKET)).unwrap();
    stuck.write_all(b"view page view\n").unwrap();
    stuck.set_read_timeout(Some(SOON)).unwrap();
    let good = b.watch(Who::Page).unwrap();
    let begun = Instant::now();
    let mut n = 0u32;
    while begun.elapsed() < Duration::from_millis(1500) {
        n += 1;
        let data = [&n.to_le_bytes()[..], &[1; 60_000]].concat();
        let sent = Instant::now();
        if n % 10 == 1 {
            b.studio.key(&data)
        } else {
            b.studio.next(&data)
        }
        good.gets(&data);
        assert!(sent.elapsed() < Duration::from_millis(500));
        std::thread::sleep(Duration::from_millis(10));
    }
    // what it had is all that it gets
    let mut all = vec![];
    let _ = stuck.read_to_end(&mut all);
    assert!(all.len() < 2 << 20, "{}", all.len());
}

#[test]
fn each_setting_counts_at_once() {
    let b = Bench::new("rules", Mode::Off);
    let refused = |who| b.watch(who).err().unwrap();
    assert_eq!(
        (refused(Who::Page), refused(Who::PcUsb), refused(Who::Tv)),
        (OFF.into(), OFF.into(), OFF.into())
    );
    let rights = b.share.rights().unwrap();
    assert!(
        rights.opens(WORD.as_bytes()).is_none() && rights.view.address.is_empty(),
        "off is off for the link, too"
    );
    b.set(Mode::Open, false);
    let (page, pc) = (b.watch(Who::Page).unwrap(), b.watch(Who::Pc).unwrap());
    b.studio.key(b"one");
    page.gets(b"one");
    pc.gets(b"one");
    b.set(Mode::Password, false);
    assert_eq!(pc.ends(), NEEDS_PASSWORD);
    b.studio.next(b"two");
    page.gets(b"two");
    assert!(!pc.has(b"two"));
    b.set(Mode::Off, false);
    assert_eq!(page.ends(), OFF);
    until("nobody reads", || !b.studio.is_read());
}

#[test]
fn nothing_with_a_dji_drone() {
    let b = Bench::new("air", Mode::Open);
    let page = b.watch(Who::Page).unwrap();
    b.g.dji("linked=1\narmed=0\nlost=0\nlosses=1");
    assert_eq!(page.ends(), "DJI drone connected");
    assert_eq!(b.watch(Who::Pc).err().unwrap(), "DJI drone connected");
    assert_eq!(b.share.rights().unwrap().view.why, "DJI drone connected");
    // it comes in without any password, so it does not get the camera of a flight either
    let camera = |who| b.share.may(who, false);
    assert_eq!(camera(Who::Pc), Err("DJI drone connected".into()));
    assert!(camera(Who::PcUsb).is_ok() && camera(Who::PcTrusted).is_ok());
    // nobody has chosen on these goggles yet: PC and TV get what they got
    b.set(Mode::Password, true);
    let (pc, tv) = (b.watch(Who::Pc).unwrap(), b.watch(Who::Tv).unwrap());
    b.studio.key(b"one");
    pc.gets(b"one");
    tv.gets(b"one");
    assert!(b.watch(Who::Page).is_err());
    b.set(Mode::Password, false);
    assert_eq!(
        (pc.ends(), tv.ends()),
        (NEEDS_PASSWORD.into(), "DJI drone connected".into())
    );
}

#[test]
fn login_data_is_seen_by_nobody() {
    let b = Bench::new("secret", Mode::Open);
    b.set(Mode::Open, true);
    let all = [Who::Page, Who::Pc, Who::Tv].map(|who| b.watch(who).unwrap());
    b.studio.key(b"before");
    all.iter().for_each(|v| v.gets(b"before"));
    b.g.secret(true);
    b.studio.next(b"password");
    b.studio.key(b"password");
    let late = b.watch(Who::Page).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    b.g.secret(false);
    // it needs what nobody got
    b.studio.next(b"useless");
    std::thread::sleep(Duration::from_millis(100));
    b.studio.key(b"after");
    for viewer in all.iter().chain([&late]) {
        viewer.gets(b"after");
        assert!(!viewer.has(b"password") && !viewer.has(b"useless"));
    }
}

#[test]
fn the_link() {
    let b = Bench::new("word", Mode::Password);
    let rights = b.share.rights().unwrap();
    assert_eq!(rights.opens(WORD.as_bytes()), Some(Picture::View));
    assert_eq!(rights.opens(FEED_WORD.as_bytes()), Some(Picture::Feed));
    for wrong in [
        "",
        "abcdefghjkm",
        "abcdefghjkmnn",
        "abcdefghjkmp",
        "x\nview page",
    ] {
        assert_eq!(rights.opens(wrong.as_bytes()), None, "{wrong}");
    }
    assert_eq!(
        rights.view.address,
        format!("http://attic.local/live/{WORD}.mp4")
    );
    assert!(rights.view.is_there() && rights.view.mode == Mode::Password && rights.view.link == 7);
    b.server.as_ref().unwrap().set(Set {
        view: Ticket::default(),
        ..set(Mode::Password, false)
    });
    let rights = b.share.rights().unwrap();
    assert!(rights.opens(b"").is_none() && rights.opens(WORD.as_bytes()).is_none());
    assert!(rights.view.address.is_empty());
}

/// Only what it says about the web page.
struct Webs<'a>(&'a Receiver<Event>);

impl Webs<'_> {
    fn recv_timeout(&self, longest: Duration) -> Result<Event, mpsc::RecvTimeoutError> {
        loop {
            match self.0.recv_timeout(longest)? {
                Event::Now(_) | Event::Feed(_) => {}
                event => return Ok(event),
            }
        }
    }
    fn try_recv(&self) -> Result<Event, mpsc::RecvTimeoutError> {
        self.recv_timeout(Duration::ZERO)
    }
}

#[test]
fn it_knows_whether_the_web_page_is_there() {
    let b = Bench::new("web", Mode::Password);
    let events = Webs(&b.server.as_ref().unwrap().events);
    let there = b.share.serves(80).unwrap();
    assert_eq!(events.recv_timeout(SOON), Ok(Event::Web(Some(80))));
    // for as long as it likes
    std::thread::sleep(Duration::from_millis(700));
    assert!(events.try_recv().is_err());
    drop(there);
    assert_eq!(events.recv_timeout(SOON), Ok(Event::Web(None)));
    // a new one comes before the end of the old one is seen
    for _ in 0..20 {
        let old = b.share.serves(80).unwrap();
        let new = b.share.serves(81).unwrap();
        drop(old);
        std::thread::sleep(Duration::from_millis(5));
        drop(new);
    }
    let last = std::iter::from_fn(|| events.recv_timeout(Duration::from_millis(300)).ok());
    assert_eq!(last.last(), Some(Event::Web(None)));
}

/// The file that says what DJI's link has gives its text only after a while, each time.
#[test]
fn a_slow_check_makes_no_gap_and_without_an_answer_it_ends() {
    let b = Bench::new("slow", Mode::Open);
    let viewers = [Who::Page, Who::Pc, Who::PcUsb].map(|who| b.watch(who).unwrap());
    let slow = b.g.slow_dji(Duration::from_millis(80));
    let mut longest = Duration::ZERO;
    let begun = Instant::now();
    for n in 0u32.. {
        let data = [&n.to_le_bytes()[..], &[1; 57_000]].concat();
        let sent = Instant::now();
        if n % 30 == 0 {
            b.studio.key(&data)
        } else {
            b.studio.next(&data)
        }
        viewers.iter().for_each(|v| v.gets(&data));
        longest = longest.max(sent.elapsed());
        std::thread::sleep(Duration::from_millis(20));
        if begun.elapsed() > Duration::from_secs(3) {
            break;
        }
    }
    assert!(slow.answers() > 10, "{}", slow.answers());
    assert!(longest < Duration::from_millis(100), "{longest:?}");
    // now it never answers
    slow.hangs();
    let begun = Instant::now();
    assert_eq!(viewers[0].ends(), NOT_THERE);
    assert!(begun.elapsed() < Duration::from_secs(3));
}

#[test]
fn without_it_nobody_sees_anything() {
    let mut b = Bench::new("gone", Mode::Open);
    let page = b.watch(Who::Page).unwrap();
    b.server = None;
    assert_eq!(page.ends(), NOT_THERE);
    assert!(b.share.rights().is_err_and(|e| !is_late(&e)));
    assert_eq!(b.watch(Who::PcUsb).err().unwrap(), NOT_THERE);
    assert!(b.share.may(Who::PcUsb, false).is_err());
}

#[test]
fn when_djis_service_ends_they_hear_why_and_may_come_again() {
    let b = Bench::new("dji", Mode::Password);
    let page = b.watch(Who::Page).unwrap();
    b.studio.key(b"one");
    b.studio.end();
    assert_eq!(page.ends(), "DJI video service stopped");
    until("again", || b.watch(Who::Page).is_ok());
}

#[test]
fn nonsense_gets_a_no() {
    let b = Bench::new("nonsense", Mode::Open);
    let socket = b.g.root().join("run/share").join(crate::SOCKET);
    for (line, said) in [
        ("\n", "no\n"),
        ("view\n", "no\n"),
        ("view nobody\n", "no\n"),
        ("view page\n", "no\n"),
        ("view page nothing\n", "no\n"),
        ("web x\n", "no\n"),
        ("may pc camera\n", "yes\n"),
    ] {
        let mut stream = UnixStream::connect(&socket).unwrap();
        stream.write_all(line.as_bytes()).unwrap();
        let mut got = String::new();
        stream.read_to_string(&mut got).unwrap();
        assert_eq!(got, said, "{line:?}");
    }
    let mut stream = UnixStream::connect(&socket).unwrap();
    stream.write_all(&[b'x'; 500]).unwrap();
    let mut got = vec![];
    let _ = stream.read_to_end(&mut got);
    assert!(got.is_empty());
}

#[test]
fn beside_a_receiver_only_the_pair_that_is_unlocked_also_while_it_is_armed() {
    let b = Bench::new("beside", Mode::Password);
    let page = b.watch(Who::Page).unwrap();
    b.studio.key(b"one");
    page.gets(b"one");
    b.g.receiver("analog", true);
    let locked = "Not tested beside Analog yet";
    assert_eq!(page.ends(), locked);
    let rights = b.share.rights().unwrap();
    assert_eq!((&*rights.view.why, &*rights.feed.why), (locked, locked));
    for who in [Who::Page, Who::PcUsb, Who::Tv] {
        assert_eq!(b.watch(who).err().unwrap(), locked);
    }
    until("nobody reads", || !b.studio.is_read());
    b.g.unlock("analog view");
    until("unlocked", || b.share.rights().unwrap().view.is_there());
    let (page, tv) = (b.watch(Who::Page).unwrap(), b.watch(Who::Tv).unwrap());
    b.g.write("data/tinkerglass/data/analog/flying", "");
    std::thread::sleep(Duration::from_millis(100));
    b.studio.key(b"two");
    page.gets(b"two");
    tv.gets(b"two");
    assert!(!b.share.rights().unwrap().feed.is_there());
    // it takes too much of the receiver
    b.g.state(30_000, 54);
    assert_eq!(page.ends(), "Paused: memory is low");
    b.g.state(60_000, 54);
    assert!(b.watch(Who::Page).is_err(), "not again at once");
    until("again", || b.watch(Who::Page).is_ok());
    // another receiver is another pair
    b.g.receiver("analog", false);
    b.g.receiver("fpvos", true);
    until("locked", || b.watch(Who::Page).is_err());
}

#[test]
fn the_feed_comes_from_its_own_program_and_gives_way() {
    let b = Bench::new("feed", Mode::Password);
    assert_eq!(b.see(Who::Page, Picture::Feed).unwrap().ends(), NOT_THERE);
    std::fs::create_dir_all(b.g.root().join("run/feed")).unwrap();
    let source = source::Source::listen(&b.g.root().join("run/feed")).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    let one = b.see(Who::Page, Picture::Feed).unwrap();
    until("asked", || source.is_watched());
    source.wants_key();
    source.picture(crate::testing::KEY, b"one");
    one.gets(b"one");
    let two = b.see(Who::PcUsb, Picture::Feed).unwrap();
    two.gets(b"one");
    until("a key picture is asked for", || source.wants_key());
    // login data is above it, never in it
    b.g.secret(true);
    source.picture(b"", b"two");
    two.gets(b"two");
    b.g.state(45_000, 54);
    until("less", || source.rate() == 15);
    b.g.state(60_000, 54);
    until("as before", || source.rate() == 30);
    // the whole view is another picture
    assert!(!b.studio.is_read());
    source.end("Receiver stopped");
    assert_eq!(
        (one.ends(), two.ends()),
        ("Receiver stopped".into(), "Receiver stopped".into())
    );
    source.ready();
    until("again", || b.see(Who::Page, Picture::Feed).is_ok());
    drop((one, two));
    until("nobody watches", || !source.is_watched());
}

/// Pictures of so many bytes, 50 a second.
fn runs(b: &Bench, bytes: usize, long: Duration) {
    let begun = Instant::now();
    for n in 0.. {
        let data = vec![1; bytes];
        if n % 25 == 0 {
            b.studio.key(&data)
        } else {
            b.studio.next(&data)
        }
        std::thread::sleep(Duration::from_millis(20));
        if begun.elapsed() >= long {
            return;
        }
    }
}

#[test]
fn all_copies_over_the_wifi_share_one_limit() {
    let b = Bench::new("limit", Mode::Open);
    let web = b.share.serves(80).unwrap();
    b.g.receiver("analog", true);
    b.g.unlock("analog view");
    let room = || b.share.rights().unwrap().room;
    until("beside", || room() == MOST_BESIDE);
    until("unlocked", || b.share.rights().unwrap().view.is_there());
    let (cable, tv) = (b.watch(Who::PcUsb).unwrap(), b.watch(Who::Tv).unwrap());
    // about 14 Mbit/s, as beside Analog's noise
    runs(&b, 40_000, Duration::from_millis(1300));
    assert!(
        (800_000..2_500_000).contains(&(MOST_BESIDE - room())),
        "{}",
        room()
    );
    assert_eq!(b.watch(Who::Pc).err().unwrap(), TOO_MUCH);
    drop(tv);
    until("free", || room() == MOST_BESIDE);
    // the web page's browsers have it
    assert!(web.uses(2_000_000));
    until("told", || {
        b.watch(Who::Tv).is_err_and(|why| why == TOO_MUCH)
    });
    assert!(web.uses(0));
    until("told", || b.watch(Who::Tv).is_ok());
    // one alone that is too much for it goes, and the cable's stays
    let tv = b.watch(Who::Tv).unwrap();
    runs(&b, 180_000, Duration::from_millis(1500));
    assert_eq!(tv.ends(), TOO_MUCH);
    assert_eq!(cable.seen.died.load(Ordering::Relaxed), 0);
}

/// From one look to the next.
const LOOK: Duration = Duration::from_millis(30);

#[test]
fn the_feed_is_asked_to_be_ready_before_somebody_watches() {
    let b = Bench::new("ahead", Mode::Password);
    std::fs::create_dir_all(b.g.root().join("run/feed")).unwrap();
    let source = source::Source::listen(&b.g.root().join("run/feed")).unwrap();
    until("it is asked", || source.ahead() > 0);
    assert!(!source.is_watched());
    // its own reason, before anybody has asked for the picture
    source.end("Starting: measures the receiver first");
    let says = |why: &str| b.share.rights().is_ok_and(|r| r.feed.why == why);
    until("why", || says("Starting: measures the receiver first"));
    source.ready();
    until("there is one", || says(""));
    // beside a receiver where it is locked no encoder may be opened
    b.g.receiver("analog", true);
    until("locked", || says("Not tested beside Analog yet"));
    // one that was on its way
    std::thread::sleep(LOOK * 3);
    let asked = source.ahead();
    std::thread::sleep(LOOK * 20);
    assert_eq!(source.ahead(), asked);
    b.g.unlock("analog feed");
    until("unlocked", || source.ahead() > asked);
    let one = b.see(Who::Page, Picture::Feed).unwrap();
    until("watched", || source.is_watched());
    let asked = source.ahead();
    std::thread::sleep(LOOK * 20);
    assert_eq!(source.ahead(), asked, "somebody watches");
    drop(one);
    // off: never
    b.set(Mode::Off, false);
    std::thread::sleep(LOOK * 3);
    let asked = source.ahead();
    std::thread::sleep(LOOK * 20);
    assert_eq!(source.ahead(), asked);
}

#[test]
fn nothing_is_left_of_it() {
    let mut b = Bench::new("left", Mode::Open);
    let viewer = b.watch(Who::PcUsb).unwrap();
    let socket = b.g.root().join("run/share").join(crate::SOCKET);
    assert!(socket.exists());
    b.server = None;
    assert!(!socket.exists() && !b.studio.is_read());
    drop(viewer);
}
