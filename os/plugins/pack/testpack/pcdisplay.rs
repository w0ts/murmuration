//! PC Display on this computer: its program is a script in the test's folder.

use std::path::Path;
use std::sync::Arc;

use plugin_pcdisplay::{Bridge, Place, Places};

use crate::{test_folder, Here};

impl Place for Here {
    fn find(own: &Path) -> Places {
        let test = test_folder(own);
        Places {
            root: test.into(),
            bridge: Bridge {
                program: test.join("bridge"),
                run: test.join("run"),
                hurry: Arc::default(),
            },
        }
    }
}
