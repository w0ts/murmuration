//! What Analog itself says of the picture on the panel. Once it draws into the picture that is there, the display counts refreshes and not
//! pictures: they go on even when it stands still. Only Analog knows which of its rows came later than the panel showed them, and it
//! writes that down every 10 seconds.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// `TG_PATH_ANALOG_DIR` and `flight_log` of Analog.
const LOG: &str = "data/tinkerglass/data/analog/radio.log";
/// Two or three of its lines.
const END: u64 = 3000;
const KEY: &str = "late at the panel: ";

/// Of about 600 pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Late {
    pub late: u64,
    pub of: u64,
}

pub struct Flight {
    log: PathBuf,
    last: Option<String>,
}

impl Flight {
    /// What stands there now is old.
    pub fn new(root: &Path) -> Self {
        let mut this = Flight {
            log: root.join(LOG),
            last: None,
        };
        this.look();
        this
    }

    /// `Some`: it wrote one more since the last look.
    pub fn look(&mut self) -> Option<Late> {
        let text = end(&self.log)?;
        let line = text.lines().rfind(|l| l.contains(KEY))?;
        if self.last.as_deref() == Some(line) {
            return None;
        }
        let late = parse(line)?;
        self.last = Some(line.into());
        Some(late)
    }
}

fn end(log: &Path) -> Option<String> {
    let mut file = File::open(log).ok()?;
    let from = file.metadata().ok()?.len().saturating_sub(END);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = vec![];
    file.take(END).read_to_end(&mut bytes).ok()?;
    // somewhere in a line: the rest of an old one would look like a new one
    let first = if from > 0 {
        bytes.iter().position(|b| *b == b'\n')? + 1
    } else {
        0
    };
    let whole = bytes.iter().rposition(|b| *b == b'\n')?;
    Some(String::from_utf8_lossy(bytes.get(first..whole)?).into_owned())
}

/// `late at the panel: 1 of 590 clear fields (2 groups of rows, 0.31 ms at most), 0 of 9 noisy ones (0, 0.00 ms)`
fn parse(line: &str) -> Option<Late> {
    let (_, rest) = line.split_once(KEY)?;
    let two = |text: &str| {
        let mut words = text.split(' ');
        let late: u64 = words.next()?.parse().ok()?;
        let of = words.nth(1)?.parse().ok()?;
        Some(Late { late, of })
    };
    let clear = two(rest)?;
    let noisy = rest.split_once("), ").and_then(|(_, rest)| two(rest));
    let noisy = noisy.unwrap_or_default();
    Some(Late {
        late: clear.late + noisy.late,
        of: clear.of + noisy.of,
    })
}
