//! The goggles' name in the file that tinkerglass's start program reads for the USB cable.

use std::path::Path;
use std::{env, fs};

use tg_core::{GogglesName, Limits, Places, Supervisor};

/// With these choices; no plugin has to be there.
fn core(dir: &Path, choices: &str) -> Supervisor {
    fs::write(dir.join("choices.json"), choices).unwrap();
    let places = Places {
        plugins: dir.join("plugins"),
        pack: dir.join("pack"),
        choices: dir.join("choices.json"),
        folders: dir.join("run"),
        errors: None,
    };
    Supervisor::open(places, Limits::default()).unwrap()
}

#[test]
fn it_is_kept_clean_and_alone_and_written_only_when_it_changes() {
    let dir = env::temp_dir().join(format!("goggles-name-{}", std::process::id()));
    fs::create_dir_all(dir.join("plugins")).unwrap();
    let file = dir.join("goggles_name");
    let read = || fs::read_to_string(&file).unwrap();
    let mut name = GogglesName::new(&dir);
    name.step(&core(&dir, "{}"));
    assert_eq!(read(), "Goggles\n", "nobody chose one");
    let mia = r#"{"settings":{"network":{"name":" Mia's; $(x) é ","psk":"made up 1"}}}"#;
    name.step(&core(&dir, mia));
    assert_eq!(read(), "Mia's x é\n", "and no password");
    fs::write(&file, "untouched").unwrap();
    name.step(&core(&dir, mia));
    assert_eq!(read(), "untouched");
    // the next start looks at the file itself
    GogglesName::new(&dir).step(&core(&dir, mia));
    assert_eq!(read(), "Mia's x é\n");
    fs::remove_dir_all(&dir).unwrap();
    name.step(&core_gone(&dir));
    assert!(!file.exists(), "it cannot be written: the core goes on");
}

fn core_gone(dir: &Path) -> Supervisor {
    fs::create_dir_all(dir.join("plugins")).unwrap();
    let core = core(dir, "{}");
    fs::remove_dir_all(dir).unwrap();
    core
}
