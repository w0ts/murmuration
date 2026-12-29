//! run/ is in memory. Where that was refused at power-on it lies on /data: with no room there, the request that ends a receiver
//! could not be written any more, and only power-off would end it.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use home_ui::tg;

use crate::storage::OWN_BYTES;

/// A receiver may start, and could be ended again
pub(super) fn can_be_ended(root: &Path) -> bool {
    let device = |path: &Path| fs::metadata(path).ok().map(|m| m.dev());
    let in_memory = device(&root.join("run")) != device(root);
    in_memory || tg::room(root).is_none_or(|room| enough(room.left))
}

fn enough(left: f64) -> bool {
    left >= OWN_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn nearly_full() {
        assert_eq!([0.0, 3.9e6, 4e6, 1e9].map(enough), [false, false, true, true]);
        let d = Folder::new("full");
        fs::create_dir(d.path("run")).unwrap();
        assert!(can_be_ended(&d.path("")), "there is room where the tests run");
    }
}
