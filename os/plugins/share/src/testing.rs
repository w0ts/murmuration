//! Goggles without goggles: their files, and DJI's video service made up.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tg_sys::mdc::{Buffer, Channel, Media, Memory, Receive, Service, What};

static NEXT: AtomicU32 = AtomicU32::new(0);
pub const SOON: Duration = Duration::from_secs(10);

/// Nothing in the air, no receiver. Gone after the test.
pub struct Goggles(PathBuf);

impl Goggles {
    pub fn new(name: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        // short: a socket's path has at most 103 characters on a Mac
        let g = Goggles(Path::new("/tmp").join(format!("tgs-{name}-{}-{n}", std::process::id())));
        g.write("proc/sys/kernel/random/boot_id", "this-start\n");
        g.write("proc/5/stat", "");
        g.write("vendor/tinkerglass/current/mods/home/mod.json", "");
        g.dji("linked=0\narmed=0\nlost=0");
        g.state(60_000, 54);
        g
    }
    pub fn root(&self) -> &Path {
        &self.0
    }
    pub fn write(&self, below: &str, text: &str) {
        let path = self.0.join(below);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    /// Memory available, and the hottest sensor.
    pub fn state(&self, kb: u64, degrees: u64) {
        self.write("proc/meminfo", &format!("MemAvailable: {kb} kB\n"));
        const HEAT: &str = "sys/devices/platform/soc/f8100000.apb/f8046000.omc";
        self.write(&format!("{HEAT}/temp0"), "51000\n");
        self.write(&format!("{HEAT}/temp3"), &format!("{degrees}400\n"));
    }
    /// One of Home's receivers runs, or no more. Its drone is not armed.
    pub fn receiver(&self, id: &str, runs: bool) {
        let folder = match id {
            "analog" => "data/tinkerglass/data/analog",
            "fpvos" => "data/tinkerglass/run/fpvos",
            other => panic!("where is {other}?"),
        };
        if runs {
            self.write(&format!("{folder}/radio"), "this-start\n");
        } else {
            fs::remove_dir_all(self.0.join(folder)).unwrap();
        }
    }
    /// As from the cable: a receiver and a picture, for a minute.
    pub fn unlock(&self, pair: &str) {
        self.write(
            "data/tinkerglass/run/share/bench",
            &format!("this-start {pair} 160\n"),
        );
    }
    pub fn dji(&self, says: &str) {
        self.write("proc/uptime", "100.00 1.00\n");
        let text = format!("boot=this-start\npid=5\n{says}\nat=100000\n");
        self.write("data/tinkerglass/run/radio/dji", &text);
    }
    /// It takes so long each time to read what DJI's link has.
    pub fn slow_dji(&self, long: Duration) -> Slow {
        slow(self.0.join("data/tinkerglass/run/radio/dji"), long)
    }
    pub fn secret(&self, is: bool) {
        const FILE: &str = "data/tinkerglass/run/home/secret";
        if is {
            self.write(FILE, "");
        } else {
            fs::remove_file(self.0.join(FILE)).unwrap();
        }
    }
}

/// See [`Goggles::slow_dji`].
pub struct Slow {
    answers: Arc<AtomicU32>,
    hangs: Arc<AtomicBool>,
}

impl Slow {
    pub fn answers(&self) -> u32 {
        self.answers.load(Ordering::Relaxed)
    }
    pub fn hangs(&self) {
        self.hangs.store(true, Ordering::Relaxed);
    }
}

/// In place of the file at `path` a pipe with the same text: who reads it waits for `long`. One look reads it a few times.
pub fn slow(path: PathBuf, long: Duration) -> Slow {
    let text = fs::read(&path).unwrap();
    let place = path.clone();
    // each reader gets one of its own: one that is slow to see the end would else read the next one's, too
    let fresh = move || {
        let pipe = place.with_extension("pipe");
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        made.is_ok_and(|made| made.success()) && fs::rename(&pipe, &place).is_ok()
    };
    assert!(fresh());
    let slow = Slow {
        answers: Arc::default(),
        hangs: Arc::default(),
    };
    let (answers, hangs) = (slow.answers.clone(), slow.hangs.clone());
    std::thread::spawn(move || {
        // until somebody reads, or the test has removed its folder
        while let Ok(mut to) = fs::File::options().write(true).open(&path) {
            fresh();
            while hangs.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(50));
            }
            std::thread::sleep(long);
            if std::io::Write::write_all(&mut to, &text).is_ok() {
                answers.fetch_add(1, Ordering::Relaxed);
            }
        }
    });
    slow
}

impl Drop for Goggles {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
pub struct Studio {
    to: Arc<Mutex<Option<Arc<dyn Receive>>>>,
    /// So often somebody has begun to read.
    pub begun: AtomicU32,
}

struct Stage(Arc<Mutex<Option<Arc<dyn Receive>>>>);

impl Service for Stage {
    fn receive(&mut self, _: &Channel) -> Result<(), String> {
        Ok(())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        *self.0.lock().unwrap() = None;
    }
}

impl Media for Studio {
    fn connect(&self, to: Arc<dyn Receive>) -> Result<Box<dyn Service>, String> {
        *self.to.lock().unwrap() = Some(to);
        self.begun.fetch_add(1, Ordering::Relaxed);
        Ok(Box::new(Stage(self.to.clone())))
    }
}

impl Studio {
    pub fn is_read(&self) -> bool {
        self.to.lock().unwrap().is_some()
    }
    /// Once somebody reads.
    fn to(&self) -> Arc<dyn Receive> {
        until("somebody reads", || self.is_read());
        self.to.lock().unwrap().clone().unwrap()
    }
    pub fn key(&self, data: &[u8]) {
        self.to().came(&Frame {
            memory: [data, KEY].concat(),
            len: data.len() as u32,
        });
    }
    pub fn next(&self, data: &[u8]) {
        self.to().came(&Frame {
            memory: data.into(),
            len: data.len() as u32,
        });
    }
    pub fn end(&self) {
        self.to().died();
    }
}

/// The parameters of a key picture.
pub const KEY: &[u8] = b"\0\0\0\x01\x67";

struct Frame {
    memory: Vec<u8>,
    len: u32,
}

impl Memory for Frame {
    fn read(&self, at: usize, into: &mut [u8]) -> bool {
        let from = self.memory.get(at..at + into.len());
        from.map(|from| into.copy_from_slice(from)).is_some()
    }
}

impl Buffer for Frame {
    fn what(&self) -> What {
        What::Encoded {
            len: self.len,
            extra_at: self.len,
            extra_len: self.memory.len() as u32 - self.len,
        }
    }
    fn open(&self, read: &mut dyn FnMut(&dyn Memory)) -> bool {
        read(self);
        true
    }
}

pub fn until(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + SOON;
    while !done() {
        assert!(Instant::now() < end, "not {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}
