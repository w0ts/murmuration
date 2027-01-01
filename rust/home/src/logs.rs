//! The newest lines of a log, for people. The shared log, or one that a part keeps for itself: read as tinkerglass's console
//! reads them, levels included.

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use home_ui::tg;

use crate::scan::{cut, number, run};

/// So many lines are listed, and so many names
pub const MOST: usize = 200;
pub const NAMES: usize = 24;
/// The longest text of one, in bytes
const TEXT: usize = 399;
/// The longest line that is looked at
const LINE: usize = 699;
/// So much of the end of a file is read
const TAIL: u64 = 65536;
/// Android's init makes this folder once, at power-on
const STARTED: &str = "/dev/__properties__";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    #[default]
    Info,
    Warning,
    Error,
}

/// `day` 2026-12-27 and `time` 13:42:03, UTC as in the file, and `who`: empty in a log without them
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub level: Level,
    pub day: String,
    pub time: String,
    pub who: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Logs {
    /// The newest first
    pub lines: Vec<Line>,
    /// Everybody in it, whatever is asked for
    pub names: Vec<String>,
}

/// Of a line with a head: its level, day, time, who and text
type Head<'l> = (Level, [&'l str; 4]);

/// "2026-12-27T13:43:25.075Z W home[3448] text"
fn head(line: &str) -> Option<Head<'_>> {
    let (day, rest) = run(line, 10, |c| c.is_ascii_digit() || c == '-')?;
    let (time, rest) = run(rest.strip_prefix('T')?, 8, |c| c.is_ascii_digit() || c == ':')?;
    let (_, rest) = run(rest, usize::MAX, |c| c.is_ascii_digit() || c == '.')?;
    let mut rest = rest.strip_prefix('Z')?.trim_ascii_start().chars();
    let level = match rest.next()? {
        'E' => Level::Error,
        'W' => Level::Warning,
        _ => Level::Info,
    };
    let (who, rest) = run(rest.as_str().trim_ascii_start(), 31, |c| !"][ ".contains(c))?;
    let (_, rest) = number(rest.strip_prefix('[')?)?;
    Some((level, [day, time, who, rest.strip_prefix(']')?.trim_ascii_start()]))
}

/// "errors=0", "refused=12": numbers of a summary tell no fault. The code behind an "error=" does
fn is_count(word: &str) -> bool {
    let Some((name, number)) = word.trim_end_matches([',', ';', '.']).split_once('=') else { return false };
    let is_code = matches!(name, "error" | "err" | "errno") && number != "0";
    !is_code && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
}

/// A line without a level: guessed from its words, as the console does
fn guess(line: &str) -> Level {
    let is_in = |w: &str| line.contains(w) && line.split_ascii_whitespace().any(|word| word.contains(w) && !is_count(word));
    let has = |words: &[&str]| words.iter().any(|w| is_in(w));
    if has(&["error", "fail", "refus", "cannot"]) {
        Level::Error
    } else if has(&["warn", "weak", "stale", "retry"]) {
        Level::Warning
    } else {
        Level::Info
    }
}

fn line(line: &str) -> Line {
    let line = cut(line, LINE);
    if let Some((level, [day, time, who, text])) = head(line) {
        return Line { level, day: day.into(), time: time.into(), who: who.into(), text: cut(text, TEXT).into() };
    }
    // milliseconds in front say nothing
    let text = run(line, usize::MAX, |c| c.is_ascii_digit()).and_then(|(_, rest)| rest.strip_prefix(' '));
    Line { level: guess(line), text: cut(text.unwrap_or(line), TEXT).into(), ..Line::default() }
}

/// Without a copy of it
fn is_error(line: &str) -> bool {
    let line = cut(line, LINE);
    head(line).map_or_else(|| guess(line), |(level, _)| level) == Level::Error
}

/// Lines below the level, or not by `who` (empty: everybody), are left out
pub fn parse(text: &str, level: Level, who: &str) -> Logs {
    let mut logs = Logs::default();
    for line in text.rsplit('\n').filter(|l| !l.is_empty()).map(line) {
        if !line.who.is_empty() && logs.names.len() < NAMES && !logs.names.contains(&line.who) {
            logs.names.push(line.who.clone());
        }
        if logs.lines.len() < MOST && line.level >= level && (who.is_empty() || line.who == who) {
            logs.lines.push(line);
        }
    }
    logs
}

/// The end of a file, from the first whole line on
fn tail(path: &Path, most: u64) -> Vec<u8> {
    let Ok(file) = tg::open(path) else { return Vec::new() };
    let from = file.metadata().map_or(0, |m| m.len()).saturating_sub(most);
    let mut bytes = vec![0; most as usize];
    let got = file.read_at(&mut bytes, from).unwrap_or(0);
    bytes.truncate(got);
    match bytes.iter().position(|b| *b == b'\n') {
        Some(end) if from > 0 => bytes.split_off(end + 1),
        _ => bytes,
    }
}

fn before(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".1");
    name.into()
}

