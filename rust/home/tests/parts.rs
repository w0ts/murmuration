//! Parts with the files of made-up goggles. A process of its own: TG_ROOT counts for all of it.

use std::fs;
use std::path::PathBuf;

use home_pages::parts::{screen_is_taken, Part, Parts, Press, Tone};

const INDEX: &str = "tinkerglass-index 1\nversion 1.2.3\nid x\nsdk 1.9.0\nmod core.menu 1.0.0 core\nmod sounds 1.3.0 mod\nmod open_ofdm 1.0.0 mod\n";
const SETTINGS: &str = "tinkerglass-settings\t1\n\
    mod\tsounds\tSounds\n\
    enum\tsounds\tsound\tSoft\tSound\tSoft|Hard|Off\nlive\tsounds\tsound\n\
    bool\tsounds\tall\t0\tAll sounds\n\
    string\tsounds\tpass\t\tPassword\nsecret\tsounds\tpass\n\
    int\tsounds\tbroken\t1\tBroken\t5|5|0\n\
    a line of later\tsounds\tx\n\
    mod\tgone\tNot in the index\nbool\tgone\tx\t1\tX\n\
    home\tsounds\t10\tcast\tstatus\tSounds\tIdle\tSwitch it on\n\
    open\tsounds\tsounds.0\tSwitch\n\
    mod\topen_ofdm\tHDZero\n\
    enum\topen_ofdm\trecording\tDJI (30 fps)\tDVR format\tDJI (30 fps)|Lossless (60 fps)|Off\n";
const MENU: &str = "sounds.0\t10\tSwitch\tOn and off\t\tbin/x\ttoggle\ttoggle\tsounds/x.state\n";
const RUN: &str = "data/tinkerglass/run";

struct Goggles(PathBuf);

impl Goggles {
    fn put(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

impl Drop for Goggles {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn of<'a>(all: &'a mut Parts, id: &str) -> &'a mut Part {
    all.list.iter_mut().find(|p| p.id == id).unwrap()
}

fn value(p: &Part, key: &str) -> String {
    p.fields.iter().find(|f| f.key == key).unwrap().value.clone()
}

fn keeps(goggles: &Goggles) {
    let mut all = Parts::load();
    assert_eq!((all.known, &*all.version, &*all.sdk), (true, "1.2.3", "1.9.0"));
    assert_eq!(all.list.iter().map(|p| &*p.id).collect::<Vec<_>>(), ["core.menu", "sounds", "open_ofdm"], "one that is not installed");
    assert_eq!(of(&mut all, "sounds").fields.iter().map(|f| &*f.key).collect::<Vec<_>>(), ["sound", "all", "pass"]);
    let p = of(&mut all, "sounds");
    p.look_at_settings();
    assert_eq!((value(p, "sound"), value(p, "all"), value(p, "pass")), ("Soft".into(), "off".into(), String::new()));
    p.set("sound", "Hard").unwrap();
    p.set("all", "on").unwrap();
    p.set("pass", "secret word").unwrap();
    assert!(p.set("none", "1").is_err());
    let mut all = Parts::load(); // as after a restart
    let p = of(&mut all, "sounds");
    p.look_at_settings();
    assert_eq!((value(p, "sound"), value(p, "all"), value(p, "pass")), ("Hard".into(), "on".into(), "set".into()));
    p.set("sound", "Nonsense").unwrap();
    assert_eq!(value(p, "sound"), "Soft");
    let kept = fs::read_to_string(goggles.0.join("data/tinkerglass/config/sounds.conf")).unwrap();
    assert!(kept.contains("pass=secret word\n"), "{kept}");
}

fn dvr_format(goggles: &Goggles) {
    let said = [
        ("", "DJI (30 fps)"),
        ("recording=Both\n", "Both"),
        ("look=x\nrecording=Lossless (60 fps)\n", "Lossless (60 fps)"),
        ("recording=Off\n", "Off"),
        ("cells=Both\n", "Both"),
        ("cells=Lossless only\n", "Lossless (60 fps)"),
        ("cells=Both\nrecording=Off\n", "Off"),
    ];
    for (file, is) in said {
        goggles.put("data/tinkerglass/config/open_ofdm.conf", file);
        let mut all = Parts::load();
        let p = of(&mut all, "open_ofdm");
        p.look_at_settings();
        assert_eq!(value(p, "recording"), is, "{file:?}");
    }
}

fn runs(goggles: &Goggles, all: &mut Parts) {
    let us = std::process::id();
    assert!(!all.look(0));
    goggles.put(&format!("{RUN}/sounds/status"), &format!("pid={us}\ntone=amber\nvalue=Weak\n"));
    goggles.put(&format!("{RUN}/sounds/x.state"), &format!("{us}\n"));
    assert!(all.look(0) && !all.look(0));
    let p = of(all, "sounds");
    assert_eq!((p.live, p.status.tone, &*p.status.value, p.entries[0].on), (true, Tone::Amber, "Weak", true));
    goggles.put(&format!("{RUN}/sounds/status"), "pid=99999999\nvalue=Old\n");
    assert!(all.look(0));
    assert_eq!((of(all, "sounds").live, &*of(all, "sounds").status.value), (false, ""));
}

fn asks(goggles: &Goggles, all: &mut Parts) {
    let menu = goggles.0.join(RUN).join("menu");
    assert!(of(all, "sounds").entries[0].press(0).is_err() && of(all, "sounds").entries[0].want.is_none());
    fs::create_dir_all(&menu).unwrap();
    let e = &mut of(all, "sounds").entries[0];
    assert_eq!(e.kind, Press::Switch);
    e.press(1000).unwrap();
    e.press(1000).unwrap(); // one is enough
    assert_eq!(e.want, Some(false));
    let asked: Vec<PathBuf> = fs::read_dir(&menu).unwrap().map(|f| f.unwrap().path()).collect();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].file_name().unwrap().to_str().unwrap().starts_with("launch-settings-"));
    assert_eq!(fs::read_to_string(&asked[0]).unwrap(), "sounds.0\n");
    assert!(!all.look(8999) && all.look(9000)); // nothing came of it
    assert_eq!(of(all, "sounds").entries[0].want, None);
}

