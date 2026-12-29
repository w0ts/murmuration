//! Which version of the whole package a program belongs to.

use std::fs;
use std::path::Path;

/// Below the folder of a version; what tinkerglass itself goes by.
const INDEX: &str = "index";
/// Ours are `<version>/mods/screencast/bin/<program>`.
const UP: usize = 4;

/// `None` where there is none: in tests and the simulator.
pub fn of(program: &Path) -> Option<String> {
    let folder = program.ancestors().nth(UP)?;
    let index = fs::read_to_string(folder.join(INDEX)).ok()?;
    version(&index).map(str::to_owned)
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
        assert_eq!(of(Path::new("/nowhere")), None);
    }
}