/// The end of it as text
fn text(file: &Path) -> String {
    // a new file was begun a moment ago: the one before it too
    let begun = fs::metadata(file).is_ok_and(|m| m.len() < TAIL / 2);
    let mut bytes = if begun { tail(&before(file), TAIL / 2) } else { Vec::new() };
    bytes.extend(tail(file, TAIL - bytes.len() as u64));
    String::from_utf8_lossy(&bytes).replace('\0', " ")
}

/// `path`: as on the goggles
pub fn load(path: &str, level: Level, who: &str) -> Logs {
    parse(&text(&tg::path(path)), level, who)
}

/// How long a file is and when it was written, and the one before it
type Stamp = [Option<(u64, SystemTime)>; 2];

fn stamp(file: &Path) -> Stamp {
    [file, &before(file)].map(|f| fs::metadata(f).ok().and_then(|m| Some((m.len(), m.modified().ok()?))))
}

/// The errors of each log, until somebody writes into it: most of them stay as they are, and reading all takes too long for a press
#[derive(Debug, Default)]
pub struct Errors(HashMap<String, (Stamp, Vec<Line>)>);

impl Errors {
    /// The newest ones of a log, `most` of them and the same each time, the newest first. `path`: as on the goggles
    pub fn of(&mut self, path: &str, most: usize) -> &[Line] {
        self.of_file(path, &tg::path(path), most, tg::since_power_on())
    }

    fn of_file(&mut self, path: &str, file: &Path, most: usize, up: i64) -> &[Line] {
        let now = stamp(file);
        let kept = self.0.entry(path.to_owned()).or_default();
        if kept.0 != now {
            *kept = (now, errors_in(file, most, up));
        }
        &kept.1
    }
}

/// `up`: so long the goggles are on, ms
fn errors_in(file: &Path, most: usize, up: i64) -> Vec<Line> {
    // those without a time: only the newest, and none of a log that nobody has written since the goggles were started
    let mut may = is_of_now(file, up, Path::new(STARTED));
    let mut counts = |l: &str| head(l).is_some() || std::mem::take(&mut may);
    text(file).rsplit('\n').filter(|l| is_error(l) && counts(cut(l, LINE))).take(most).map(line).collect()
}

/// `started`: written when the goggles started, and never again
fn is_of_now(file: &Path, up: i64, started: &Path) -> bool {
    let at = |file: &Path| fs::metadata(file).and_then(|m| m.modified()).ok();
    let Some(written) = at(file) else { return false };
    // later than now: a clock was set. And one that was set forward since makes the log older than it is, and the start as well
    let is_young = written.elapsed().map_or(true, |ago| ago.as_millis() <= u128::try_from(up).unwrap_or(0));
    is_young || at(started).is_some_and(|start| written >= start)
}

