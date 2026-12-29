//! What programs print, so that none of them fills the log or our memory.

use std::io::{BufRead, ErrorKind};
use std::time::{Duration, Instant};

/// The rest of a longer line is left out.
const LINE: usize = 400;
/// A plugin may say this much at once, and afterwards a line each [`AGAIN`]. Less than all together may in a second (log.rs):
/// one that shouts leaves room for the others.
const AT_ONCE: u32 = 40;
const AGAIN: Duration = Duration::from_secs(1);

/// How much one plugin says.
pub struct Limit {
    left: u32,
    since: Instant,
    missed: u32,
}

impl Limit {
    pub fn new(now: Instant) -> Self {
        Limit {
            left: AT_ONCE,
            since: now,
            missed: 0,
        }
    }

    /// `None`: this line is too much. Else how many were left out before it.
    pub fn next(&mut self, now: Instant) -> Option<u32> {
        let more = now.duration_since(self.since).as_secs() / AGAIN.as_secs();
        let more = u32::try_from(more).unwrap_or(AT_ONCE);
        self.since += AGAIN * more;
        self.left = self.left.saturating_add(more).min(AT_ONCE);
        if self.left == 0 {
            self.missed = self.missed.saturating_add(1);
            return None;
        }
        self.left -= 1;
        Some(self.missed())
    }

    /// Since the last time.
    pub fn missed(&mut self) -> u32 {
        std::mem::take(&mut self.missed)
    }

    /// Prints it as the plugin's.
    pub fn say(&mut self, id: &str, text: &str) {
        if let Some(missed) = self.next(Instant::now()) {
            tell_missed(id, missed);
            eprintln!("{id}: {text}");
        }
    }
}

pub fn tell_missed(id: &str, missed: u32) {
    if missed > 0 {
        eprintln!("{id}: {missed} lines left out");
    }
}

/// Each line until the other side is closed. One without an end takes no more room than any other.
pub fn lines(mut from: impl BufRead, mut each: impl FnMut(&str)) {
    let mut line: Vec<u8> = vec![];
    loop {
        let got = match from.fill_buf() {
            Ok(got) => got,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        if got.is_empty() {
            break;
        }
        let end = got.iter().position(|b| *b == b'\n');
        let part = &got[..end.unwrap_or(got.len())];
        line.extend(part.iter().take(LINE.saturating_sub(line.len())));
        let used = end.map_or(got.len(), |e| e + 1);
        from.consume(used);
        if end.is_some() {
            each(&String::from_utf8_lossy(&line));
            line.clear();
        }
    }
    if !line.is_empty() {
        each(&String::from_utf8_lossy(&line));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flood_is_cut_and_counted() {
        let begun = Instant::now();
        let mut limit = Limit::new(begun);
        let said = (0..1000).filter(|_| limit.next(begun).is_some()).count();
        assert_eq!(said, 40);
        assert_eq!(limit.next(begun + AGAIN * 2), Some(960));
        assert_eq!(limit.next(begun + AGAIN * 2), Some(0));
        assert_eq!(limit.next(begun + AGAIN * 2), None);
        let later = begun + AGAIN * 100_000;
        let said = (0..1000).filter(|_| limit.next(later).is_some()).count();
        assert_eq!(said, 40, "a long silence is not saved up");
    }

    #[test]
    fn a_line_without_an_end_takes_no_room() {
        let long = "x".repeat(5000);
        let text = format!("one\n\n{long}\ntwo\nrest");
        let mut got = vec![];
        lines(std::io::BufReader::with_capacity(7, text.as_bytes()), |l| {
            got.push(l.to_string())
        });
        assert_eq!(got, ["one", "", &long[..LINE], "two", "rest"]);
    }
}