fn taken(goggles: &Goggles) {
    assert!(!screen_is_taken("sounds"));
    goggles.put(&format!("{RUN}/pcdisplay/status"), &format!("pid={}\n", std::process::id()));
    assert!(screen_is_taken("pcdisplay") && !screen_is_taken("sounds"));
    goggles.put(&format!("{RUN}/display/popup.lock"), "");
    let lock = fs::File::open(goggles.0.join(RUN).join("display/popup.lock")).unwrap();
    assert!(!screen_is_taken("sounds"));
    lock.lock().unwrap();
    assert!(screen_is_taken("sounds"));
}

/// Files that a bad disk or an older system left: no part, and no end of Home
fn nonsense(goggles: &Goggles) {
    goggles.put("vendor/tinkerglass/current/index", "\u{1}\u{2} garbage\nmod\nmod a\n");
    goggles.put("vendor/tinkerglass/current/settings", "mod\nenum\t\t\t\n\n\t\t\nopen\tx\n");
    assert!(Parts::load().list.is_empty());
}

/// The base's index does not know them; their settings and menu come joined with the base's
fn modules(goggles: &Goggles) {
    goggles.put("vendor/tinkerglass/current/index", "version 2\nsdk 1.9.0\nmod core.menu 1 x\n");
    goggles.put("vendor/tinkerglass/current/settings", "");
    goggles
        .put(&format!("{RUN}/modules"), "tinkerglass-modules 1\nran set\nmodule sounds v1.4-0a runs\nmodule rx v2-0b needs start 8\nmodule core v1-0c runs\n");
    goggles.put("data/tinkerglass/modules/core/v1-0c/list", "version 7\nmod core.menu 3 core\nmod core.hub 1.1 core\ndir hub\n");
    goggles.put(&format!("{RUN}/modules.settings"), "bool\tsounds\tall\t1\tAll\nbool\trx\ton\t1\tOn\n");
    let all = Parts::load();
    let is = |p: &Part| (p.id.clone(), p.version.clone(), p.fields.len());
    assert_eq!(
        all.list.iter().map(is).collect::<Vec<_>>(),
        [("core.menu".into(), "1".into(), 0), ("sounds".into(), "1.4".into(), 1), ("core.hub".into(), "1.1".into(), 0)]
    );
    assert_eq!(all.version, "2", "the base's, whatever a module's list says");
    for name in ["modules", "modules.settings"] {
        fs::remove_file(goggles.0.join(RUN).join(name)).unwrap();
    }
}