/// One more error for a list that is the newest first; those without a time come after the others
pub fn note(list: &mut Vec<Line>, most: usize, line: &Line) {
    let at = list.partition_point(|l| (&l.day, &l.time) >= (&line.day, &line.time));
    if at < most {
        list.insert(at, line.clone());
        list.truncate(most);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "2026-12-27T13:43:25.075Z W home[3448] popup: another app has one open\n\
                        2026-12-27T13:43:25.076Z I home[3448] closed\n\n\
                        2026-12-27T13:43:40.462Z E core.display[3073] no [room] left\n";

    #[test]
    fn the_newest_first() {
        let all = parse(TEXT, Level::Info, "");
        let first = Line { level: Level::Error, day: "2026-12-27".into(), time: "13:43:40".into(), who: "core.display".into(), text: "no [room] left".into() };
        assert_eq!((all.lines.len(), &all.lines[0]), (3, &first));
        assert_eq!(all.names, ["core.display", "home"]);
    }

    #[test]
    fn what_is_asked_for() {
        let errors = parse(TEXT, Level::Error, "");
        assert_eq!((errors.lines.len(), errors.names.len()), (1, 2));
        let home = parse(TEXT, Level::Info, "home");
        assert_eq!((home.lines.len(), home.names.len(), &*home.lines[0].text), (2, 2, "closed"));
    }

    #[test]
    fn a_part_s_own_log() {
        let l = parse("120 tuner ready\n340 weak signal\ncannot lock\n12\n", Level::Info, "");
        let seen: Vec<_> = l.lines.iter().map(|l| (l.level, &*l.text, &*l.who)).collect();
        assert_eq!(seen, [(Level::Info, "12", ""), (Level::Error, "cannot lock", ""), (Level::Warning, "weak signal", ""), (Level::Info, "tuner ready", "")]);
    }

    /// fpvOS closes each of its runs with the first of these
    #[test]
    fn numbers_of_a_summary_are_no_errors() {
        let level = |text: &str| parse(text, Level::Info, "").lines[0].level;
        for text in [
            "join: pictures received=0 dropped=0 refused=0 decoded=0 shown=0 skipped=0 errors=0",
            "join: pictures received=912 dropped=3 refused=2 decoded=900 shown=899 skipped=1 errors=4",
            "120 closed, failed=0, error=0",
        ] {
            assert_eq!(level(text), Level::Info, "{text}");
        }
        for text in ["join: error=-5", "error=12", "errno=5 cannot open", "decoder failed errors=0", "refused", "errors=many"] {
            assert_eq!(level(text), Level::Error, "{text}");
        }
    }

    #[test]
    fn the_errors_of_a_log() {
        let file = std::env::temp_dir().join(format!("home-errors-{}", std::process::id()));
        let of = |text: &str, up: i64| {
            fs::write(&file, text).unwrap();
            errors_in(&file, 2, up).iter().map(|l| l.text.clone()).collect::<Vec<_>>()
        };
        let long = 100_000;
        let dated = |level: char, text: &str| format!("2026-12-27T13:43:25.075Z {level} home[3448] {text}\n");
        let all = ["a", "b", "c"].map(|t| dated('E', t)).concat() + &dated('I', "error");
        assert_eq!(of(&all, long), ["c", "b"], "the newest first, by their level alone");
        // without a time only the newest, and only when the log was written since the goggles were started
        assert_eq!(of("cannot lock\ncannot tune\nready\n", long), ["cannot tune"]);
        fs::File::options().write(true).open(&file).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(200)).unwrap();
        assert_eq!((errors_in(&file, 2, 100_000).len(), errors_in(&file, 2, 300_000).len()), (0, 1));
        // read again only when somebody has written
        let mut kept = Errors::default();
        let mut seen = || kept.of_file("log", &file, 2, long).to_vec();
        fs::write(&file, dated('E', "one")).unwrap();
        assert_eq!(seen()[0].text, "one");
        fs::write(&file, dated('E', "one") + &dated('E', "two")).unwrap();
        assert_eq!((seen().len(), &*seen()[0].text), (2, "two"));
        fs::remove_file(&file).unwrap();
        assert!(seen().is_empty() && errors_in(&file, 2, long).is_empty());
    }

    /// One without a time hides none that has one
    #[test]
    fn an_error_without_a_time_hides_no_other() {
        let file = std::env::temp_dir().join(format!("home-errors-mixed-{}", std::process::id()));
        let dated = "2026-12-27T13:43:25.075Z E home[3448] dated\n";
        fs::write(&file, format!("{dated}cannot lock\ncannot tune\n")).unwrap();
        let of = |most: usize, up: i64| errors_in(&file, most, up).into_iter().map(|l| l.text).collect::<Vec<_>>();
        assert_eq!(of(2, 100_000), ["cannot tune", "dated"]);
        fs::File::options().write(true).open(&file).unwrap().set_modified(SystemTime::now() - std::time::Duration::from_secs(200)).unwrap();
        assert_eq!(of(2, 100_000), ["dated"], "of an earlier start");
        fs::remove_file(&file).unwrap();
    }

    /// The goggles learn the time after their start: a log of this start is then a year old
    #[test]
    fn a_clock_that_was_set_hides_no_error() {
        let file = |name: &str, ago: u64| {
            let file = std::env::temp_dir().join(format!("home-clock-{name}-{}", std::process::id()));
            fs::write(&file, "x").unwrap();
            fs::File::options().write(true).open(&file).unwrap().set_modified(SystemTime::now() - std::time::Duration::from_secs(ago)).unwrap();
            file
        };
        let (before, started, since) = (file("before", 9_000_200), file("started", 9_000_100), file("since", 9_000_000));
        let up = 160_000;
        assert_eq!([&before, &since].map(|f| is_of_now(f, up, &started)), [false, true]);
        assert!(!is_of_now(&since, up, Path::new("/none")), "nobody knows");
        [before, started, since].iter().for_each(|f| fs::remove_file(f).unwrap());
    }

    #[test]
    fn half_a_head_is_a_text() {
        for text in ["2026-12-27T13:43:25.075Z W home", "2026-12-27", "T", "2026-12-27T13:43:25.075Z", "2026-12-27T13:43:25.075Z É"] {
            assert_eq!(*parse(text, Level::Info, "").lines, [Line { text: text.into(), ..Line::default() }]);
        }
    }

    #[test]
    fn long_ones_are_cut_between_characters() {
        let long = "°".repeat(1000);
        assert_eq!(parse(&long, Level::Info, "").lines[0].text, "°".repeat(super::TEXT / 2));
    }

    #[test]
    fn a_list_of_errors() {
        let at = |time: &str| Line { time: time.into(), ..Line::default() };
        let mut list = Vec::new();
        for time in ["", "10", "11", ""] {
            note(&mut list, 2, &at(time));
        }
        assert_eq!(list, [at("11"), at("10")]);
    }

    #[test]
    fn the_newest_of_many() {
        let text: String = (0..MOST + 5).map(|i| format!("2026-12-27T13:43:25.076Z I a{}[1] {i}\n", i % 40)).collect();
        let all = parse(&text, Level::Info, "");
        assert_eq!((all.lines.len(), all.names.len()), (MOST, NAMES));
        assert_eq!((&*all.lines[0].text, &*all.lines[MOST - 1].text), ("204", "5"));
    }
}
