//! What this is called, and which version of it runs: one line for Home, right after the greeting. See `CHANNEL.md`.

use std::path::Path;

use tg_plugin::version;

/// The one place for the name. A program of another version of ours says its own.
const NAME: &str = include_str!("../../package/NAME");

/// `product⇥name⇥version`. The version is empty where there is none: in tests and the simulator.
pub fn line(program: &Path) -> String {
    let version = version::of(program);
    format!(
        "product\t{}\t{}\n",
        NAME.trim(),
        version.unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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
