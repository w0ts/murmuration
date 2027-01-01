use super::*;

const NEW: &str =
    "receiver=1\nsource=walksnail\nname=Walksnail\ndir=run/walk\nlock=w.lock\nscan=no\n";
const BOOT: &str = "this-start";

struct Goggles(PathBuf);

impl Goggles {
    fn new(name: &str) -> Self {
        let folder = format!("tg-receivers-{name}-{}", std::process::id());
        let it = Goggles(std::env::temp_dir().join(folder));
        fs::create_dir_all(it.home()).unwrap();
        it
    }
    fn home(&self) -> PathBuf {
        self.0.join("data/tinkerglass")
    }
    fn put(&self, name: &str, text: &str) -> PathBuf {
        let file = self.0.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, text).unwrap();
        file
    }
    fn data(&self, name: &str, text: &str) -> PathBuf {
        self.put(&format!("data/tinkerglass/{name}"), text)
    }
    fn says(&self, by: &str, text: &str) -> PathBuf {
        self.put(&format!("{MODS}/{by}/{FILE}"), text)
    }
    fn radio(&self) -> Radio {
        Receivers::installed(&self.0).radio(&self.home(), BOOT)
    }
    fn armed(&self) -> bool {
        Receivers::installed(&self.0).any_armed(&self.home(), BOOT)
    }
    fn is_unclear(&self, about: &str) {
        let radio = self.radio();
        assert!(
            matches!(&radio, Radio::Unclear(why) if why.contains(about)),
            "{radio:?}, not {about}"
        );
    }
    fn is_named(&self, name: &str) {
        let radio = self.radio();
        assert!(
            matches!(&radio, Radio::Receiver(r) if r.name == name),
            "{radio:?}, not {name}"
        );
    }
}