/// More settings than tinkerglass reads in one call (32), and more than Home keeps (48)
fn many_settings(goggles: &Goggles) {
    for (there, kept) in [(40, 40), (60, 48)] {
        let settings: String = (0..there).map(|i| format!("enum\tmany\tk{i}\tA\tK\tA|B\n")).collect();
        goggles.put("vendor/tinkerglass/current/index", "tinkerglass-index 1\nmod many 1.0.0 mod\n");
        goggles.put("vendor/tinkerglass/current/settings", &format!("tinkerglass-settings\t1\nmod\tmany\tMany\n{settings}"));
        goggles.put("data/tinkerglass/config/many.conf", "k0=B\nk31=B\nk32=B\nk39=B\n");
        let mut all = Parts::load();
        let p = of(&mut all, "many");
        p.look_at_settings();
        assert_eq!(p.fields.len(), kept);
        for (i, f) in p.fields.iter().enumerate() {
            let is = if [0, 31, 32, 39].contains(&i) { "B" } else { "A" };
            assert_eq!((&*f.key, &*f.value), (&*format!("k{i}"), is));
        }
    }
}

/// On as delivered. Off as long as nobody can say what its file has said, and from then on, also after a restart, until somebody turns it on
fn front_camera(goggles: &Goggles) {
    const FILE: &str = "data/tinkerglass/config/home.conf";
    const OTHER: &str = "bool\thome\tradio_call\t0\tCall by radio\n";
    goggles.put("vendor/tinkerglass/current/index", "tinkerglass-index 1\nmod home 1.0.0 mod\n");
    goggles.put("vendor/tinkerglass/current/settings", &format!("tinkerglass-settings\t1\nmod\thome\tHome\nbool\thome\tsee_through\t1\tFront camera\n{OTHER}"));
    let file = goggles.0.join(FILE);
    let read = || fs::read_to_string(&file).unwrap();
    // as after a restart
    let begins = || {
        let mut all = Parts::load();
        let mut p = std::mem::take(of(&mut all, "home"));
        p.look_at_settings();
        p
    };
    let is = |p: &Part| value(p, "see_through");
    let away = || {
        for f in fs::read_dir(file.parent().unwrap()).unwrap().map(|f| f.unwrap().path()) {
            if f.file_name().unwrap().to_str().unwrap().starts_with("home.conf") {
                fs::remove_file(f).unwrap();
            }
        }
    };
    // no file, and whole ones: nothing else is written into them
    assert_eq!((is(&begins()), file.exists()), ("on".into(), false));
    for (text, said) in
        [("volume=20\n", "on"), ("# mine\n\nvolume=20\n", "on"), ("see_through=1\n", "on"), ("see_through=0\n", "off"), ("volume=20\nsee_through=off\n", "off")]
    {
        goggles.put(FILE, text);
        assert_eq!((is(&begins()), read()), (said.into(), text.into()), "{text:?}");
        let mut p = begins();
        p.set("radio_call", "on").unwrap();
        assert_eq!((is(&p), is(&begins())), (said.into(), said.into()), "{text:?}");
    }
    away();
    // damaged, with an "off" in it that can still be read or not; or without a value that it can have
    let zeros = "\0".repeat(30);
    let bad = [
        String::new(),
        zeros.clone(),
        format!("volume=20\n{zeros}\nsee_through=0\n"),
        format!("{zeros}see_through=0\n"),
        "volume=20\nsee_thr".into(),
        "volume=20\nsee_through=".into(),
        "volume=2".into(),
        // cut off, and written to since
        "volume=20\nsee_thr\nradio_call=0\n".into(),
        "see_through=\nvolume=20\n".into(),
        "see_through=2\n".into(),
        "see_through=0\r\n".into(),
        "nothing\n".into(),
        format!("see_through=0\n{}", "x=y\n".repeat(3000)),
    ];
    for text in &bad {
        let said = &text[..text.len().min(60)];
        // looked at and no more; then the core writes another setting, as for the link; then a restart
        goggles.put(FILE, text);
        assert_eq!(is(&begins()), "off", "{said:?}");
        home_ui::tg::set("home", "radio_call", "1").unwrap();
        let mut p = begins();
        assert_eq!((is(&p), value(&p, "radio_call")), ("off".into(), "on".into()), "{said:?}, after a change by somebody else");
        // turned on it stays so
        p.set("see_through", "on").unwrap();
        assert_eq!((is(&p), is(&begins())), ("on".into(), "on".into()), "{said:?}");
        away();
        // damaged while Home runs, and the next change is another setting
        let mut p = begins();
        goggles.put(FILE, text);
        p.set("radio_call", "on").unwrap();
        assert_eq!((is(&p), is(&begins())), ("off".into(), "off".into()), "{said:?}, after a change");
        assert!(read().contains("see_through=0\n") && !read().contains('\0'), "{said:?}");
        away();
        // damaged, and turned on by hand at once
        goggles.put(FILE, text);
        begins().set("see_through", "on").unwrap();
        assert_eq!(is(&begins()), "on", "{said:?}");
        away();
    }
    // the storage does not give it for a while: nothing is written, and then it counts again
    let mut p = begins();
    fs::create_dir(&file).unwrap();
    p.look_at_settings();
    assert_eq!((is(&p), is(&begins())), ("off".into(), "off".into()));
    assert!(p.set("see_through", "on").is_err() && p.set("radio_call", "on").is_err() && file.is_dir());
    assert_eq!(is(&p), "off");
    fs::remove_dir(&file).unwrap();
    for (text, said) in [("see_through=0\n", "off"), ("see_through=1\n", "on")] {
        goggles.put(FILE, text);
        p.look_at_settings();
        assert_eq!((is(&p), read()), (said.into(), text.into()));
    }
    away();
}

