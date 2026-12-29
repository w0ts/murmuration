//! ELRS Backpack without its part: the program is a script of the test.

use std::path::{Path, PathBuf};

use plugin_backpack::Place;

use crate::{test_folder, Here};

impl Place for Here {
    fn root(own: &Path) -> PathBuf {
        test_folder(own).into()
    }
}
