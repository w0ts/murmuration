//! Numbers in what others write, and our own lines for the log.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

/// The whole number at the start, as C's atoll: nothing there is 0. One that is too large is the largest
pub fn number(text: &[u8]) -> i64 {
    let text = text.trim_ascii_start();
    let (minus, digits) = match text {
        [b'-', rest @ ..] => (true, rest),
        [b'+', rest @ ..] => (false, rest),
        _ => (false, text),
    };
    let digits = digits.iter().take_while(|b| b.is_ascii_digit());
    let n = digits.fold(0i64, |n, b| n.saturating_mul(10).saturating_add(i64::from(b - b'0')));
    if minus {
        -n
    } else {
        n
    }
}

/// The number behind the first `key`
pub fn after(text: &[u8], key: &[u8]) -> Option<i64> {
    text.windows(key.len()).position(|w| w == key).map(|at| number(&text[at + key.len()..]))
}

/// So much of a file at most. None: it cannot be read, or is empty
pub fn read(path: &Path, most: u64) -> Option<Vec<u8>> {
    let mut text = Vec::new();
    File::open(path).ok()?.take(most).read_to_end(&mut text).ok()?;
    (!text.is_empty()).then_some(text)
}

/// A line for the log, in one piece. Without a log it plays all the same
pub fn log(line: &str) {
    let _ = io::stderr().write_all(format!("{line}\n").as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        for (text, n) in [("", 0), ("x", 0), (" 12 kB", 12), ("-7", -7), ("+7", 7), ("99999999999999999999", i64::MAX), ("-", 0)] {
            assert_eq!(number(text.as_bytes()), n, "{text}");
        }
        assert_eq!(after(b"A: 1\nB:   22 kB\n", b"B:"), Some(22));
        assert_eq!(after(b"A: 1\n", b"B:"), None);
    }
}
