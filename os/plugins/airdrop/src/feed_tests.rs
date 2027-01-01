use super::*;
use crate::testing::Folder;
use std::os::unix::fs::symlink;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::Duration;

const PLANES: &str = include_str!("../../panel/testdata/plane.txt");
const REGISTERS: &str = include_str!("../../panel/testdata/regcfg.txt");
/// Where the text above says that the video is, and other free places.
pub const PICTURE: u64 = 0x2355_4000;
pub const SECOND: u64 = 0x2455_4000;
pub const CAMERA: u64 = 0x2655_4000;
/// Each picture has a second place with the same in it: a receiver draws into one after the other.
const TWIN: u64 = 0x0400_0000;
/// Home's, over the video.
const MENUS: u64 = 0x3096_5000;
const VIEW: u32 = 12;
pub const OTHER: u32 = 13;

/// Goggles with a receiver that shows its picture: Analog, unless said.
pub struct Goggles {
    pub all: Arc<Folder>,
    status: Arc<Mutex<String>>,
    over: Arc<AtomicBool>,
    shown: Arc<Mutex<u64>>,
    /// Home has drawn so often.
    count: Arc<Mutex<u32>>,
    /// The receiver goes on drawing.
    pub draws: Arc<AtomicBool>,
    heart: Option<JoinHandle<()>>,
}

impl Goggles {
    pub fn new(name: &str) -> Self {
        Self::with(name, "analog", "analog_view")
    }

    pub fn with(name: &str, receiver: &str, view: &str) -> Self {
        let all = Arc::new(Folder::new(name));
        for (file, text) in [
            ("proc/sys/kernel/random/boot_id", "this-start\n"),
            ("proc/5/stat", ""),
            ("proc/uptime", "100.00 1.00\n"),
            ("vendor/tinkerglass/current/mods/home/mod.json", ""),
            ("proc/display/regcfg", REGISTERS),
        ] {
            all.write(file, text.as_bytes());
        }
        all.write("dev/mem", b"");
        all.file("dev/mem", 1 << 31, 1);
        all.file("DCIM/a.MP4", 10, 1);
        let status = format!("source={receiver}\nchannel=R5\nmhz=5806\nvideo=1\nsignal=3\n");
        let this = Goggles {
            status: Arc::new(Mutex::new(status)),
            over: Arc::default(),
            shown: Arc::new(Mutex::new(PICTURE)),
            count: Arc::default(),
            draws: Arc::new(AtomicBool::new(true)),
            heart: None,
            all,
        };
        for (at, light) in [(PICTURE, 40), (SECOND, 60), (CAMERA, 235)] {
            this.paint(at, light);
        }
        this.menus(200);
        this.program(VIEW, view);
        this.program(OTHER, "dji_camera");
        this.shows(PICTURE);
        this.layer(VIEW);
        this.dji("linked=0\narmed=0\nlost=0");
        this.wants(receiver);
        this.all.write(
            &format!("data/tinkerglass/run/{receiver}/radio"),
            b"this-start\n",
        );
        this.beats()
    }

    /// As the receivers do, but more often.
    fn beats(mut self) -> Self {
        let (all, status, over) = (self.all.clone(), self.status.clone(), self.over.clone());
        let (shown, draws) = (self.shown.clone(), self.draws.clone());
        let count = self.count.clone();
        say(&all, &status.lock().unwrap());
        self.heart = Some(std::thread::spawn(move || {
            let mut twin = 0;
            while !over.load(Ordering::Relaxed) {
                say(&all, &status.lock().unwrap());
                if draws.load(Ordering::Relaxed) {
                    twin = TWIN - twin;
                    let count = *count.lock().unwrap();
                    plane(&all, *shown.lock().unwrap() + twin, count);
                }
                sleep(Duration::from_millis(20));
            }
        }));
        self
    }

