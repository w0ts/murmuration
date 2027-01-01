//! The simulator's player (mods/home/sim/run.sh): no picture, only a clock. Also stands for HDZero's program: "play --home <file> <ms>
//! [<percent>]", and "convert", which makes no video either (rust/home/src/making.rs). `--about` says what is read of a file.

use std::env;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use home_pages::cells;
use home_pages::movie::{self, Movie, State};
use home_player_edge::signals;

type Error = Box<dyn std::error::Error>;
const STEP_MS: i64 = 50;
/// A small picture, as the real one makes it
const SMALL: [u16; 2] = [328, 184];

/// For the tests
fn note(what: &str) {
    let Some(path) = env::var_os("PLAYER_LOG") else { return };
    let said = OpenOptions::new().append(true).create(true).open(path).and_then(|mut f| f.write_all(what.as_bytes()));
    if let Err(why) = said {
        eprintln!("PLAYER_LOG: {why}");
    }
}

/// The screen, as the real one holds it: Home must not take this for another program's picture
fn hold() -> Option<File> {
    let root = env::var_os("TG_ROOT").map_or_else(|| ".".into(), PathBuf::from);
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(root.join("data/tinkerglass/run/display/gui_hide"));
    let held = file.ok().filter(|f| f.try_lock().is_ok());
    if held.is_none() {
        note("no screen\n");
    }
    held
}

/// All files of a lossless one, as HDZero's own player finds them
fn lossless(first: &str) -> Movie {
    let stem = first.strip_suffix(".cells").unwrap_or(first);
    let more = (2..=cells::PARTS).map(|i| format!("{stem}_{i}.cells")).take_while(|p| Path::new(p).exists());
    cells::read(Path::new(first), Path::new(&more.last().unwrap_or_else(|| first.into())))
}

fn convert_says(state: &str, percent: u32, file: &str) -> io::Result<()> {
    let path = PathBuf::from(env::var_os("TG_RUN_DIR").unwrap_or_default()).join("convert.state");
    let new = path.with_extension("state.new");
    let why = if state == "failed" { "no encoder" } else { "" };
    fs::write(&new, format!("state={state}\npercent={percent}\nleft={}\nkind=H.264\nfile={file}\nwhy={why}\n", (100 - percent) * 2))?;
    fs::rename(new, path)
}

/// Whether it is told to end meanwhile
fn ends_within(ms: u64) -> bool {
    (0..ms / 20).any(|_| {
        thread::sleep(Duration::from_millis(20));
        signals::is_ending()
    })
}

/// convert --file <name> --dir <folder> --backend h264 [--no-osd]
fn convert(name: &str, folder: &str, kind: &str, more: Option<&str>) -> Result<ExitCode, Error> {
    let more = more.map(|m| format!(" {m}")).unwrap_or_default();
    signals::prepare()?;
    note(&format!("convert {name} {kind}{more} part={}\n", env::var("TG_MOD_ID").unwrap_or_default()));
    let made = format!("{}.mp4", name.split('.').next().unwrap_or_default());
    let step = if env::var_os("MAKING_SLOW").is_some() { 700 } else { 300 };
    for tenth in 0..=10 {
        if env::var_os("MAKING_FAILS").is_some() {
            convert_says("failed", 0, &made)?;
            return Ok(ExitCode::FAILURE);
        }
        convert_says("run", tenth * 10, &made)?;
        if ends_within(step) {
            note("convert stopped\n");
            convert_says("stopped", tenth * 10, &made)?;
            return Ok(ExitCode::FAILURE);
        }
    }
    fs::write(Path::new(folder).join(&made), "a video")?;
    convert_says("done", 100, &made)?;
    Ok(ExitCode::SUCCESS)
}

