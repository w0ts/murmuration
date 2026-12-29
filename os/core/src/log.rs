//! What we print goes into tinkerglass' log, in its form: Home and the PC programs show that one. As there, a file that
//! is full becomes `.1`.

use std::fs::{self, OpenOptions};
use std::io::{self, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tg_core::{limit, FAILED};

const FULL: u64 = 256 * 1024;
const LINE: usize = 400;
/// In a second; a line then says how many are missing.
const LINES: u32 = 50;

static WRITER: OnceLock<std::sync::Mutex<Option<JoinHandle<()>>>> = OnceLock::new();

/// From here on everything this program prints as an error, also why it crashed.
pub fn here(file: &Path) -> io::Result<()> {
    let (from, to) = io::pipe()?;
    // the file must be possible: else the errors stay where they were
    OpenOptions::new().create(true).append(true).open(file)?;
    rustix::stdio::dup2_stderr(&to)?;
    let file = PathBuf::from(file);
    let writer = thread::spawn(move || {
        let (mut second, mut lines) = (Instant::now(), 0);
        limit::lines(BufReader::new(from), |line| {
            if second.elapsed() >= Duration::from_secs(1) {
                if lines > LINES {
                    write(&file, 'W', &format!("{} lines left out", lines - LINES));
                }
                (second, lines) = (Instant::now(), 0);
            }
            lines += 1;
            if lines <= LINES {
                write(&file, level(line), line);
            }
        });
    });
    WRITER.get_or_init(Default::default);
    if let Some(mut slot) = WRITER.get().and_then(|w| w.lock().ok()) {
        *slot = Some(writer);
    }
    Ok(())
}

/// Before the program ends: what was printed is written.
pub fn finish() {
    let writer = WRITER
        .get()
        .and_then(|w| w.lock().ok())
        .and_then(|mut w| w.take());
    let Some(writer) = writer else { return };
    let closed = fs::File::open("/dev/null").and_then(|null| Ok(rustix::stdio::dup2_stderr(null)?));
    // a plugin's program may still hold the other side, so not for ever
    let by = Instant::now() + Duration::from_millis(300);
    while closed.is_ok() && !writer.is_finished() && Instant::now() < by {
        thread::sleep(Duration::from_millis(5));
    }
}

fn level(line: &str) -> char {
    let failed = line
        .split_once(": ")
        .is_some_and(|(_, rest)| rest.starts_with(FAILED));
    if failed {
        'W'
    } else {
        'I'
    }
}

/// There is nobody to tell when it fails.
fn write(path: &Path, level: char, text: &str) {
    let text: String = text.chars().take(LINE).collect();
    let line = format!("{} {level} core[{}] {text}\n", now(), std::process::id());
    if fs::metadata(path).is_ok_and(|m| m.len() > FULL) {
        let mut old = path.as_os_str().to_owned();
        old.push(".1");
        // another program may have done it already
        let _ = fs::rename(path, old);
    }
    let file = OpenOptions::new().create(true).append(true).open(path);
    let _ = file.and_then(|mut f| f.write_all(line.as_bytes()));
}

/// `2026-12-27T14:43:03.426Z`
fn now() -> String {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let (seconds, ms) = (since.as_secs(), since.subsec_millis());
    let (days, rest) = (seconds / 86400, seconds % 86400);
    let (y, m, d) = date(days);
    let (h, min, s) = (rest / 3600, rest / 60 % 60, rest % 60);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}.{ms:03}Z")
}

/// Days since 1970, by Howard Hinnant's `civil_from_days`
fn date(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        yoe + era * 400 + u64::from(m <= 2),
        m,
        doy - (153 * mp + 2) / 5 + 1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_failure_is_a_warning() {
        assert_eq!(level(&format!("airdrop: {FAILED}It hung")), 'W');
        assert_eq!(level("airdrop: on"), 'I');
        assert_eq!(level("airdrop: serving failed: later"), 'I');
        assert_eq!(level(""), 'I');
    }
}