    /// All at once, as the display and the receivers do it.
    pub fn put(&self, file: &str, text: &str) {
        put(&self.all, file, text);
    }
    fn memory(&self, at: u64, bytes: &[u8]) {
        use std::os::unix::fs::FileExt;
        let file = self.all.path("dev/mem");
        let file = fs::File::options().write(true).open(file).unwrap();
        file.write_all_at(bytes, at).unwrap();
    }
    /// The display says that there is something new in Home's layer.
    pub fn draws_menus(&self) {
        *self.count.lock().unwrap() += 1;
    }
    pub fn menus(&self, light: u8) {
        self.memory(MENUS, &vec![light; 1280 * 4 * 720]);
    }
    /// One grey.
    pub fn paint(&self, at: u64, light: u8) {
        let (light, colour) = (vec![light; 1792 * 720], vec![128; 1792 * 360]);
        self.raw(at, &[light, colour].concat());
    }
    pub fn raw(&self, at: u64, bytes: &[u8]) {
        self.memory(at, bytes);
        self.memory(at + TWIN, bytes);
    }
    pub fn shows(&self, at: u64) {
        let mut shown = self.shown.lock().unwrap();
        *shown = at;
        plane(&self.all, at, *self.count.lock().unwrap());
    }
    pub fn program(&self, number: u32, name: &str) {
        let link = self.all.path(&format!("proc/{number}/exe"));
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        let _ = fs::remove_file(&link);
        symlink(format!("/vendor/tinkerglass/current/bin/{name}"), link).unwrap();
    }
    /// Who has the video's layer.
    pub fn layer(&self, number: u32) {
        let text = format!("VOP 0 - vop_lcdc0:\n\tplane 4 - video: order  0, used by pid {number}\n\tplane 5 -  gfx0: order  1, used by pid 2\nVOP 1 - vop_lcdc1:\n");
        self.put("proc/display/status", &text);
    }
    pub fn wants(&self, receiver: &str) {
        let text =
            format!("boot=this-start\nseq=4\nsource={receiver}\nup=1\nchannel=R5\nmhz=5806\n");
        self.put(&format!("{RADIO}/want"), &text);
    }
    pub fn dji(&self, says: &str) {
        self.put(
            &format!("{RADIO}/dji"),
            &format!("boot=this-start\npid=5\n{says}\nat=100000\n"),
        );
    }
    pub fn says(&self, from: &str, to: &str) {
        let mut status = self.status.lock().unwrap();
        assert!(status.contains(from), "{from}");
        *status = status.replace(from, to);
        say(&self.all, &status);
    }
    /// The last word stays, and gets old.
    pub fn falls_silent(&mut self) {
        self.over.store(true, Ordering::Relaxed);
        if let Some(heart) = self.heart.take() {
            heart.join().unwrap();
        }
    }
    /// Reading the registers waits until [`Goggles::goes_on`].
    pub fn holds_on(&self) {
        let pipe = self.all.path("proc/display/new");
        assert!(Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success());
        fs::rename(pipe, self.all.path("proc/display/regcfg")).unwrap();
    }
    /// Returns once somebody reads.
    pub fn goes_on(&self, meanwhile: impl FnOnce()) {
        use std::io::Write;
        let pipe = self.all.path("proc/display/regcfg");
        let mut pipe = fs::File::options().write(true).open(pipe).unwrap();
        meanwhile();
        self.put("proc/display/regcfg", REGISTERS);
        pipe.write_all(REGISTERS.as_bytes()).unwrap();
    }
}

impl Drop for Goggles {
    fn drop(&mut self) {
        self.falls_silent();
    }
}

fn plane(all: &Folder, at: u64, count: u32) {
    let text = PLANES.replacen(&format!("{PICTURE:#x}"), &format!("{at:#x}"), 1);
    let menus = format!("{MENUS:#x}");
    let text = text.replacen(
        &menus,
        &format!("{menus}\n\t\tframe cnt: {count}, in queue: 0"),
        1,
    );
    // the video over the menus: they cannot be told apart
    let text = if all.path(MIXED).exists() {
        text.replacen("order: 0", "order: 2", 1)
    } else {
        text
    };
    put(all, "proc/display/plane", &text);
}
pub const MIXED: &str = "mixed";

fn say(all: &Folder, status: &str) {
    put(
        all,
        &format!("{RADIO}/status"),
        &format!("{status}at={}\n", now()),
    );
}

fn put(all: &Folder, file: &str, text: &str) {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let new = format!("new/{}", NEXT.fetch_add(1, Ordering::Relaxed));
    all.write(&new, text.as_bytes());
    let to = all.path(file);
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::rename(all.path(&new), to).unwrap();
}

