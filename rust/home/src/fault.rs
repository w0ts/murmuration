//! Why fpvOS did not start or go on, from its status file. Most of it fpvOS tells Home itself (run/radio/why). Only here: that
//! the goggles need a restart, which it finds out up to 25 s after it has ended.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::notes::{field, read};

/// TG_HOME_STATUS_MAX
const MOST: u64 = 2048;

/// Which file it is and when it was written. Not its age: the goggles' clock can jump
type Stamp = (u64, i64, i64);

#[derive(Debug, Default)]
pub struct Fault {
    /// None: this receiver has no such file
    path: Option<PathBuf>,
    before: Option<Stamp>,
    /// For the screen; empty: nothing yet
    pub text: String,
}

fn stamp(path: &Path) -> Option<Stamp> {
    fs::metadata(path).ok().map(|m| (m.ino(), m.mtime(), m.mtime_nsec()))
}

/// Something red, in the words of the page that says "did not start" already
fn words(text: &str) -> Option<String> {
    let of = |key: &str| field(text, key).unwrap_or_default().trim_end_matches('\r');
    let (value, detail) = (of("value"), of("detail"));
    if of("tone") != "red" || value.is_empty() {
        return None;
    }
    Some(match (value, detail) {
        (_, "") => value.into(),
        ("Failed" | "Not started", _) => detail.into(),
        _ => format!("{value}. {detail}"),
    })
}

impl Fault {
    /// `source` is started now. What is in the file already is not about this start
    pub fn begin(root: &Path, source: &str) -> Self {
        let path = (source == "fpvos").then(|| root.join("run").join(source).join("status"));
        Self { before: path.as_deref().and_then(stamp), path, text: String::new() }
    }

    /// The text is new
    pub fn look(&mut self) -> bool {
        let Some(path) = &self.path else { return false };
        let now = stamp(path);
        if now.is_none() || now == self.before {
            return false;
        }
        // one that cannot be read now: again the next time
        let Some(text) = read(path, MOST).filter(|t| !t.is_empty()) else { return false };
        self.before = now;
        let Some(words) = words(&text) else { return false };
        self.text = words;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_words() {
        let red = |value: &str, detail: &str| words(&format!("tone=red\nvalue={value}\ndetail={detail}\nshort=Failed\n"));
        assert_eq!(red("Not started", "Another program has the radio").as_deref(), Some("Another program has the radio"));
        assert_eq!(red("Radio not restored", "Restart the goggles").as_deref(), Some("Radio not restored. Restart the goggles"));
        assert_eq!((red("Failed", "").as_deref(), red("", "x")), (Some("Failed"), None));
        assert_eq!(words("tone=grey\nvalue=Off\n"), None);
    }

    #[test]
    fn only_of_this_start() {
        let d = crate::testing::Folder::new("fault");
        let red = |value: &str, detail: &str| {
            // another file in its place, as the receivers write it
            d.put("run/fpvos/status.new", format!("tone=red\nvalue={value}\ndetail={detail}\n"), 5);
            fs::rename(d.path("run/fpvos/status.new"), d.path("run/fpvos/status")).unwrap();
        };
        let mut f = Fault::begin(&d.path(""), "fpvos");
        assert!(!f.look() && f.text.is_empty());
        red("Not started", "Another program has the radio");
        assert!(f.look() && !f.look());
        assert_eq!(f.text, "Another program has the radio");
        red("Radio not restored", "Restart the goggles");
        assert!(f.look());
        fs::remove_file(d.path("run/fpvos/status")).unwrap();
        assert!(!f.look());
        assert_eq!(f.text, "Radio not restored. Restart the goggles");

        red("Failed", "The radio stopped");
        let mut f = Fault::begin(&d.path(""), "fpvos");
        assert!(!f.look() && f.text.is_empty(), "from the start before");
        red("Failed", "The radio stopped");
        assert!(f.look());
        assert_eq!(f.text, "The radio stopped");

        let mut other = Fault::begin(&d.path(""), "analog");
        red("Failed", "The radio stopped");
        assert!(!other.look() && other.text.is_empty());
    }
}
