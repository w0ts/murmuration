//! What opens or records something, out of a settings file that is damaged or cannot be read: closed, and it stays so. Read and written by the
//! core's own code, with mod.json's own values
use home_pages::parts::{Part, Parts};
use std::{fs, os::unix::fs::PermissionsExt, path::Path};

const CLOSED: [&str; 4] = ["recording_gps", "dji_receiver", "dji_strip", "see_through"];
const MOD: &str = include_str!("../../../mods/home/mod.json");

/// The lines of the list for one of Home's switches, as the installer makes them of mod.json
fn lines(key: &str) -> String {
    let about = MOD.split_once(&format!("\"{key}\": {{")).unwrap().1.split_once('}').unwrap().0;
    let is = |name: &str| about.split_once(&format!("\"{name}\": ")).map(|(_, v)| u8::from(v.starts_with("true")));
    let unsure = is("unsure").map(|v| format!("unsure\thome\t{key}\t{v}\n")).unwrap_or_default();
    format!("bool\thome\t{key}\t{}\t{key}\nlive\thome\t{key}\n{unsure}help\thome\t{key}\tHelp\n", is("default").unwrap())
}

fn home() -> Part {
    let mut all = Parts::load();
    let mut p = std::mem::take(all.list.iter_mut().find(|p| p.id == "home").unwrap());
    p.look_at_settings();
    p
}

fn values(p: &Part) -> Vec<&str> {
    CLOSED.iter().map(|key| &*p.fields.iter().find(|f| f.key == *key).unwrap().value).collect()
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn closed_while_unsure() {
    let root = std::env::temp_dir().join(format!("unsure-{}", std::process::id()));
    std::env::set_var("TG_ROOT", &root);
    let current = root.join("vendor/tinkerglass/current");
    put(&current.join("index"), "tinkerglass-index 1\nmod home 1.0.0 mod\n");
    let list: String = CLOSED.iter().map(|key| lines(key)).collect();
    put(&current.join("settings"), &format!("tinkerglass-settings\t1\nmod\thome\tHome\n{list}int\thome\tvolume\t50\tVolume\t0|100|1|\n"));
    let file = root.join("data/tinkerglass/config/home.conf");
    assert_eq!(values(&home()), ["on"; 4], "no file: as delivered");
    let on = CLOSED.map(|key| format!("{key}=1\n")).concat();
    put(&file, &on);
    assert_eq!(values(&home()), ["on"; 4]);
    fs::set_permissions(&file, fs::Permissions::from_mode(0)).unwrap();
    assert_eq!(values(&home()), ["off"; 4], "cannot be read");
    assert!(home_ui::tg::set("home", "volume", "20").is_err());
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(values(&home()), ["on"; 4], "read again");
    let empty = CLOSED.map(|key| format!("{key}=\n")).concat();
    for text in ["\0".repeat(60), "volume=10\n\0\0\0\0\n".into(), "volume=10\nreco".into(), String::new(), empty] {
        for looked in [true, false] {
            put(&file, &text);
            if looked {
                assert_eq!(values(&home()), ["off"; 4], "{text:?}");
            }
            home_ui::tg::set("home", "volume", "20").unwrap();
            assert_eq!(values(&home()), ["off"; 4], "{text:?}, saved by somebody else, looked at before: {looked}");
        }
        home().set("recording_gps", "on").unwrap();
        assert_eq!(values(&home()), ["on", "off", "off", "off"], "{text:?}, turned on by hand");
    }
    fs::remove_dir_all(root).unwrap();
}