/// Stripes, another colour for each recording (rust/player/src/preview.rs)
fn picture(video: &str, to: &str) -> ExitCode {
    if env::var_os("PICTURES_NEVER").is_some() {
        return ExitCode::from(2);
    }
    let good = movie::read(Path::new(video)).state == State::Good;
    let [w, h] = if good { SMALL } else { [0, 0] };
    let hue = video.bytes().fold(0u32, |hue, b| hue.wrapping_mul(31).wrapping_add(b.into()));
    let mut bytes = b"TGP1".to_vec();
    bytes.extend([w, h].iter().flat_map(|n| n.to_le_bytes()));
    for (y, x) in (0..u32::from(h)).flat_map(|y| (0..u32::from(w)).map(move |x| (y, x))) {
        let stripe = if (x + y) / 12 % 2 == 1 { 0x4208 } else { 0 };
        bytes.extend(((stripe + (hue & 0xbdf7) / 2) as u16).to_le_bytes());
    }
    match fs::write(to, bytes) {
        Err(_) => ExitCode::from(3),
        Ok(()) if good => ExitCode::SUCCESS,
        Ok(()) => ExitCode::FAILURE,
    }
}

fn about(m: &Movie) -> ExitCode {
    println!("{:?} {}x{} {} fps {} ms {}{}", m.state, m.w, m.h, m.rate, m.ms, m.codec, if m.sound { " sound" } else { "" });
    ExitCode::SUCCESS
}

/// What Home says, line by line
fn wishes() -> Receiver<String> {
    let (to, from) = mpsc::channel();
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else { return };
            if to.send(line).is_err() {
                return;
            }
        }
    });
    from
}

fn number<T: std::str::FromStr + Default>(text: &str) -> T {
    text.trim().parse().unwrap_or_default()
}

fn plays(m: &Movie, mut at: i64, mut percent: i64) -> io::Result<()> {
    let from = wishes();
    let mut goes = true;
    loop {
        match from.recv_timeout(Duration::from_millis(STEP_MS as u64)) {
            Ok(line) => {
                note(&format!("{line}\n"));
                match line.split_once(' ').unwrap_or((&line, "")) {
                    ("pause", _) => goes = false,
                    ("go", _) => goes = true,
                    ("seek", to) => at = number(to),
                    ("speed", to) => percent = number(to),
                    _ => {}
                }
            }
            Err(RecvTimeoutError::Timeout) if goes => at += STEP_MS * percent / 100,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                note("closed\n");
                return Ok(());
            }
        }
        at = at.clamp(0, m.ms);
        let state = match () {
            () if percent < 0 && at == 0 => "start",
            () if percent > 0 && at >= m.ms => "end",
            () if goes => "go",
            () => "pause",
        };
        writeln!(io::stdout(), "at {at} {state}")?;
    }
}

fn play(m: &Movie, file: &str, at: &str, percent: Option<&str>) -> Result<ExitCode, Error> {
    let name = Path::new(file).file_name().unwrap_or(OsStr::new(file)).to_string_lossy();
    note(&format!("open {name} {at}{}\n", percent.map(|p| format!(" {p}")).unwrap_or_default()));
    if m.state != State::Good {
        println!("why {}", m.why());
        return Ok(ExitCode::FAILURE);
    }
    if env::var_os("PLAYER_DIES").is_some() {
        return Ok(ExitCode::FAILURE);
    }
    let _screen = hold();
    plays(m, number(at), percent.map_or(100, number))?;
    Ok(ExitCode::SUCCESS)
}

fn main() -> Result<ExitCode, Error> {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["--picture", video, to] => Ok(picture(video, to)),
        ["--about", file] if file.ends_with(".cells") => Ok(about(&lossless(file))),
        ["--about", file] => Ok(about(&movie::read(Path::new(file)))),
        ["convert", "--file", name, "--dir", folder, "--backend", kind] => convert(name, folder, kind, None),
        ["convert", "--file", name, "--dir", folder, "--backend", kind, "--no-osd"] => convert(name, folder, kind, Some("--no-osd")),
        ["play", "--home", file, at, ref percent @ ..] if percent.len() < 2 => {
            note("HDZero's ");
            play(&lossless(file), file, at, percent.first().copied())
        }
        [file, at, ref percent @ ..] => play(&movie::read(Path::new(file)), file, at, percent.first().copied()),
        _ => Ok(ExitCode::from(2)),
    }
}
