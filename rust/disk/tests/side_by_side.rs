//! The same story for the C switch and for this one, each with its own folder, and receivers that use the real radio_obey.h. After
//! every round the bytes of `want`, the state, the reason and the number are compared. SIDE_C: the folder of radio.c; without it
//! the C Home's own. SIDE_ROUNDS, SIDE_SEED: more of them, or that one again.

use std::fs::{self, File, Permissions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use home_disk::{Radio, PLACES};
use home_radio::{Because, Channel, Link, Next, Phase, Rx, Stop, Sure, Target};

const LINK: Link = Link { connected: Sure::No, losses: Some(0) };

/// The program tests/side.c
struct Side {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

impl Side {
    fn new(program: &Path, root: &Path) -> Self {
        let mut child = Command::new(program).arg(root).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (to, from) = (child.stdin.take().unwrap(), BufReader::new(child.stdout.take().unwrap()));
        Self { child, to, from }
    }

    fn ask(&mut self, line: &str) -> String {
        writeln!(self.to, "{line}").unwrap();
        let mut answer = String::new();
        self.from.read_line(&mut answer).unwrap();
        answer.trim_end_matches('\n').into()
    }
}

impl Drop for Side {
    fn drop(&mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Runs {
    No,
    Coming(u32),
    Yes(u32),
}

/// One folder with its receivers. The lock is a real one
struct World {
    root: PathBuf,
    obey: Side,
    runs: [Runs; 4],
    locks: [Option<File>; 4],
}

impl World {
    fn new(root: PathBuf, program: &Path) -> Self {
        for dir in PLACES.iter().map(|p| p.dir).chain(["run/radio"]) {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::write(root.join("boot"), "this-one\n").unwrap();
        let obey = Side::new(program, &root);
        Self { root, obey, runs: [Runs::No; 4], locks: [None, None, None, None] }
    }

    fn file(&self, i: usize, name: &str) -> PathBuf {
        self.root.join(PLACES[i].dir).join(name)
    }

    fn radio(&self, name: &str) -> PathBuf {
        self.root.join("run/radio").join(name)
    }

    fn obeys(&mut self, i: usize, now: i64) {
        const START: &str = "1";
        const STOP: &str = "2";
        const CHANGE: &str = "3";
        let running = self.runs[i] != Runs::No;
        let answer = self.obey.ask(&format!("obey {i} {} {} {now}", PLACES[i].source, i32::from(running)));
        let (does, seq) = answer.split_once(' ').unwrap();
        let seq = seq.parse().unwrap();
        match (does, self.runs[i]) {
            (START, _) => self.runs[i] = Runs::Coming(seq),
            (STOP, Runs::Yes(_)) => self.ends(i),
            (CHANGE, Runs::Yes(_)) => self.runs[i] = Runs::Yes(seq),
            _ => {}
        }
    }

    fn comes(&mut self, i: usize) {
        let Runs::Coming(seq) = self.runs[i] else { return };
        let lock = File::create(self.file(i, PLACES[i].lock)).unwrap();
        lock.try_lock().unwrap();
        self.locks[i] = Some(lock);
        fs::write(self.file(i, "radio"), "this-one\n").unwrap();
        self.runs[i] = Runs::Yes(seq);
    }

    fn dies(&mut self, i: usize) {
        self.locks[i] = None;
        self.runs[i] = Runs::No;
    }

    fn ends(&mut self, i: usize) {
        self.dies(i);
        gone(&self.file(i, "radio"));
    }

    fn why(&self, i: usize, text: &str) {
        if let Runs::Coming(seq) | Runs::Yes(seq) = self.runs[i] {
            // a folder that cannot be written: as the receiver's own attempt
            let _ = fs::write(self.radio("why"), format!("seq={seq}\nsource={}\nwhy={text}\n", PLACES[i].source));
        }
    }

    fn can_write(&self, can: bool) {
        fs::set_permissions(self.root.join("run/radio"), Permissions::from_mode(if can { 0o755 } else { 0o555 })).unwrap();
        // nor over the old one, which only this Home does
        if let Ok(want) = File::open(self.radio("want")) {
            want.set_permissions(Permissions::from_mode(if can { 0o644 } else { 0o444 })).unwrap();
        }
    }
}

fn gone(file: &Path) {
    if file.exists() {
        fs::remove_file(file).unwrap();
    }
}

/// xorshift: the same story for the same number
struct Chance(u64);

impl Chance {
    fn below(&mut self, n: u64) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n) as usize
    }
}

struct Both {
    c: World,
    rust: World,
    home_c: Side,
    home: Radio,
    now: i64,
    story: Vec<String>,
}

fn open(w: &World, now: i64) -> Radio {
    Radio::open(&w.root, &w.root.join("boot"), &PLACES, LINK, now).unwrap()
}

impl Both {
    fn new(root: &Path, program: &Path) -> Self {
        let (c, rust) = (World::new(root.join("c"), program), World::new(root.join("rust"), program));
        let mut home_c = Side::new(program, &c.root);
        let now = 1_000_000;
        home_c.ask(&format!("init {now}"));
        let home = open(&rust, now);
        Self { c, rust, home_c, home, now, story: Vec::new() }
    }

    fn each(&mut self, act: impl Fn(&mut World)) {
        act(&mut self.c);
        act(&mut self.rust);
    }

    /// `answer`: C's to the same
    fn same(&self, answer: &str, was: Phase, by_step: bool) {
        let s = self.home.switch();
        let mut parts = answer.splitn(6, ' ');
        let mut next = || parts.next().unwrap().to_owned();
        let (_, phase, seq, left, owed, why) = (next(), next(), next(), next(), next(), next());
        let number = match s.phase() {
            Phase::Off => "0",
            Phase::Stopping => "1",
            Phase::Starting => "2",
            Phase::Up => "3",
            Phase::Failed => "4",
        };
        let mine = s.failure().map(|f| f.text()).or(s.ended().and_then(|e| e.reason.as_deref())).unwrap_or_default();
        let tell = || format!("C: {answer}\nRust: {s:?}\n{}", self.story[self.story.len().saturating_sub(60)..].join("\n"));
        assert_eq!((phase.as_str(), seq.parse(), why.as_str()), (number, Ok(s.seq()), mine), "{}", tell());
        assert_eq!(owed == "1", s.phase() == Phase::Failed && s.target().is_some(), "owed. {}", tell());
        if by_step && was == Phase::Up && s.phase() == Phase::Off {
            assert_eq!(left == "1", s.ended().unwrap().by_user, "who ended it. {}", tell());
        }
        let want = |w: &World| fs::read(w.radio("want")).ok();
        assert!(want(&self.c) == want(&self.rust), "want. {}", tell());
        assert_eq!(self.c.runs, self.rust.runs, "{}", tell());
    }

    fn step(&mut self, again: bool) {
        let was = self.home.switch().phase();
        let answer = self.home_c.ask(&format!("step {} {}", self.now, i32::from(again)));
        let look = self.home.look(LINK, self.now);
        self.home.round(&look, again);
        self.same(&answer, was, true);
    }

    fn choose(&mut self, to: Option<(usize, &str, i32)>) {
        let was = self.home.switch().phase();
        let (source, name, mhz) = to.map_or(("none", "-", 0), |(i, name, mhz)| (PLACES[i].source, name, mhz));
        let answer = self.home_c.ask(&format!("choose {source} {name} {mhz} {}", self.now));
        let look = self.home.look(LINK, self.now);
        let said = match to {
            Some((i, name, mhz)) => {
                let target = Target { rx: Rx(i), channel: Channel::new(name, mhz).unwrap() };
                self.home.choose(Next::new(target, Because::UserSaid, LINK), &look)
            }
            None => match Stop::of(&look) {
                Some(stop) => Some(self.home.stop(stop, self.now)),
                None => self.home.stop_listening(self.now),
            },
        };
        // RADIO_OK, RADIO_ARMED, RADIO_WRITE
        let said = said.map_or("1", |written| if written.is_ok() { "0" } else { "3" });
        assert!(answer.starts_with(said), "C {answer}, Rust {said}\n{}", self.story.join("\n"));
        self.same(&answer, was, false);
    }

    fn event(&mut self, chance: &mut Chance) {
        let i = chance.below(4);
        let now = self.now;
        // what is rare otherwise: a request that is still to be taken back, and a start while the disk fails
        let rare = [33, 53, 67, 71, 74, 81, 90, 99];
        let s = self.home.switch();
        let what = match s.phase() {
            Phase::Failed if s.target().is_some() && chance.below(2) == 0 => rare[chance.below(8)],
            Phase::Starting if chance.below(8) == 0 => 71,
            _ => chance.below(100),
        };
        self.story.push(format!("{now}: {what} {i}"));
        match what {
            0..=9 => self.choose(Some((i, ["R1", "R5", "scan", "probe"][chance.below(4)], 5658 + i as i32))),
            10..=12 => self.choose(None),
            13..=32 => self.each(|w| w.obeys(i, now)),
            33..=52 => self.each(|w| (0..4).for_each(|i| w.comes(i))),
            53..=54 => self.each(|w| {
                w.runs.iter_mut().for_each(|r| {
                    if matches!(r, Runs::Coming(_)) {
                        *r = Runs::No
                    }
                })
            }),
            55..=58 => self.each(|w| w.ends(i)),
            59..=60 => self.each(|w| w.dies(i)),
            61..=66 => self.each(|w| (0..4).filter(|&i| w.locks[i].is_none()).for_each(|i| gone(&w.file(i, "radio")))),
            67..=69 => self.each(|w| w.why(i, "The radio did not start")),
            70 => self.each(|w| drop(fs::write(w.radio("left"), PLACES[i].source))),
            71..=73 => self.each(|w| w.can_write(false)),
            74..=80 => self.each(|w| w.can_write(true)),
            81..=82 => self.each(|w| drop(fs::write(w.root.join(["run/radio/flying", "data/analog/flying"][i % 2]), ""))),
            83..=89 => self.each(|w| ["run/radio/flying", "data/analog/flying"].iter().for_each(|f| drop(fs::remove_file(w.root.join(f))))),
            90..=91 => self.each(|w| drop(w.obey.ask("again"))),
            92 => self.each(|w| drop(fs::remove_file(w.radio("want")))),
            93 => self.each(|w| drop(fs::write(w.radio("want"), "boot=this-one\nseq=3\n"))),
            94..=96 => {
                self.now += 1000;
                let answer = self.home_c.ask(&format!("init {}", self.now));
                self.home = open(&self.rust, self.now);
                self.same(&answer, Phase::Off, false);
            }
            _ => self.now += [1000, 4000, 40_000, 80_000][i],
        }
    }
}

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).map_or(usual, |v| v.parse().unwrap())
}

fn compiled(out: &Path) -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let radio = std::env::var_os("SIDE_C").map_or(here.join("../../home/radio"), PathBuf::from);
    let program = out.join("side");
    let done = Command::new("cc")
        .args(["-std=gnu11", "-O1", "-Wall", "-Wextra", "-Werror", "-D_DARWIN_C_SOURCE", "-D_GNU_SOURCE", "-I"])
        .arg(&radio)
        .arg("-o")
        .arg(&program)
        .args([here.join("tests/side.c"), radio.join("radio.c")])
        .status()
        .unwrap();
    assert!(done.success());
    program
}

/// Also what a run that failed has left, whose folders may not be writable
fn tidy(root: &Path) {
    let Ok(stories) = fs::read_dir(root) else { return };
    for radio in stories.flat_map(|s| ["c", "rust"].map(|w| s.as_ref().unwrap().path().join(w).join("run/radio"))) {
        if radio.exists() {
            fs::set_permissions(radio, Permissions::from_mode(0o755)).unwrap();
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn side_by_side() {
    let rounds = number("SIDE_ROUNDS", 10_000);
    let first = number("SIDE_SEED", 1);
    const STORY: u64 = 1000;
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("side");
    tidy(&root);
    fs::create_dir_all(&root).unwrap();
    let program = compiled(&root);
    for seed in first..first + rounds.div_ceil(STORY) {
        println!("story {seed}");
        let mut chance = Chance(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let own = root.join(seed.to_string());
        let mut both = Both::new(&own, &program);
        for _ in 0..STORY {
            both.now += 100;
            both.event(&mut chance);
            both.step(chance.below(2) == 0);
        }
        both.each(|w| w.can_write(true));
        drop(both);
        fs::remove_dir_all(&own).unwrap();
    }
    fs::remove_dir_all(&root).unwrap();
}
