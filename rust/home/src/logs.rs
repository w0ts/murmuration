//! The newest lines of a log, for people. The shared log, or one that a part keeps for itself: read as tinkerglass's console
//! reads them, levels included.

use std::fs;
use std::os::unix::fs::FileExt;
use std::path::Path;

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

/// "2026-12-27T13:43:25.075Z W home[3448] text"
fn with_head(line: &str) -> Option<Line> {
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
    let text = rest.strip_prefix(']')?.trim_ascii_start();
    Some(Line { level, day: day.into(), time: time.into(), who: who.into(), text: cut(text, TEXT).into() })
}

/// A line without a level: guessed from its words, as the console does
fn guess(line: &str) -> Level {
    let has = |words: &[&str]| words.iter().any(|w| line.contains(w));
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
    with_head(line).unwrap_or_else(|| {
        // milliseconds in front say nothing
        let text = run(line, usize::MAX, |c| c.is_ascii_digit()).and_then(|(_, rest)| rest.strip_prefix(' '));
        Line { level: guess(line), text: cut(text.unwrap_or(line), TEXT).into(), ..Line::default() }
    })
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

/// `path`: as on the goggles
pub fn load(path: &str, level: Level, who: &str) -> Logs {
    let file = tg::path(path);
    // a new file was begun a moment ago: the one before it too
    let begun = fs::metadata(&file).is_ok_and(|m| m.len() < TAIL / 2);
    let mut bytes = if begun { tail(&tg::path(&format!("{path}.1")), TAIL / 2) } else { Vec::new() };
    bytes.extend(tail(&file, TAIL - bytes.len() as u64));
    parse(&String::from_utf8_lossy(&bytes).replace('\0', " "), level, who)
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
