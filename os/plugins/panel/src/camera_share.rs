//! Whether the front cameras stay open while somebody watches the goggles' view. For Home, the sharing service and the TV's alike, each reads
//! it once when it starts. On no page: it is the way back to how it was before, without a new package.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

/// In the folder of the settings. One line, `camera_share=0` or `camera_share=1`.
pub const FILE: &str = "config/camera_share.conf";
const ON: &str = "camera_share=1";

/// `data`: `/data/tinkerglass` on the goggles. As delivered there is no file, and it is on. Anything in it but a sure "on" is off, as well
/// as a file that cannot be read: off is what was always so.
pub fn is_on(data: &Path) -> bool {
    match fs::read_to_string(data.join(FILE)) {
        Ok(text) => text.trim() == ON,
        Err(e) => e.kind() == ErrorKind::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_without_a_file_and_off_when_unsure() {
        let data = std::env::temp_dir().join(format!("tg-camera-share-{}", std::process::id()));
        fs::create_dir_all(data.join("config")).unwrap();
        assert!(is_on(&data));
        let file = data.join(FILE);
        for (text, is) in [
            ("camera_share=1\n", true),
            ("camera_share=0\n", false),
            ("camera_sha", false),
            ("", false),
        ] {
            fs::write(&file, text).unwrap();
            assert_eq!(is_on(&data), is, "{text:?}");
        }
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(!is_on(&data), "it cannot be read");
        fs::remove_dir_all(&data).unwrap();
    }
}
