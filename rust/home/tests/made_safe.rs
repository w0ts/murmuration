//! What outlasts a power cut. The test runs itself again with made_safe.c before the C library, which writes down what is made safe and when.
//! Only on Linux, as the goggles are: on a Mac Rust makes files safe in another way
#![cfg(target_os = "linux")]

use std::path::Path;
use std::process::Command;
use std::{env, fs};

use home_pages::fleet;

const LIST: &str = "craft=analog|R5|Swift 75\n";

/// The file, then its name, then the folder that has the name: else a power cut leaves half a list, or brings the old one back
#[test]
fn the_list_of_aircraft() {
    if let Some(folder) = env::var_os("MADE_SAFE_IN") {
        fleet::parse(LIST).store(&Path::new(&folder).join("aircraft")).unwrap();
        return;
    }
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("made-safe");
    let _ = fs::remove_dir_all(&root);
    let (folder, said, library) = (root.join("home"), root.join("said"), root.join("made_safe.so"));
    fs::create_dir_all(&folder).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/made_safe.c");
    let mut cc = Command::new("cc");
    cc.args(["-std=gnu11", "-O1", "-Wall", "-Wextra", "-Werror", "-shared", "-fPIC", "-o"]).arg(&library).arg(source).arg("-ldl");
    assert!(cc.status().unwrap().success());
    let mut again = Command::new(env::current_exe().unwrap());
    again.args(["--exact", "the_list_of_aircraft"]).env("LD_PRELOAD", &library).env("MADE_SAFE", &said).env("MADE_SAFE_IN", &folder);
    assert!(again.output().unwrap().status.success());
    assert_eq!(fs::read_to_string(&said).unwrap(), "safe aircraft.tmp\nname aircraft\nsafe home\n");
    assert_eq!(fleet::load(&folder.join("aircraft")), fleet::parse(LIST));
    fs::remove_dir_all(&root).unwrap();
}
