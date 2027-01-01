//! DJI's video made up, the other one over its real socket.

use std::fs;

use super::*;
use crate::reel::CHANNEL;
use crate::source;
use crate::testing::{until, Goggles, Studio, KEY};

const OPEN: &str = include_str!("../../panel/testdata/camera-open.txt");
const SHUT: &str = include_str!("../../panel/testdata/camera-shut.txt");

#[derive(Default)]
struct Got {
    all: Mutex<Vec<(bool, Vec<u8>)>>,
    ended: Mutex<bool>,
}

impl Got {
    fn all(&self) -> Vec<(bool, Vec<u8>)> {
        self.all.lock().unwrap().clone()
    }
    fn has(&self, data: &[u8]) -> bool {
        self.all().iter().any(|(_, one)| one == data)
    }
    fn is_ended(&self) -> bool {
        *self.ended.lock().unwrap()
    }
}

impl Receive for Got {
    fn came(&self, buffer: &dyn Buffer) {
        let What::Encoded { len, .. } = buffer.what() else {
            panic!("no video");
        };
        let mut data = vec![0; len as usize];
        assert!(buffer.open(&mut |memory| assert!(memory.read(0, &mut data))));
        self.all.lock().unwrap().push((is_key(buffer), data));
    }
    fn died(&self) {
        *self.ended.lock().unwrap() = true;
    }
}

struct Bench {
    service: Option<Box<dyn Service>>,
    got: Arc<Got>,
    dji: Arc<Studio>,
    room: Option<source::Source>,
    may: Arc<AtomicBool>,
    lack: Arc<Lack>,
    g: Goggles,
}

impl Bench {
    fn new(name: &str, list: &str, has_room: bool) -> Self {
        let g = Goggles::new(name);
        fs::create_dir_all(g.root().join("run/feed")).unwrap();
        g.write("proc/display/plane", list);
        let room =
            has_room.then(|| source::Source::listen_room(&g.root().join("run/feed")).unwrap());
        let (dji, got) = (Arc::new(Studio::default()), Arc::new(Got::default()));
        let may = Arc::new(AtomicBool::new(true));
        let lack = Arc::new(Lack::default());
        let switch = Switch::new(
            dji.clone(),
            &g.root().join("run/share"),
            g.root(),
            (may.clone(), lack.clone()),
        );
        let mut service = switch.connect(got.clone()).unwrap();
        service.receive(&CHANNEL).unwrap();
        Bench {
            service: Some(service),
            got,
            dji,
            room,
            may,
            lack,
            g,
        }
    }
    fn list(&self, text: &str) {
        self.g.write("proc/display/new", text);
        let folder = self.g.root().join("proc/display");
        fs::rename(folder.join("new"), folder.join("plane")).unwrap();
    }
    fn room(&self) -> &source::Source {
        self.room.as_ref().unwrap()
    }
    fn sees(&self, data: &[u8]) {
        until("seen", || self.got.has(data));
    }
}

#[test]
fn the_cameras_open_and_close_and_the_viewer_sees_one_row_of_pictures() {
    let b = Bench::new("sw-both", SHUT, true);
    b.dji.key(b"dji key");
    b.dji.next(b"dji next");
    std::thread::sleep(SILENT * 2);
    assert!(!b.room().is_watched(), "a still moment opens no encoder");
    b.list(OPEN);
    until("the other one asked", || b.room().is_watched());
    b.room().picture(KEY, b"room key");
    b.room().picture(&[], b"room next");
    b.sees(b"room next");
    // they close: the encoder is DJI's again before its first picture
    b.list(SHUT);
    until("the other one let go", || !b.room().is_watched());
    b.dji.next(b"of no use without its key picture");
    b.dji.key(b"dji again");
    b.dji.next(b"dji goes on");
    b.sees(b"dji goes on");
    let wanted: Vec<(bool, Vec<u8>)> = [
        (true, "dji key"),
        (false, "dji next"),
        (true, "room key"),
        (false, "room next"),
        (true, "dji again"),
        (false, "dji goes on"),
    ]
    .map(|(is_key, data)| (is_key, data.into()))
    .into();
    assert_eq!(b.got.all(), wanted);
    assert!(!b.got.is_ended());
}

#[test]
fn who_comes_while_the_cameras_are_open_sees_them() {
    let b = Bench::new("sw-first", OPEN, true);
    until("the other one asked", || b.room().is_watched());
    b.room().picture(KEY, b"room key");
    b.sees(b"room key");
    // and nobody watches any more
    let mut b = b;
    b.service = None;
    until("the other one let go", || !b.room().is_watched());
    assert!(!b.dji.is_read());
}

