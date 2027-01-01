use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use tg_core::{Limits, Memory, Phase, Places, Supervisor};

const PACK: &str = env!("CARGO_BIN_EXE_test-plugins");
const LIMITS: Limits = Limits {
    hang: Duration::from_secs(4),
    stop: Duration::from_secs(1),
};

struct Bench {
    dir: PathBuf,
    core: Supervisor,
}

impl Bench {
    fn new(name: &str) -> Self {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("{name}-{}", std::process::id()));
        let plugins = dir.join("plugins");
        fs::create_dir_all(&plugins).unwrap();
        std::os::unix::fs::symlink(PACK, dir.join("pack")).unwrap();
        for id in [
            "good", "refuses", "stays", "net", "drop", "tv", "share", "first", "helper", "feed",
            "uses", "guard",
        ] {
            let info = Command::new(PACK).args([id, "--info"]).output().unwrap();
            assert!(info.status.success());
            fs::write(plugins.join(format!("{id}.json")), info.stdout).unwrap();
        }
        let core = Self::open(&dir);
        Bench { dir, core }
    }
    fn open(dir: &std::path::Path) -> Supervisor {
        Self::open_with(dir, LIMITS)
    }
    fn open_with(dir: &std::path::Path, limits: Limits) -> Supervisor {
        let places = Places {
            plugins: dir.join("plugins"),
            pack: dir.join("pack"),
            choices: dir.join("choices.json"),
            folders: dir.join("run"),
            errors: None,
        };
        Supervisor::open(places, limits).unwrap()
    }
    fn phase(&self, id: &str) -> Phase {
        self.core.view().find(|p| p.id == id).unwrap().phase.clone()
    }
    fn text(&self, id: &str) -> String {
        self.core
            .view()
            .find(|p| p.id == id)
            .unwrap()
            .status
            .text
            .clone()
    }
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(15);
        while !done(self) {
            assert!(
                Instant::now() < end,
                "not {what}: {:?}",
                self.core
                    .view()
                    .map(|p| (p.id, p.phase))
                    .collect::<Vec<_>>()
            );
            self.core.step();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn on(&mut self, id: &str) {
        self.core.switch(id, true);
        self.until("on", |b| b.phase(id) == Phase::On);
    }
    fn fails(&mut self, id: &str, why: &str) {
        let failed = Phase::Failed(why.into());
        self.until(why, |b| b.phase(id) == failed && b.text(id).is_empty());
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        // also after a failed test: one that does not stop by itself would run on
        self.core.shut_down(Duration::from_millis(200));
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Bench {
    /// The kernel says that this much is free.
    fn free(&mut self, mb: u64) {
        let text = format!("MemTotal: 2000000 kB\nMemAvailable: {} kB\n", mb * 1024);
        let meminfo = self.dir.join("meminfo");
        fs::write(&meminfo, text).unwrap();
        self.core
            .watch_memory(Memory::read_from(&self.dir, &meminfo));
    }
    fn end_ours_first(&self) {
        fs::create_dir_all(self.dir.join("config")).unwrap();
        fs::write(self.dir.join("config/memory_order"), "").unwrap();
    }
}

#[test]
fn nothing_starts_when_little_memory_is_left() {
    let why = "Not enough memory: 40 MB free, needs 60";
    let mut b = Bench::new("memory");
    b.free(40);
    b.on("good");
    b.core.switch("good", false);
    b.until("off", |b| b.phase("good") == Phase::Off);

    b.end_ours_first();
    b.core.switch("good", true);
    b.fails("good", why);
    b.core.switch("drop", true);
    b.fails("net", why);
    assert_eq!(b.phase("drop"), Phase::Waiting);
    b.free(60);
    b.on("good");
    b.free(40);
    b.core.step();
    assert_eq!(b.phase("good"), Phase::On, "what runs goes on");
    fs::remove_file(b.dir.join("meminfo")).unwrap();
    b.on("stays");
}

#[cfg(target_os = "linux")]
#[test]
fn a_service_and_what_it_starts_end_first() {
    let score = |b: &Bench| {
        let pid = fs::read_to_string(b.dir.join("run/good/sleep.pid")).unwrap();
        fs::read_to_string(format!("/proc/{}/oom_score_adj", pid.trim())).unwrap()
    };
    let mut b = Bench::new("order");
    for (on, expected) in [
        (
            false,
            fs::read_to_string("/proc/self/oom_score_adj").unwrap(),
        ),
        (true, "900\n".into()),
    ] {
        if on {
            b.end_ours_first();
        }
        b.free(500);
        b.on("good");
        b.core.press("good", "start programs");
        b.until("started", |b| b.text("good") == "started");
        assert_eq!(score(&b), expected);
        b.core.switch("good", false);
        b.until("off", |b| b.phase("good") == Phase::Off);
    }
}

#[test]
fn starts_and_stops() {
    let mut b = Bench::new("starts");
    assert_eq!(b.phase("good"), Phase::Off);
    b.on("good");
    b.until("status", |b| b.text("good") == "mode a");
    b.core.switch("good", false);
    b.until("off", |b| b.phase("good") == Phase::Off);
    b.on("good");
}

/// One that changes the Wi-Fi comes before the network, however they are switched on.
#[test]
fn the_network_starts_after_one_that_comes_before_it() {
    let mut b = Bench::new("first");
    let go = b.dir.join("run/first/go");
    let waits = |b: &mut Bench| {
        for _ in 0..60 {
            b.core.step();
            std::thread::sleep(Duration::from_millis(5));
            assert_eq!(b.phase("net"), Phase::Waiting);
        }
    };
    for id in ["first", "net"] {
        b.core.keep_at_power_on(id, true).unwrap();
    }
    b.core.power_on();
    b.until("on", |b| b.phase("first") == Phase::On);
    waits(&mut b);
    fs::write(&go, "").unwrap();
    b.until("the network", |b| b.core.network().is_some());

    // switched on later: the network that runs makes room, and comes back with who needs it
    b.on("drop");
    b.core.switch("first", false);
    b.until("off", |b| b.phase("first") == Phase::Off);
    assert_eq!(b.phase("net"), Phase::On, "it stays without it");
    fs::remove_file(&go).unwrap();
    b.core.switch("first", true);
    b.until("on", |b| b.phase("first") == Phase::On);
    assert!(b.core.network().is_none());
    waits(&mut b);
    fs::write(&go, "").unwrap();
    b.until("back", |b| b.phase("drop") == Phase::On);

    // one that ends without a word holds up nothing
    b.core.switch("net", false);
    b.until("off", |b| b.phase("net") == Phase::Off);
    b.core.switch("first", false);
    b.core.switch("net", true);
    b.until("the network", |b| b.core.network().is_some());
}

#[test]
fn one_that_also_runs_without_a_network_brings_it_up_and_does_not_end_with_it() {
    let mut b = Bench::new("uses");
    b.core.switch("uses", true);
    b.until("the network", |b| b.text("uses") == "192.168.4.1");
    assert_eq!(b.phase("net"), Phase::On);
    let run = |b: &mut Bench, until: &str| {
        let end = Instant::now() + Duration::from_secs(5);
        while b.text("uses") != until {
            assert!(Instant::now() < end, "not {until}");
            b.core.step();
            assert_eq!(b.phase("uses"), Phase::On);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    b.core.switch("net", false);
    run(&mut b, "none");
    b.until("off", |b| b.phase("net") == Phase::Off);
    b.core.switch("net", true);
    run(&mut b, "192.168.4.1");
    // nobody here gives one
    fs::remove_file(b.dir.join("plugins/net.json")).unwrap();
    b.core = Bench::open(&b.dir);
    b.core.switch("uses", true);
    b.until("on without one", |b| b.phase("uses") == Phase::On);
    b.until("said", |b| b.text("uses") == "none");
}

/// At power-on the network's own Auto-start decides, and nobody else.
#[test]
fn at_power_on_the_network_does_what_its_own_switch_says() {
    let mut b = Bench::new("own-switch");
    for id in ["uses", "drop", "tv"] {
        b.core.keep_at_power_on(id, true).unwrap();
    }
    let again = |b: &mut Bench| {
        b.core = Bench::open(&b.dir);
        b.core.power_on();
    };
    // off, as delivered: who needs it says so, and who does without runs
    again(&mut b);
    b.until("on", |b| b.phase("uses") == Phase::On);
    stays_off(&mut b);
    assert_eq!(b.text("uses"), "none");
    for id in ["drop", "tv"] {
        assert_eq!((b.phase(id), &*b.text(id)), (Phase::Off, "Wi-Fi off"));
    }
    // with it comes what waited for it, but no picture goes out by itself
    b.core.switch("net", true);
    b.until("with it", |b| {
        b.phase("drop") == Phase::On && b.text("uses") == "192.168.4.1"
    });
    assert_eq!((b.phase("tv"), &*b.text("tv")), (Phase::Off, ""));
    // that it was on by hand does not count the next time
    again(&mut b);
    b.until("on", |b| b.phase("uses") == Phase::On);
    stays_off(&mut b);

    // on: it comes, also when it was switched off by hand before
    b.core.keep_at_power_on("net", true).unwrap();
    b.on("net");
    b.core.switch("net", false);
    b.until("off", |b| b.phase("net") == Phase::Off);
    again(&mut b);
    b.until("all", |b| {
        ["net", "uses", "drop", "tv"]
            .iter()
            .all(|id| b.phase(id) == Phase::On)
    });
}

/// The core starts late with a fast start, and the User can be faster.
#[test]
fn what_was_switched_by_hand_before_the_start_stays() {
    let mut b = Bench::new("before-start");
    b.core.keep_at_power_on("drop", true).unwrap();
    b.on("net");
    b.core.power_on();
    b.until("with it", |b| b.phase("drop") == Phase::On);

    b.core.keep_at_power_on("net", true).unwrap();
    b.core = Bench::open(&b.dir);
    b.on("net");
    b.core.switch("net", false);
    b.until("off", |b| b.phase("net") == Phase::Off);
    b.core.power_on();
    stays_off(&mut b);
    assert_eq!(
        (b.phase("drop"), &*b.text("drop")),
        (Phase::Off, "Wi-Fi off")
    );
    // and not any more when the User does not want it now
    b.core.switch("drop", false);
    assert_eq!((b.phase("drop"), &*b.text("drop")), (Phase::Off, ""));
}

#[test]
fn a_network_switched_off_by_hand_is_not_brought_back_by_one_that_does_without() {
    let mut b = Bench::new("by-hand");
    b.on("uses");
    b.until("the network", |b| b.text("uses") == "192.168.4.1");
    b.core.switch("net", false);
    b.until("off", |b| b.phase("net") == Phase::Off);
    b.core.switch("uses", false);
    b.until("off", |b| b.phase("uses") == Phase::Off);
    b.on("uses");
    stays_off(&mut b);
    // one that cannot do without it brings it up, and then it is not off any more
    b.on("drop");
    b.core.switch("uses", false);
    b.until("off", |b| b.phase("uses") == Phase::Off);
    b.on("uses");
    b.until("the network", |b| b.text("uses") == "192.168.4.1");
}

fn stays_off(b: &mut Bench) {
    for _ in 0..60 {
        b.core.step();
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(b.phase("net"), Phase::Off);
    }
}

#[test]
fn settings_are_checked_kept_and_told() {
    let mut b = Bench::new("settings");
    b.on("good");
    assert!(b.core.set("good", "mode", "c").is_err());
    assert!(b.core.set("good", "other", "b").is_err());
    b.core.set("good", "mode", "b").unwrap();
    b.until("told", |b| b.text("good") == "mode is b");
    b.core.keep_at_power_on("good", true).unwrap();
    b.core = Bench::open(&b.dir);
    assert_eq!(b.core.settings("good")["mode"], "b");
    assert_eq!(b.phase("good"), Phase::Off, "nothing starts by itself");
    b.core.power_on();
    b.until("started with it", |b| b.text("good") == "mode b");
}

#[test]
fn a_service_changes_its_own_settings_all_or_none() {
    let mut b = Bench::new("changes");
    b.on("good");
    b.core.press("good", "change");
    b.until("told", |b| b.text("good") == "mode is b");
    // not by a second core: that one ends the plugins of the first
    let kept = fs::read_to_string(b.dir.join("choices.json")).unwrap();
    let kept: String = kept.split_whitespace().collect();
    assert!(kept.contains(r#""mode":"b""#), "{kept}");
    b.core.press("good", "change badly");
    b.core.press("good", "row");
    b.until("heard", |b| b.text("good") == "pressed row");
    assert_eq!(b.core.settings("good")["mode"], "b");
}

#[test]
fn a_password_goes_with_its_name() {
    use tg_plugin::{Info, Setting};
    let mut b = Bench::new("goes");
    let names = Info::new("Names", "")
        .setting(Setting::text("name", "Name", ""))
        .setting(Setting::secret("key", "Key").goes_with("name"))
        .setting(Setting::secret("other", "Other"));
    let file = b.dir.join("plugins/names.json");
    fs::write(file, serde_json::to_vec(&names).unwrap()).unwrap();
    b.core = Bench::open(&b.dir);
    for (key, value) in [
        ("name", "one"),
        ("key", "made-up-1"),
        ("other", "made-up-2"),
    ] {
        b.core.set("names", key, value).unwrap();
    }
    b.core.set("names", "name", "two").unwrap();
    assert_eq!(b.core.settings("names")["key"], "made-up-1");
    b.core.set("names", "name", "").unwrap();
    assert_eq!(b.core.settings("names")["key"], "");
    let kept = fs::read_to_string(b.dir.join("choices.json")).unwrap();
    assert!(!kept.contains("made-up-1") && kept.contains("made-up-2"));
}

#[test]
fn a_yes_was_for_what_was_there_before() {
    use tg_plugin::{Info, Setting};
    let mut b = Bench::new("yes");
    let names = Info::new("Names", "")
        .setting(Setting::text("name", "Name", ""))
        .setting(Setting::switch("asks", "Asks", true).goes_with("name"));
    let file = b.dir.join("plugins/names.json");
    fs::write(file, serde_json::to_vec(&names).unwrap()).unwrap();
    b.core = Bench::open(&b.dir);
    b.core.set("names", "name", "one").unwrap();
    b.core.set("names", "asks", "off").unwrap();
    b.core.set("names", "name", "one").unwrap();
    assert_eq!(b.core.settings("names")["asks"], "off", "the same one");
    b.core.set("names", "name", "two").unwrap();
    assert_eq!(b.core.settings("names")["asks"], "on");
    b.core.set("names", "asks", "off").unwrap();
    b.core.set("names", "name", "").unwrap();
    assert_eq!(b.core.settings("names")["asks"], "on");
}

#[test]
fn broken_choices_are_put_aside() {
    let mut b = Bench::new("broken");
    fs::write(b.dir.join("choices.json"), "{").unwrap();
    b.core = Bench::open(&b.dir);
    assert_eq!(b.core.settings("good")["mode"], "a");
    assert!(b.dir.join("choices.broken").exists());
}

#[test]
fn a_crash_ends_only_that_plugin() {
    let mut b = Bench::new("crash");
    b.on("net");
    for how in ["crash", "panic"] {
        b.on("good");
        b.core.press("good", how);
        b.fails("good", "Crashed");
    }
    assert_eq!(b.phase("net"), Phase::On);
    b.on("good");
}

#[test]
fn a_hang_is_ended() {
    let mut b = Bench::new("hang");
    b.on("good");
    b.core.press("good", "hang");
    b.fails("good", "Not responding");
}

#[test]
fn one_that_does_not_stop_is_ended() {
    let mut b = Bench::new("stays");
    b.on("stays");
    b.core.switch("stays", false);
    b.until("off", |b| b.phase("stays") == Phase::Off);
}

/// A hard end in the middle of DJI's encoder library is worse than waiting.
#[test]
fn the_feed_has_longer_to_end_but_not_when_all_ends() {
    let mut b = Bench::new("slow-end");
    b.on("feed");
    b.core.switch("feed", false);
    let begun = Instant::now();
    while begun.elapsed() < LIMITS.stop * 3 {
        b.core.step();
        assert_eq!(b.phase("feed"), Phase::Stopping);
        std::thread::sleep(Duration::from_millis(5));
    }
    let begun = Instant::now();
    b.core.shut_down(Duration::from_secs(1));
    assert!(begun.elapsed() < Duration::from_secs(4));
}

#[test]
fn a_flood_does_not_stop_the_core() {
    let mut b = Bench::new("flood");
    b.on("good");
    b.core.press("good", "flood");
    let mut slowest = Duration::ZERO;
    for _ in 0..200 {
        let t = Instant::now();
        b.core.step();
        slowest = slowest.max(t.elapsed());
    }
    assert!(slowest < Duration::from_millis(500), "{slowest:?}");
    b.core.switch("good", false);
    b.until("off", |b| b.phase("good") == Phase::Off);
}

#[test]
fn it_can_refuse_and_close() {
    let mut b = Bench::new("refuse");
    b.core.switch("refuses", true);
    b.fails("refuses", "No radio");
    b.on("good");
    b.core.press("good", "close");
    b.until("off", |b| b.phase("good") == Phase::Off);
}

#[test]
fn the_network_comes_first_and_takes_along() {
    let mut b = Bench::new("network");
    b.core.switch("drop", true);
    assert!(b.phase("net").is_on());
    b.until("on", |b| b.text("drop") == "192.168.4.1");
    b.core.switch("net", false);
    b.until("both off", |b| {
        b.phase("net") == Phase::Off && b.phase("drop") == Phase::Off
    });
}

#[test]
fn what_went_off_with_the_network_comes_back_with_it() {
    let mut b = Bench::new("network-again");
    b.on("good");
    b.core.switch("drop", true);
    b.until("on", |b| b.text("drop") == "192.168.4.1");
    let both_off = |b: &mut Bench| {
        b.core.switch("net", false);
        b.until("both off", |b| {
            b.phase("net") == Phase::Off && b.phase("drop") == Phase::Off
        });
    };
    both_off(&mut b);
    b.core.switch("net", true);
    b.until("on again", |b| b.phase("drop") == Phase::On);
    assert_eq!(b.phase("good"), Phase::On);

    // at once, while it still ends
    b.core.switch("net", false);
    b.core.step();
    b.core.switch("net", true);
    b.until("on again", |b| {
        b.phase("net") == Phase::On && b.phase("drop") == Phase::On
    });

    // switched off by the user meanwhile, or before: it stays off
    both_off(&mut b);
    b.core.switch("drop", false);
    b.on("net");
    assert_eq!(b.phase("drop"), Phase::Off);
    both_off(&mut b);
    b.on("net");
    assert_eq!(b.phase("drop"), Phase::Off);
}

#[test]
fn the_picture_is_not_sent_again_by_itself() {
    let mut b = Bench::new("network-picture");
    for id in ["drop", "tv", "share"] {
        b.on(id);
    }
    b.core.switch("net", false);
    b.until("off", |b| {
        ["net", "drop", "tv"]
            .iter()
            .all(|id| b.phase(id) == Phase::Off)
    });
    // a PC may watch over USB
    assert_eq!(b.phase("share"), Phase::On);
    b.core.switch("net", true);
    b.until("on again", |b| b.phase("drop") == Phase::On);
    b.until("off", |b| b.phase("share") == Phase::Off);
    assert_eq!(b.phase("tv"), Phase::Off);

    // off and on at once
    b.on("tv");
    b.on("share");
    b.core.switch("net", false);
    b.core.switch("net", true);
    b.until("on again", |b| {
        ["net", "drop"].iter().all(|id| b.phase(id) == Phase::On)
            && ["tv", "share"].iter().all(|id| b.phase(id) == Phase::Off)
    });

    // the user started them without the network: this is what he wants
    b.core.switch("net", false);
    b.until("off", |b| b.phase("net") == Phase::Off);
    b.on("share");
    b.on("tv");
    b.until("on again", |b| b.phase("drop") == Phase::On);
    assert_eq!(b.phase("share"), Phase::On);
}

/// The user did not switch it off: nobody has to be switched on again, and nothing is wrong with those that wait.
#[test]
fn after_a_failed_network_all_that_needed_it_comes_back() {
    let mut b = Bench::new("network-failed");
    b.on("drop");
    b.on("tv");
    for _ in 0..2 {
        b.core.press("net", "fail");
        b.fails("net", "No signal");
        for _ in 0..60 {
            b.core.step();
            std::thread::sleep(Duration::from_millis(5));
            for id in ["drop", "tv"] {
                assert!(!matches!(b.phase(id), Phase::Failed(_)), "{id}");
            }
        }
        assert_eq!(
            (b.phase("drop"), b.phase("tv")),
            (Phase::Waiting, Phase::Waiting)
        );
        b.core.switch("net", true);
        b.until("back", |b| {
            ["net", "drop", "tv"]
                .iter()
                .all(|id| b.phase(id) == Phase::On)
        });
    }
    // switched off while they wait: off, and no picture goes out by itself
    b.core.press("net", "fail");
    b.fails("net", "No signal");
    b.until("waiting", |b| {
        ["drop", "tv"]
            .iter()
            .all(|id| b.phase(id) == Phase::Waiting)
    });
    b.free(40);
    b.end_ours_first();
    b.core.switch("net", true);
    b.core.switch("net", false);
    b.until("off", |b| {
        ["net", "drop", "tv"]
            .iter()
            .all(|id| b.phase(id) == Phase::Off)
    });
    assert_eq!(b.text("drop"), "Wi-Fi off");
    b.free(500);
    b.core.switch("net", true);
    b.until("back", |b| b.phase("drop") == Phase::On);
    assert_eq!((b.phase("tv"), &*b.text("tv")), (Phase::Off, ""));
}

#[test]
fn a_failed_network_can_be_switched_off() {
    let mut b = Bench::new("failed-off");
    for at_once in [false, true] {
        b.on("drop");
        b.on("tv");
        b.on("uses");
        b.core.press("net", "fail");
        b.fails("net", "No signal");
        if !at_once {
            b.until("waiting", |b| {
                ["drop", "tv"]
                    .iter()
                    .all(|id| b.phase(id) == Phase::Waiting)
            });
        }
        b.core.switch("net", false);
        b.until("off", |b| {
            ["net", "drop", "tv"]
                .iter()
                .all(|id| b.phase(id) == Phase::Off)
        });
        stays_off(&mut b);
        for id in ["drop", "tv"] {
            assert_eq!((b.phase(id), &*b.text(id)), (Phase::Off, "Wi-Fi off"));
        }
        assert_eq!(b.phase("uses"), Phase::On);
        b.core.switch("net", true);
        b.until("back", |b| b.phase("drop") == Phase::On);
        assert_eq!((b.phase("tv"), &*b.text("tv")), (Phase::Off, ""));
    }
}

#[test]
fn only_the_network_plugin_gives_a_network() {
    let mut b = Bench::new("gives");
    b.on("good");
    b.core.press("good", "network");
    b.core.press("good", "row");
    b.until("heard", |b| b.text("good") == "pressed row");
    assert!(b.core.network().is_none());
}

#[test]
fn a_plugin_that_is_missing_or_too_new_is_no_problem() {
    let mut b = Bench::new("missing");
    let good = b.dir.join("plugins/good.json");
    let new = fs::read_to_string(&good)
        .unwrap()
        .replace("\"interface\": 0", "\"interface\": 99");
    fs::write(good, new).unwrap();
    fs::remove_file(b.dir.join("pack")).unwrap();
    b.core = Bench::open(&b.dir);
    assert!(b.core.view().all(|p| p.id != "good"));
    b.core.switch("stays", true);
    b.fails("stays", "Start failed");
}

#[test]
fn one_that_cannot_go_on_says_why() {
    let mut b = Bench::new("fail");
    b.on("good");
    b.core.press("good", "fail");
    b.fails("good", "No signal");
    b.on("good");
    b.core.press("good", "fail");
    b.until("failed", |b| {
        b.phase("good") == Phase::Failed("No signal".into())
    });
    b.core.switch("good", true);
    b.until("on again after its end", |b| b.phase("good") == Phase::On);
}

#[test]
fn one_that_cannot_give_back_says_what_to_do() {
    let mut b = Bench::new("keep");
    b.on("good");
    b.core.press("good", "keep");
    b.core.switch("good", false);
    b.fails("good", "Switch it off and on");
    b.on("good");
    b.core.switch("good", false);
    b.until("off", |b| b.phase("good") == Phase::Off);
}

#[test]
fn a_plugin_can_have_a_file_of_its_own() {
    let mut b = Bench::new("own");
    let own = b.dir.join("plugins/own");
    fs::create_dir(&own).unwrap();
    fs::copy(b.dir.join("plugins/refuses.json"), own.join("info.json")).unwrap();
    fs::write(own.join("program"), "#!/bin/sh\nexit 3\n").unwrap();
    fs::set_permissions(own.join("program"), fs::Permissions::from_mode(0o755)).unwrap();
    b.core = Bench::open(&b.dir);
    b.core.switch("own", true);
    b.fails("own", "Crashed");
}

#[test]
fn everything_goes_off_in_time() {
    let mut b = Bench::new("shut");
    b.on("good");
    b.on("stays");
    b.core.press("good", "start programs");
    b.until("started", |b| b.text("good") == "started");
    let t = Instant::now();
    b.core.shut_down(Duration::from_millis(500));
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    assert!(!programs_run(&b));
}

/// Whether the programs that `good` started still run. One that left the group is only found where there is a `/proc`.
fn programs_run(b: &Bench) -> bool {
    let programs = if cfg!(target_os = "linux") {
        &["sleep", "setsid"][..]
    } else {
        &["sleep"][..]
    };
    programs.iter().any(|program| {
        let pid =
            fs::read_to_string(b.dir.join("run/good").join(format!("{program}.pid"))).unwrap();
        let state = Command::new("ps")
            .args(["-o", "stat=", "-p", &pid])
            .output()
            .unwrap()
            .stdout;
        !state.is_empty() && !state.starts_with(b"Z")
    })
}

#[test]
fn the_programs_of_a_plugin_end_with_it() {
    let mut b = Bench::new("programs");
    for how in ["crash", "hang", "stop"] {
        b.on("good");
        b.core.press("good", "start programs");
        b.until("started", |b| b.text("good") == "started");
        assert!(programs_run(&b));
        if how == "stop" {
            b.core.switch("good", false);
        } else {
            b.core.press("good", how);
        }
        b.until(how, |b| {
            !b.phase("good").is_on() && b.phase("good") != Phase::Stopping && !programs_run(b)
        });
    }
}

#[test]
#[cfg(target_os = "linux")]
fn a_new_core_ends_what_the_last_one_left() {
    let b = Bench::new("left");
    let mark = fs::canonicalize(b.dir.join("run")).unwrap().join("good");
    let mut left = Command::new("setsid")
        .args(["sleep", "3600"])
        .env("TG_PLUGIN", &mark)
        .spawn()
        .unwrap();
    let mut other = Command::new("sleep")
        .arg("3600")
        .env("TG_PLUGIN", mark.with_file_name("goo"))
        .spawn()
        .unwrap();
    let _core = Bench::open(&b.dir);
    assert!(!left.wait().unwrap().success(), "it was ended");
    assert!(
        other.try_wait().unwrap().is_none(),
        "another mark is not touched"
    );
    other.kill().unwrap();
    other.wait().unwrap();
}

#[test]
fn the_login_goes_only_to_those_that_ask() {
    let mut b = Bench::new("login");
    let file = b.dir.join("plugins/good.json");
    let mut info: tg_plugin::Info = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    // the same program twice: one asks for it
    info.name = "Guest".into();
    fs::write(
        b.dir.join("plugins/net.json"),
        serde_json::to_vec(&info).unwrap(),
    )
    .unwrap();
    info.login = true;
    fs::write(file, serde_json::to_vec(&info).unwrap()).unwrap();
    let before = r#"{"settings": {"smbshare": {"login": "mia", "passphrase": "made-up-1"}}}"#;
    fs::write(b.dir.join("choices.json"), before).unwrap();
    b.core = Bench::open(&b.dir);
    assert_eq!(b.core.login(), ("mia".into(), true));
    b.on("good");
    b.on("net");
    let other = b.text("net");
    b.core.set_login("password", "made-up-2").unwrap();
    b.until("heard", |b| b.text("good") == "login.password is made-up-2");
    b.core.set_login("user", "").unwrap();
    b.until("heard", |b| b.text("good") == "login.user is goggles");
    assert!(b.core.set_login("password", "short").is_err());
    assert!(b.core.set_login("other", "x").is_err());
    b.core.set_login("password", "").unwrap();
    b.until("heard", |b| b.text("good") == "login.password is ");
    assert_eq!(b.text("net"), other);
    // emptied: what is left of before does not come back, and it is not among the settings
    b.core = Bench::open(&b.dir);
    assert_eq!(b.core.login(), ("goggles".into(), false));
    assert!(b.core.settings("good").keys().all(|k| !k.contains("login")));
}

#[test]
fn one_that_works_for_others_is_on_with_them() {
    let mut b = Bench::new("follows");
    b.until("off", |b| b.phase("helper") == Phase::Off);
    b.core.switch("good", true);
    b.until("on with it", |b| b.phase("helper") == Phase::On);
    b.on("stays");
    b.core.switch("good", false);
    b.until("off", |b| b.phase("good") == Phase::Off);
    assert_eq!(b.phase("helper"), Phase::On, "the other one still needs it");
    b.core.switch("stays", false);
    b.until("off after the last", |b| b.phase("helper") == Phase::Off);

    b.on("good");
    b.until("on again", |b| b.phase("helper") == Phase::On);
    assert!(b.core.press("helper", "crash"));
    b.until("crashed", |b| matches!(b.phase("helper"), Phase::Failed(_)));
    b.until("back by itself", |b| b.phase("helper") == Phase::On);
    assert!(b.core.follows("helper") && !b.core.follows("good"));
}

/// The network filter: without it the network does not start, whoever starts the network.
#[test]
fn the_network_brings_along_what_watches_over_it() {
    let mut b = Bench::new("guard");
    let folder = b.dir.join("run/guard");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("slow"), "").unwrap();
    b.core.keep_at_power_on("guard", true).unwrap();
    // by hand, by one that needs the network, and at power-on
    for way in ["net", "drop", ""] {
        b.core = Bench::open(&b.dir);
        if way.is_empty() {
            b.core.keep_at_power_on("net", true).unwrap();
            b.core.power_on();
        } else {
            b.core.switch(way, true);
        }
        b.until("the network", |b| {
            let net = b.phase("net");
            let is_guarded = b.phase("guard") == Phase::On;
            assert!(
                is_guarded || !matches!(net, Phase::Starting | Phase::On),
                "{way}: the network runs alone"
            );
            net == Phase::On
        });
        b.core.shut_down(Duration::from_secs(3));
    }
}

#[test]
fn one_that_watches_over_the_network_and_fails_is_tried_once_for_each_start_and_shown() {
    let mut b = Bench::new("guard-fails");
    let folder = b.dir.join("run/guard");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("broken"), "").unwrap();
    b.core.keep_at_power_on("guard", true).unwrap();
    let starts = |b: &Bench| {
        fs::read_to_string(b.dir.join("run/guard/starts"))
            .unwrap()
            .len()
    };
    for n in 1..=2 {
        b.on("net");
        b.fails("guard", "Broken");
        b.until("a while", {
            let from = Instant::now();
            move |_| from.elapsed() > Duration::from_millis(400)
        });
        assert_eq!((starts(&b), b.phase("net")), (n, Phase::On));
        b.core.switch("net", false);
        b.until("off", |b| b.phase("net") == Phase::Off);
    }
    // well again: the next start of the network has it
    fs::remove_file(folder.join("broken")).unwrap();
    b.on("net");
    assert_eq!(b.phase("guard"), Phase::On);
    // it crashed, and the network is started anew
    b.core.press("guard", "crash");
    b.fails("guard", "Crashed");
    b.core.switch("net", false);
    b.until("off", |b| b.phase("net") == Phase::Off);
    b.on("net");
    assert_eq!(b.phase("guard"), Phase::On);
}

#[test]
fn one_that_watches_over_the_network_stays_off_when_the_user_wants_it_off() {
    let mut b = Bench::new("guard-off");
    b.on("net");
    assert_eq!(b.phase("guard"), Phase::Off, "nobody chose it");
    b.core.switch("net", false);
    b.until("off", |b| b.phase("net") == Phase::Off);
    b.core.keep_at_power_on("guard", true).unwrap();
    b.on("guard");
    b.core.switch("guard", false);
    b.until("off", |b| b.phase("guard") == Phase::Off);
    b.on("net");
    assert_eq!(b.phase("guard"), Phase::Off, "switched off by hand");
}

#[test]
fn what_failed_goes_off_when_the_user_switches_it_off() {
    let mut b = Bench::new("failed-off");
    b.core.switch("refuses", true);
    b.until("failed", |b| matches!(b.phase("refuses"), Phase::Failed(_)));
    assert!(b.core.wanted().any(|id| id == "refuses"));
    b.core.switch("refuses", false);
    b.until("off", |b| b.phase("refuses") == Phase::Off);
    assert_eq!(b.core.wanted().count(), 0);
}

/// The user has it on: it says why it does not run
#[test]
fn one_that_ran_until_the_wifi_was_switched_off_says_so() {
    let mut b = Bench::new("ran");
    b.on("drop");
    b.core.switch("net", false);
    b.until("off", |b| {
        b.phase("net") == Phase::Off && b.phase("drop") == Phase::Off
    });
    assert_eq!(b.text("drop"), "Wi-Fi off");
    assert!(b.core.wanted().any(|id| id == "drop"));
    // not wanted any more: only off
    b.core.switch("drop", false);
    b.core.step();
    assert_eq!((b.phase("drop"), b.text("drop").as_str()), (Phase::Off, ""));
}

/// The time that one start of the network waited is not the next one's
#[test]
fn a_network_switched_off_while_it_waits_for_the_filter_waits_anew() {
    let mut b = Bench::new("anew");
    let limits = Limits {
        hang: Duration::from_secs(60),
        ..LIMITS
    };
    b.core = Bench::open_with(&b.dir, limits);
    let folder = b.dir.join("run/guard");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("hangs"), "").unwrap();
    b.core.keep_at_power_on("guard", true).unwrap();
    let step = |b: &mut Bench, time: u64| {
        let from = Instant::now();
        while from.elapsed() < Duration::from_secs(time) {
            b.core.step();
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    b.core.switch("net", true);
    step(&mut b, 12);
    b.core.switch("net", false);
    step(&mut b, 1);
    b.core.switch("net", true);
    step(&mut b, 12);
    assert_eq!(
        b.phase("net"),
        Phase::Waiting,
        "24 s in all, but 12 of this start"
    );
    // and it does not wait for ever
    step(&mut b, 10);
    assert_eq!(
        (b.phase("net"), b.phase("guard")),
        (Phase::On, Phase::Starting)
    );
}

#[test]
fn by_hand_counts_for_what_starts_by_itself() {
    let mut b = Bench::new("by-hand");
    for id in ["good", "stays"] {
        b.core.keep_at_power_on(id, true).unwrap();
    }
    b.core.switch("good", false);
    b.core.power_on();
    b.until("on", |b| b.phase("stays") == Phase::On);
    assert_eq!(b.phase("good"), Phase::Off);
}

/// Switched off by hand before the core started again: one that also runs without it does not bring it back
#[test]
fn a_network_switched_off_before_a_restart_stays_off() {
    let mut b = Bench::new("still-off");
    b.core.were_off(&BTreeSet::new(), true);
    b.core.start_queued();
    assert!(b.core.is_network_off());
    b.on("uses");
    assert_eq!(b.phase("net"), Phase::Off);
}