impl Drop for Goggles {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn homes_own_four_need_no_file() {
    let g = Goggles::new("four");
    assert_eq!(g.radio(), Radio::Free);
    assert!(!g.armed());
    for one in Receiver::built_in() {
        let mark = g.data(&format!("{}/{RADIO}", one.folder), "this-start\n");
        g.is_named(&one.name);
        fs::write(&mark, "an-earlier-start\n").unwrap();
        assert_eq!(g.radio(), Radio::Free);
        let lock = File::create(g.home().join(&one.folder).join(&one.lock)).unwrap();
        assert_eq!(g.radio(), Radio::Free);
        flock(&lock, FlockOperation::LockExclusive).unwrap();
        g.is_named(&one.name);
        drop(lock);
        let flying = g.data(&format!("{}/{FLYING}", one.folder), "");
        assert!(g.armed() && Receivers::is_armed(&one, &g.home()));
        fs::remove_file(flying).unwrap();
        assert!(!g.armed());
    }
}

/// It takes the radio, flies, crashes, and the goggles start anew.
#[test]
fn one_that_is_a_module_counts_too() {
    let g = Goggles::new("module");
    g.data(&format!("modules/walk/v1-ab/{FILE}"), NEW);
    g.data("run/walk/radio", "this-start\n");
    assert!(matches!(g.radio(), Radio::Unclear(_)));
    g.data("run/modules", "module walk v1-ab runs\n");
    g.is_named("Walksnail");
    g.data(&format!("modules/walk/v1-ab/{FILE}"), "receiver=9\n");
    assert!(matches!(g.radio(), Radio::Unclear(why) if why.contains("walk")));
}

#[test]
fn a_fifth_one_counts_as_the_four_do() {
    let g = Goggles::new("fifth");
    g.says("walksnail", NEW);
    assert_eq!(g.radio(), Radio::Free);
    let lock = File::create(g.data("run/walk/w.lock", "")).unwrap();
    flock(&lock, FlockOperation::LockExclusive).unwrap();
    g.is_named("Walksnail");
    let mark = g.data("run/walk/radio", "this-start\n");
    let flying = g.data("run/walk/flying", "");
    assert!(g.armed());
    drop(lock);
    g.is_named("Walksnail");
    assert!(
        g.armed(),
        "it crashed: nobody says that the aircraft landed"
    );
    fs::remove_file(flying).unwrap();
    fs::write(mark, "an-earlier-start\n").unwrap();
    assert_eq!(g.radio(), Radio::Free);
    assert!(!g.armed());
}

#[test]
fn one_without_a_file_is_seen_by_what_it_leaves() {
    let g = Goggles::new("silent");
    for folder in ["run/other", "data/other"] {
        let mark = g.data(&format!("{folder}/{RADIO}"), "this-start\nmore\n");
        g.is_unclear("Unknown receiver running: other");
        assert!(!g.armed());
        g.data(&format!("{folder}/{FLYING}"), "");
        assert!(g.armed(), "{folder}");
        // its mod was removed, and the goggles were off since
        fs::write(&mark, "an-earlier-start\n").unwrap();
        assert!(!g.armed(), "{folder}");
        fs::remove_file(mark).unwrap();
        assert!(!g.armed(), "{folder}");
        assert_eq!(g.radio(), Radio::Free);
    }
    g.data("run/radio/status", "source=other\nchannel=R1\n");
    assert_eq!(g.radio(), Radio::Free, "nobody knows from when it is");
    let want = g.data(WANT, "boot=this-start\nseq=1\nsource=other\n");
    g.is_unclear("Unknown receiver may be running: other");
    for damaged in ["boot=this-start\nseq=1\n", "", "\u{0}\u{0}"] {
        fs::write(&want, damaged).unwrap();
        g.is_unclear("Radio status unknown: file damaged");
    }
    for over in [
        "boot=this-start\nsource=none\n",
        "boot=before\nsource=other\n",
    ] {
        fs::write(&want, over).unwrap();
        assert_eq!(g.radio(), Radio::Free, "{over}");
    }
    g.data("run/backpack/radio", "this-start\n");
    assert_eq!(g.radio(), Radio::Free, "its radio is the Wi-Fi");
}

#[test]
fn a_receiver_is_wanted_before_it_runs() {
    let g = Goggles::new("wanted");
    let wanted = || Receivers::is_wanted(&g.home(), BOOT);
    assert!(!wanted(), "nobody was ever asked for");
    for (text, is) in [
        ("boot=this-start\nseq=1\nsource=analog\nup=0\n", true),
        ("boot=this-start\nseq=2\nsource=none\nup=0\n", false),
        ("boot=before\nseq=1\nsource=analog\n", false),
        ("", true),
    ] {
        g.data(WANT, text);
        assert_eq!(wanted(), is, "{text:?}");
    }
}

/// Looking must not take it.
#[test]
fn a_lock_is_read_from_the_kernels_list() {
    let g = Goggles::new("locks");
    let lock = g.data("run/fpvos/view.lock", "");
    let ino = fs::metadata(&lock).unwrap().ino();
    let line = |ino: u64| {
        format!("1: POSIX  ADVISORY  READ 7 b3:0b:5 0 EOF\n2: FLOCK  ADVISORY  WRITE 9 b3:0b:{ino} 0 EOF\n")
    };
    let list = g.put(LOCKS, &line(ino));
    g.is_named("fpvOS");
    fs::write(&list, line(ino + 1)).unwrap();
    assert_eq!(g.radio(), Radio::Free);
    // the list decides, and nobody tried the lock itself
    let held = File::open(&lock).unwrap();
    flock(&held, FlockOperation::LockExclusive).unwrap();
    assert_eq!(g.radio(), Radio::Free);
    fs::remove_file(list).unwrap();
    g.is_named("fpvOS");
}

/// Home, and the camera view's part, share it for a moment to see whether it is held: nobody receives then.
#[test]
fn one_that_only_looks_is_no_receiver() {
    let g = Goggles::new("looks");
    let lock = g.data("run/fpvos/view.lock", "");
    let ino = fs::metadata(&lock).unwrap().ino();
    let look = format!("1: FLOCK  ADVISORY  READ 7 b3:0b:{ino} 0 EOF\n");
    let list = g.put(LOCKS, &look);
    assert_eq!(g.radio(), Radio::Free);
    // a receiver beside it, and forms that nobody knows
    for line in [
        "FLOCK  ADVISORY  WRITE",
        "-> FLOCK  ADVISORY  WRITE",
        "POSIX  ADVISORY  READ",
        "NEW",
    ] {
        fs::write(&list, format!("{look}2: {line} 9 b3:0b:{ino} 0 EOF\n")).unwrap();
        g.is_named("fpvOS");
    }
}

/// The list of this computer, with a lock that is really held.
#[cfg(target_os = "linux")]
#[test]
fn linux_writes_the_list_as_it_is_read_here() {
    let g = Goggles::new("linux");
    let lock = File::create(g.data("run/fpvos/view.lock", "")).unwrap();
    let list = g.put(LOCKS, "");
    let now = || fs::write(&list, fs::read_to_string("/proc/locks").unwrap()).unwrap();
    now();
    assert_eq!(g.radio(), Radio::Free);
    flock(&lock, FlockOperation::LockShared).unwrap();
    now();
    assert_eq!(g.radio(), Radio::Free, "a look");
    flock(&lock, FlockOperation::LockExclusive).unwrap();
    now();
    g.is_named("fpvOS");
}

#[test]
fn without_this_starts_number_every_mark_counts() {
    let g = Goggles::new("no-boot");
    let free = || Receivers::installed(&g.0).radio(&g.home(), "") == Radio::Free;
    assert!(free());
    let mark = g.data("run/fpvos/radio", "some-start\n");
    assert!(!free());
    fs::remove_file(mark).unwrap();
    g.data("run/other/radio", "some-start\n");
    assert!(!free());
}

#[test]
fn a_folder_that_cannot_be_looked_at_is_not_free() {
    let g = Goggles::new("loop");
    g.data("run/x", "");
    std::os::unix::fs::symlink("circle", g.home().join("run/circle")).unwrap();
    g.is_unclear("Receiver status unknown");
    assert!(g.armed());
}

#[test]
fn a_file_that_cannot_be_used_never_means_free() {
    let g = Goggles::new("damaged");
    let long = format!("{NEW}#{}", "x".repeat(4096));
    let bad = [
        "",
        "receiver=1\n",
        &NEW[..40],
        &long,
        &NEW.replace("receiver=1", "receiver=2"),
        &NEW.replace("run/walk", "run/../walk"),
        &NEW.replace("run/walk", "/run/walk"),
        &NEW.replace("run/walk", "run"),
        &NEW.replace("run/walk", "run/a/b"),
        &NEW.replace("run/walk", "run/radio"),
        &NEW.replace("run/walk", "run/backpack"),
        &NEW.replace("source=walksnail", "source=none"),
        &NEW.replace("run/walk", "config/walk"),
        &NEW.replace("w.lock", "../w.lock"),
        &NEW.replace("name=Walksnail", "name=a|b"),
        &NEW.replace("source=walksnail", "source=a-name-that-is-longer-than-23"),
        &format!("{NEW}source=again\n"),
        // Home's own is somewhere else
        &NEW.replace("source=walksnail", "source=analog"),
    ];
    let file = g.says("walksnail", NEW);
    for text in bad {
        fs::write(&file, text).unwrap();
        g.is_unclear("Receiver status unknown (walksnail)");
    }
    fs::write(&file, [b'a', 0xff, b'\n']).unwrap();
    g.is_unclear("Receiver status unknown (walksnail)");
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    g.is_unclear("Receiver status unknown (walksnail)");
    fs::remove_dir(&file).unwrap();
    assert_eq!(g.radio(), Radio::Free);
    g.data("data/analog/radio", "this-start\n");
    fs::write(&file, "").unwrap();
    g.is_named("Analog");
}

#[test]
fn two_with_one_name_are_unclear() {
    let g = Goggles::new("twice");
    g.says("a", NEW);
    g.says("b", &NEW.replace("run/walk", "run/other"));
    g.is_unclear("Receiver status unknown (b)");
}

/// Home (in Rust and in C) and the core's guard have lists of their own. One that misses a receiver, or looks into another
/// folder, takes its radio for free.
#[test]
fn every_list_has_the_same_receivers() {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let list = |file: &str, start: &str, end: &str| {
        let text = fs::read_to_string(project.join(file)).unwrap();
        let from = text.split_once(start).unwrap().1;
        from.split_once(end).unwrap().0.to_string()
    };
    // the first text after each of these words
    let rows = |list: String, row: &str, keys: [&str; 3]| {
        let value = |row: &str, key: &str| {
            let rest = row.split_once(key).unwrap().1;
            rest.split('"').nth(1).unwrap().to_string()
        };
        let all = list.split(row).skip(1);
        let mut all: Vec<_> = all.map(|row| keys.map(|key| value(row, key))).collect();
        all.sort();
        all
    };
    let ours = Receiver::built_in().into_iter();
    let mut ours: Vec<_> = ours.map(|r| [r.id, r.folder, r.lock]).collect();
    ours.sort();

    let home = list("rust/disk/src/look.rs", "PLACES: [Place; 5] = [", "\n];");
    let mut home = rows(home, "Place {", ["source:", "dir:", "lock:"]);
    // DJI's own radio while Home has switched it off: no receiver
    let off = home.iter().position(|row| row[0] == "dji_off").unwrap();
    assert_eq!(home.remove(off)[1..], ["run/radio", "rest.lock"]);
    assert_eq!(home, ours);
    let core = list(
        "os/core/src/guard/look.rs",
        "RECEIVERS: [Known; 4] = [",
        "\n];",
    );
    assert_eq!(rows(core, "Known {", ["source:", "locks:", "lock:"]), ours);
    let c = list("mods/home/radio/radio.c", "} RX[] = {", "\n};");
    assert_eq!(rows(c, "{ ", ["", ", ", "/"]).len(), ours.len());
    for [id, folder, lock] in &ours {
        let of = list("mods/home/radio/radio.c", &format!("{{ \"{id}\","), "}");
        let quoted: Vec<_> = of.split('"').skip(1).step_by(2).collect();
        assert_eq!(quoted, [folder, lock], "{id}");
    }
}