/// fpvOS's session has the air unit's power and bandwidth: they are in no file of ours, whatever one says. The others are as before, also
/// with a module of before, which has the two among its settings
fn fpvos_power(goggles: &Goggles) {
    const PAGE: &str = "data/tinkerglass/config/fpvos.conf";
    const TEXT: &str = "air_power=Up to 500 mW\nmax_bandwidth=40 MHz\nlow_power=0\n";
    goggles.put("vendor/tinkerglass/current/index", "tinkerglass-index 1\nmod fpvos 1.0.0 mod\n");
    let others = "bool\tfpvos\tlow_power\t1\tLow power\n";
    let old = "enum\tfpvos\tair_power\tUp to 200 mW\tVTX power\t25 mW|Up to 200 mW|Up to 500 mW\n";
    for settings in [others.to_owned(), format!("{old}{others}")] {
        goggles.put("vendor/tinkerglass/current/settings", &format!("tinkerglass-settings\t1\nmod\tfpvos\tfpvOS\n{settings}"));
        goggles.put(PAGE, TEXT);
        let mut all = Parts::load();
        let p = of(&mut all, "fpvos");
        p.look_at_settings();
        assert_eq!(p.fields.iter().map(|f| &*f.key).collect::<Vec<_>>(), ["max_bandwidth", "air_power", "low_power"]);
        assert_eq!(["max_bandwidth", "air_power", "low_power"].map(|key| value(p, key)), ["fpvOS off", "fpvOS off", "off"]);
        for (key, to) in [("air_power", "25 mW"), ("max_bandwidth", "5 MHz")] {
            assert!(p.set(key, to).is_err(), "{key}");
        }
        assert_eq!(fs::read_to_string(goggles.0.join(PAGE)).unwrap(), TEXT);
        p.set("low_power", "on").unwrap();
        assert_eq!(value(p, "low_power"), "on");
    }
}

#[test]
fn a_day_of_the_parts() {
    let goggles = Goggles(std::env::temp_dir().join(format!("home-test-{}-parts", std::process::id())));
    std::env::set_var("TG_ROOT", &goggles.0);
    assert_eq!(Parts::load(), Parts::default());
    modules(&goggles);
    nonsense(&goggles);
    many_settings(&goggles);
    for (name, text) in [("index", INDEX), ("settings", SETTINGS), ("menu", MENU)] {
        goggles.put(&format!("vendor/tinkerglass/current/{name}"), text);
    }
    keeps(&goggles);
    dvr_format(&goggles);
    let mut all = Parts::load();
    runs(&goggles, &mut all);
    asks(&goggles, &mut all);
    taken(&goggles);
    front_camera(&goggles);
    fpvos_power(&goggles);
}
