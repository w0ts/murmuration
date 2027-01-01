//! The logs, as tinkerglass's console has them: which log, from which level on, by whom, and a line in full.

use std::borrow::Cow;

use home_ui::Key;

use crate::days::here;
use crate::home::{Home, LogView, Place, Wish};
use crate::kit::{BAD, WARN};
use crate::logs::{Level, Line};
use crate::rows::{Page, Row};

const SOURCE: i32 = 1;
const LEVEL: i32 = 2;
const WHO: i32 = 3;
const LINE: i32 = 10;
/// Whose lines
pub(crate) const ALL: &str = "All";

pub(crate) const LEVELS: [Level; 3] = [Level::Info, Level::Warning, Level::Error];

pub(crate) fn shows(level: Level) -> &'static str {
    match level {
        Level::Info => "Everything",
        Level::Warning => "Warnings and errors",
        Level::Error => "Errors",
    }
}

fn color(level: Level) -> Option<u32> {
    match level {
        Level::Info => None,
        Level::Warning => Some(WARN),
        Level::Error => Some(BAD),
    }
}

/// The colour in a word
fn said(e: &Line) -> Cow<'_, str> {
    match e.level {
        Level::Info => (&e.text).into(),
        Level::Warning => format!("Warning: {}", e.text).into(),
        Level::Error => format!("Error: {}", e.text).into(),
    }
}

pub fn page<'a>(h: &'a Home) -> Page<'a> {
    let note = if h.logs.lines.is_empty() { "No entries" } else { "Newest first. Press a line: full text." };
    let mut page = Page::new("Logs", note);
    let choice = |id, label| Row::new(id, label).turns(true);
    let source = h.parts.logs().get(h.log.file).map_or(String::new(), |s| s.name.clone());
    page.rows = vec![choice(SOURCE, "Log").value(source), choice(LEVEL, "Show").value(shows(h.log.level))];
    if !h.logs.names.is_empty() || !h.log.who.is_empty() {
        page.rows.push(choice(WHO, "From").value(if h.log.who.is_empty() { ALL } else { &h.log.who }));
    }
    page.rows.extend((LINE..).zip(&h.logs.lines).map(|(id, e)| {
        let gap = if e.time.is_empty() || e.who.is_empty() { "" } else { " " };
        let [_, time] = here(&e.day, &e.time);
        Row { color: color(e.level), is_log: true, ..Row::new(id, format!("{time}{gap}{}", e.who)).state(said(e)) }
    }));
    page
}

/// Pieces of a line for the width of the page, that end between two words
fn pieces(text: &str) -> Vec<&str> {
    const PIECE: usize = 74;
    let mut rest = text;
    let mut out = Vec::new();
    while !rest.is_empty() {
        let end = if rest.len() <= PIECE {
            rest.len()
        } else {
            let space = rest.as_bytes()[..=PIECE].iter().rposition(|b| *b == b' ').filter(|at| *at >= PIECE / 2);
            space.unwrap_or_else(|| rest.floor_char_boundary(PIECE))
        };
        out.push(&rest[..end]);
        rest = rest[end..].trim_start_matches(' ');
    }
    out
}

pub fn line<'a>(e: &'a Line) -> Page<'a> {
    let title = match e.level {
        Level::Info => "Information",
        Level::Warning => "Warning",
        Level::Error => "Error",
    };
    let when = if e.time.is_empty() { e.day.clone() } else { here(&e.day, &e.time).join(" ") };
    let gap = if e.time.is_empty() || e.who.is_empty() { "" } else { ", " };
    let mut page = Page::new(title, format!("{}{gap}{when}", e.who));
    page.rows = pieces(&e.text).into_iter().map(|p| Row::new(0, p)).collect();
    page
}

fn step(now: usize, of: usize, forward: bool) -> usize {
    (now + if forward { 1 } else { of - 1 }) % of
}

pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    let forward = key != Key::Left;
    let log = h.log.clone();
    let next = match id {
        LINE.. if !forward => return vec![],
        LINE.. => return vec![Wish::Enter(Place::Log, (id - LINE) as usize)],
        SOURCE => LogView { file: step(log.file, h.parts.logs().len(), forward), who: String::new(), ..log },
        LEVEL => LogView { level: LEVELS[step(log.level as usize, LEVELS.len(), forward)], ..log },
        _ => {
            let names = &h.logs.names;
            let now = names.iter().rposition(|n| *n == log.who).map_or(0, |i| i + 1);
            let who = step(now, names.len() + 1, forward).checked_sub(1).map_or(String::new(), |i| names[i].clone());
            LogView { who, ..log }
        }
    };
    vec![Wish::ShowLog(next)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logs::Logs;

    #[test]
    fn a_long_line_in_pieces() {
        let words = "word ".repeat(40);
        let p = pieces(&words);
        assert!(p.iter().all(|s| s.len() <= 74 && !s.starts_with(' ')) && p.len() == 3, "{p:?}");
        assert_eq!(p.join(" ").trim_end(), words.trim_end());
        let whole = "°".repeat(100);
        assert_eq!((pieces(&whole).concat(), pieces("")), (whole.clone(), Vec::<&str>::new()));
    }

    /// Not by the colour alone
    #[test]
    fn a_line_says_what_it_is() {
        let line = |level| Line { level, text: "made up".into(), ..Line::default() };
        let logs = Logs { lines: LEVELS.map(line).into(), names: vec![] };
        let h = Home { logs, ..Home::default() };
        let said: Vec<_> = page(&h).rows.into_iter().filter(|r| r.is_log).map(|r| (r.state.into_owned(), r.color)).collect();
        assert_eq!(said, [("made up".into(), None), ("Warning: made up".into(), Some(WARN)), ("Error: made up".into(), Some(BAD))]);
    }

    #[test]
    fn who_goes_round() {
        let logs = Logs { lines: vec![], names: vec!["a".into(), "b".into()] };
        let who = |who: &str, key| match &press(
            &Home { logs: logs.clone(), log: LogView { who: who.into(), ..LogView::default() }, ..Home::default() },
            WHO,
            key,
        )[..]
        {
            [Wish::ShowLog(l)] => l.who.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!((who("", Key::Ok), who("b", Key::Ok), who("", Key::Left), who("gone", Key::Right)), ("a".into(), "".into(), "b".into(), "a".into()));
    }
}