/// All that can be on the screen instead of a receiver's picture, or beside it. Each is a change of [`Goggles`].
pub type Change = (&'static str, fn(&Goggles));
pub const OTHERS: [Change; 17] = [
    ("another program: camera, player, Mac", |g| g.layer(OTHER)),
    ("Home", |g| g.program(VIEW, "home")),
    ("a name that begins so", |g| g.program(VIEW, "analog_view2")),
    ("the program was replaced", |g| {
        g.program(VIEW, "analog_view (deleted)");
    }),
    ("another receiver's program", |g| {
        g.program(VIEW, "fpvos_view")
    }),
    ("nobody has the layer", |g| {
        g.put(
            "proc/display/status",
            "VOP 0 - vop_lcdc0:\n\tplane 4 - video: order -1, used by pid 12\nVOP 1",
        );
    }),
    ("only the other display has one", |g| {
        g.put(
            "proc/display/status",
            "VOP 0 - vop_lcdc0:\nVOP 1 - vop_lcdc1:\n\tplane 4 - video: order  0, used by pid 12\n",
        );
    }),
    ("the display says nothing", |g| {
        fs::remove_file(g.all.path("proc/display/status")).unwrap();
    }),
    ("Home has ended it", |g| g.wants("none")),
    ("Home wants another one", |g| g.wants("fpvos")),
    ("from before the restart", |g| {
        g.put(&format!("{RADIO}/want"), "boot=last-start\nsource=analog\n");
    }),
    ("Home has said nothing", |g| {
        fs::remove_file(g.all.path(&format!("{RADIO}/want"))).unwrap();
    }),
    ("no picture", |g| g.says("video=1", "video=0")),
    ("it does not say whether", |g| g.says("video=1\n", "")),
    ("another one says so", |g| {
        g.says("source=analog", "source=fpvos")
    }),
    ("a line without its end", |g| {
        g.says("video=1\nsignal=3\n", "video=1");
    }),
    ("lent to the player", |g| {
        g.put(&format!("{RADIO}/paused"), "");
    }),
];

fn until_sure(feed: &mut Feed) {
    let begun = now();
    loop {
        match feed.look() {
            Is::Sure => break,
            Is::Soon => sleep(Duration::from_millis(20)),
            Is::Over => panic!("over"),
        }
        assert!(now() - begun < 10_000);
    }
    assert!(now() - begun >= SETTLED_MS - 20);
}

#[test]
fn each_receivers_picture_is_known_after_a_moment() {
    for (receiver, view) in RECEIVERS {
        let g = Goggles::with("known", receiver, view);
        let mut feed = Feed::find(&g.all.path("")).unwrap();
        assert_eq!(feed.look(), Is::Soon);
        until_sure(&mut feed);
    }
}

#[test]
fn nothing_else_is_taken_for_one() {
    for (what, change) in OTHERS {
        let g = Goggles::new("else");
        let mut feed = Feed::find(&g.all.path("")).unwrap();
        change(&g);
        assert!(Feed::find(&g.all.path("")).is_none(), "{what}");
        assert_eq!(feed.look(), Is::Over, "{what}");
    }
}

#[test]
fn an_old_word_does_not_count() {
    let mut g = Goggles::new("old");
    let mut feed = Feed::find(&g.all.path("")).unwrap();
    // a player with the receiver's name took the layer after it: nothing new is said
    g.falls_silent();
    let begun = now();
    while now() - begun < OLD_MS + 100 {
        assert_ne!(feed.look(), Is::Sure);
        sleep(Duration::from_millis(50));
    }
    assert_eq!(feed.look(), Is::Over);
    let file = format!("{RADIO}/status");
    let text = "source=analog\nvideo=1\n";
    for at in ["", "at=\n", "at=x\n", "at=5"] {
        g.put(&file, &format!("{text}{at}"));
        assert!(Feed::find(&g.all.path("")).is_none(), "{at}");
    }
    g.put(&file, &format!("{text}at={}\n", now() + 60_000));
    assert!(Feed::find(&g.all.path("")).is_none(), "not yet");
    g.put(&file, &format!("{text}at={}", now()));
    assert!(Feed::find(&g.all.path("")).is_none(), "not whole");
    g.put(&file, &format!("{text}at={}\n", now()));
    let mut feed = Feed::find(&g.all.path("")).unwrap();
    // fresh, but from before it was seen: maybe from the program that had the layer then
    assert!(feed.look() == Is::Soon && !feed.has_said());
    sleep(Duration::from_millis(5));
    g.put(&file, &format!("{text}at={}\n", now()));
    assert!(feed.look() == Is::Soon && feed.has_said());
}

#[test]
fn who_did_not_look_for_a_while_begins_again() {
    let g = Goggles::new("gap");
    let mut feed = Feed::find(&g.all.path("")).unwrap();
    until_sure(&mut feed);
    assert!(feed.has_said());
    sleep(Duration::from_millis(GAP_MS as u64 + 50));
    assert_eq!(feed.look(), Is::Soon);
    assert!(!feed.has_said());
    until_sure(&mut feed);
    assert!(feed.has_said());
}

#[test]
fn what_the_camera_left_there_is_not_taken_for_it() {
    let g = Goggles::new("left");
    // the layer is the receiver's again, and it says that it has a picture, but it has not put it there yet
    g.draws.store(false, Ordering::Relaxed);
    sleep(Duration::from_millis(50));
    g.shows(CAMERA);
    let mut feed = Feed::find(&g.all.path("")).unwrap();
    let begun = now();
    while now() - begun < 2 * SETTLED_MS {
        assert_eq!(feed.look(), Is::Soon);
        sleep(Duration::from_millis(20));
    }
    g.shows(PICTURE);
    assert_eq!(feed.look(), Is::Sure);
}

#[test]
fn over_is_over() {
    let g = Goggles::new("over");
    let mut feed = Feed::find(&g.all.path("")).unwrap();
    until_sure(&mut feed);
    g.layer(OTHER);
    assert_eq!(feed.look(), Is::Over);
    g.layer(VIEW);
    assert_eq!(feed.look(), Is::Over);
}

#[test]
fn a_layer_that_goes_while_its_picture_is_read_is_not_the_receivers() {
    let g = Goggles::new("while");
    let mut feed = Feed::find(&g.all.path("")).unwrap();
    until_sure(&mut feed);
    let taken = || {
        g.layer(OTHER);
        Some((PICTURE, "of the other one"))
    };
    assert_eq!(feed.look_while(taken), (Is::Over, None));
}