#[test]
fn as_long_as_dji_makes_pictures_the_encoder_is_left_alone() {
    let b = Bench::new("sw-dji", OPEN, true);
    for _ in 0..40 {
        b.dji.key(b"dji");
        std::thread::sleep(Duration::from_millis(20));
        assert!(!b.room().is_watched());
    }
}

#[test]
fn one_that_ends_or_is_not_there_is_tried_again_and_the_viewer_stays() {
    let mut b = Bench::new("sw-again", OPEN, false);
    std::thread::sleep(Duration::from_millis(600));
    assert!(!b.got.is_ended());
    b.room = Some(source::Source::listen_room(&b.g.root().join("run/feed")).unwrap());
    until("the other one asked", || b.room().is_watched());
    b.room().picture(KEY, b"first");
    b.sees(b"first");
    b.room().end("Paused: memory is low");
    until("it let go", || !b.room().is_watched());
    until("told", || b.lack.why() == Some("Paused: memory is low"));
    b.room().ready();
    until("asked again", || b.room().is_watched());
    b.room().picture(KEY, b"second");
    b.sees(b"second");
    until("all is well", || b.lack.why().is_none());
    assert!(!b.got.is_ended());
}

#[test]
fn djis_end_counts_once_the_cameras_are_closed() {
    let b = Bench::new("sw-end", OPEN, true);
    until("the other one asked", || b.room().is_watched());
    b.dji.end();
    std::thread::sleep(LOOK * 4);
    assert!(!b.got.is_ended());
    b.list(SHUT);
    until("ended", || b.got.is_ended());
}

/// `camera_share=0`: viewers get DJI's video itself, as before there was another one
#[test]
fn only_as_set_there_is_another_one() {
    let g = Goggles::new("sw-set");
    let dji: Arc<dyn Media> = Arc::new(Studio::default());
    let is_djis = || {
        Arc::ptr_eq(
            &dji,
            &crate::seen(dji.clone(), g.root(), g.root(), Default::default()),
        )
    };
    assert_eq!(is_djis(), !crate::HAS_FEED, "as delivered");
    let file = format!("data/tinkerglass/{}", tg_panel::camera_share::FILE);
    g.write(&file, "camera_share=0\n");
    assert!(is_djis());
    g.write(&file, "camera_share=1\n");
    assert_eq!(is_djis(), !crate::HAS_FEED);
}

/// The user switches the goggles' view off while a TV that is "as before" goes on: the room is not for that one.
#[test]
fn where_the_goggles_view_is_off_nobody_gets_the_room() {
    let b = Bench::new("sw-private", OPEN, true);
    until("the other one asked", || b.room().is_watched());
    b.room().picture(KEY, b"the room");
    b.sees(b"the room");
    b.may.store(false, Ordering::Relaxed);
    until("let go", || !b.room().is_watched());
    b.room().ready();
    std::thread::sleep(LOOK * 6);
    assert!(!b.room().is_watched() && !b.got.is_ended());
    // Home closes the cameras, and DJI's video is there again
    b.list(SHUT);
    b.dji.key(b"dji");
    b.sees(b"dji");
}

/// Memory is low: Home closes the cameras then, and the viewer has what it had before there was the other video.
#[test]
fn without_a_video_of_the_cameras_it_is_said_until_nobody_watches() {
    let b = Bench::new("sw-low", OPEN, true);
    until("the other one asked", || b.room().is_watched());
    b.room().end("Paused: memory is low");
    until("told", || b.lack.why() == Some("Paused: memory is low"));
    b.list(SHUT);
    b.dji.key(b"dji");
    b.sees(b"dji");
    std::thread::sleep(LOOK * 6);
    assert!(b.lack.why().is_some(), "else the cameras open again");
    assert!(!b.got.is_ended());
}

/// The program is not there, or it hangs: nobody says why.
#[test]
fn no_picture_for_long_is_said_too() {
    for has_room in [false, true] {
        let b = Bench::new("sw-none", OPEN, has_room);
        std::thread::sleep(BEGINS / 2);
        assert_eq!(b.lack.why(), None, "it begins");
        until("told", || b.lack.why() == Some(NONE));
    }
}

/// Then Home closes the cameras by itself.
#[test]
fn a_receiver_that_comes_is_no_fault() {
    let b = Bench::new("sw-comes", OPEN, true);
    until("the other one asked", || b.room().is_watched());
    b.room().end("Receiver is starting");
    std::thread::sleep(LOOK * 8);
    assert_eq!(b.lack.why(), None);
}
