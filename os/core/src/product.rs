//! What this is called, and which version of it runs: one line for Home, right after the greeting. See `CHANNEL.md`.

use std::fs;
use std::path::Path;

/// The one place for the name. A program of another version of ours says its own.
const NAME: &str = include_str!("../../package/NAME");
/// Below the folder of a version; what tinkerglass itself goes by.
const INDEX: &str = "index";
/// Ours is `<version>/mods/screencast/bin/tinkerglass_core`.
const UP: usize = 4;

/// `product⇥name⇥version`. The version is empty where there is none: in tests and the simulator.
pub fn line(program: &Path) -> String {
    let version = program
        .ancestors()
        .nth(UP)
        .and_then(|folder| fs::read_to_string(folder.join(INDEX)).ok())
        .and_then(|index| version(&index).map(str::to_owned));
    format!(
        "product\t{}\t{}\n",
        NAME.trim(),
        version.unwrap_or_default()
    )
}

fn version(index: &str) -> Option<&str> {
    let found = index.lines().find_map(|l| l.strip_prefix("version "))?;
    let fine = !found.is_empty()
        && found.len() <= 64
        && found
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b));
    fine.then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_a_line_of_the_index() {
        let index = "tinkerglass-index 1\nversion 0.6.0-dev.analog\nid 12345678\nfile bin/tgd 0755 exec 00 1\n";
        assert_eq!(version(index), Some("0.6.0-dev.analog"));
        for bad in ["", "version \n", "version 1\t2\n", "tinkerglass-index 1\n"] {
            assert_eq!(version(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_name_is_one_field() {
        let line = line(Path::new("/nowhere"));
        assert_eq!(line.matches('\t').count(), 2);
        assert_eq!(line.lines().count(), 1);
        assert!(
            line.starts_with(&format!("product\t{}\t", NAME.trim())) && !NAME.trim().is_empty()
        );
    }
}
