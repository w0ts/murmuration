//! Home beside the receivers' own headers, which are C and stay it: what one side writes the other one reads. receivers_side.c has them

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use home_pages::recorder::{News, Recorder};
use home_pages::tones::{self, Tones};

const RECORD: &str = "run/radio/record";
const RECORDING: &str = "run/radio/recording";

/// The program receivers_side.c, with a folder of its own
struct Side {
    root: PathBuf,
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

fn forks() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../forks")
}

impl Side {
    fn new(name: &str, more: &[&str]) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("receivers-side-{name}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("run/radio")).unwrap();
        fs::write(root.join("boot"), "b1\n").unwrap();
        let program = root.join("side");
        let define = |name: &str, path: &Path| format!("-D{name}=\"{}\"", path.display());
        let mut cc = Command::new("cc");
        cc.args(["-std=gnu11", "-O1", "-Wall", "-Wextra", "-Werror", "-D_DARWIN_C_SOURCE", "-D_GNU_SOURCE"]).args(more);
        cc.args([define("RADIO_ROOT", &root), define("RADIO_HOME_DIR", &root), define("RADIO_BOOT_ID", &root.join("boot"))]);
        cc.arg("-I").arg(forks().join("analog")).arg("-o").arg(&program);
        assert!(cc.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/receivers_side.c")).arg("-lm").status().unwrap().success());
        let mut child = Command::new(program).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (to, from) = (child.stdin.take().unwrap(), BufReader::new(child.stdout.take().unwrap()));
        Self { root, child, to, from }
    }

    fn ask(&mut self, line: &str) -> String {
        writeln!(self.to, "{line}").unwrap();
        let mut answer = String::new();
        self.from.read_line(&mut answer).unwrap();
        assert!(answer.ends_with('\n'), "no answer to {line}");
        answer.trim_end_matches('\n').into()
    }

    /// 1: the receiver presses Record now
    fn rec(&mut self, who: &str, runs: bool, on: bool) -> bool {
        self.ask(&format!("rec {who} {} {}", i32::from(runs), i32::from(on))) == "1"
    }

    fn of_text(&mut self, what: &str, text: &str) -> String {
        let file = self.root.join("text");
        fs::write(&file, text).unwrap();
        self.ask(&format!("{what} {}", file.display()))
    }

    fn put(&self, name: &str, text: &str) {
        fs::write(self.root.join(name), text).unwrap();
    }

    fn home(&self) -> Recorder {
        Recorder { root: self.root.clone(), boot: "b1".into(), ..Recorder::default() }
    }
}

impl Drop for Side {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_press_on_record() {
    let mut s = Side::new("rec", &[]);
    let mut home = s.home();
    assert!(!s.rec("analog", false, false) && !s.root.join(RECORDING).exists());
    assert_eq!((home.look("analog", 0), home.known), (News::None, false));
    assert!(!s.rec("analog", true, false));
    assert_eq!((home.look("analog", 0), home.known, home.on), (News::Changed, true, false));
    // not that receiver's
    assert_eq!((home.look("fpvos", 0), home.known), (News::Changed, false));
    assert_eq!(home.look("analog", 0), News::Changed);

    home.ask("analog", true, 100).unwrap();
    assert_eq!(s.ask("another fpvos"), "0", "asked of Analog");
    assert!(s.rec("analog", true, false), "one press");
    assert!(!s.rec("analog", true, false) && !s.rec("analog", true, true), "and only one");
    assert_eq!((home.look("analog", 200), home.on, home.asked), (News::Changed, true, None));
    assert!(home.since > 0);
    // it does as asked already
    home.ask("analog", true, 300).unwrap();
    assert!(!s.rec("analog", true, true));
    home.ask("analog", false, 300).unwrap();
    assert!(s.rec("analog", true, true));
    // it does not stop: said once
    assert_eq!((home.look("analog", 400), home.asked), (News::None, Some(false)));
    assert_eq!((home.look("analog", 5300), home.asked, home.look("analog", 6000)), (News::Failed, None, News::None));

    // the picture ends. What was asked for meanwhile does not count for the next one
    assert!(!s.rec("analog", false, true) && !s.root.join(RECORDING).exists());
    home.ask("analog", true, 7000).unwrap();
    assert!(!s.rec("analog", true, false) && !s.rec("analog", true, false));
    // a Home that started again goes on counting
    let mut next = s.home();
    next.ask("analog", true, 0).unwrap();
    assert_eq!(next.seq, home.seq + 1);
    assert!(s.rec("analog", true, false));
    // of another start of the goggles, and cut short
    for text in ["boot=b0\nseq=99\nsource=analog\non=1\n", "boot=b1\nseq=99\nsource=analog\n", "", "boot=b1\nseq=99\n"] {
        s.put(RECORD, text);
        assert!(!s.rec("analog", true, false), "{text:?}");
    }
    // and what the receiver says, cut short or odd
    for text in ["", "boot=b1\n", "boot=b1\nsource=analog\non=1\n", "boot=b0\nsource=analog\non=1\nsince=1\n", "\0\0\0"] {
        s.put(RECORDING, text);
        assert_eq!(s.home().records("analog"), None, "{text:?}");
    }
}

/// As the socket's word is read by Analog
fn heard(s: &mut Side, t: &Tones) -> String {
    s.ask(&format!("word {}", t.word()))
}

#[test]
fn the_picture_of_analog() {
    let mut s = Side::new("tone", &[]);
    let theirs = |t: &Tones| {
        let sets: Vec<_> = t.sets.iter().flatten().map(ToString::to_string).collect();
        format!("{} {} {} {} picture.conf {}", t.camera, sets.join(" "), t.word(), tones::MOST, tones::SOCKET.strip_prefix("run/").unwrap())
    };
    assert!(tones::CONF.ends_with("/picture.conf"));
    let texts = [
        "",
        "camera=2\n1=3 0 -2\n2=-10 10 7\n",
        "camera=9\n1=99 -99 1\n5=1 1 1\n",
        "camera=3\r\n3=1 2 3\r\n4=1 2\n",
        "1=1  2 3\n2= 1 2 3\nx\n4=4 5 6",
        "camera=\n1\n=\n2=99999999999999999999 0 0",
        "camera=4\n4=-1 -2 -3\n4=5",
        "camera=0\ncamera=-1\n1=- 1 1\n1=1 1 1 1\n2=1 1 1 \n",
    ];
    for text in texts {
        let ours = Tones::parse(text);
        assert_eq!(s.of_text("tone", text), theirs(&ours), "{text:?}");
        assert_eq!(s.of_text("tone", &ours.text()), theirs(&ours), "what Home writes, of {text:?}");
        assert_eq!(heard(&mut s, &ours), tones::said(ours.now()));
    }
    for v in -tones::MOST..=tones::MOST {
        let t = Tones::default().step(0, v).step(1, -v).step(2, v);
        assert_eq!(heard(&mut s, &t), format!("{v} {} {v}", -v));
    }
}
