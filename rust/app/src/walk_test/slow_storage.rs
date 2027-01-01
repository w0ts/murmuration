//! A storage that takes its time: two changes one after the other, then a receiver, a program or the power is asked for, or Home ends.
//! In a process of its own: from then on a thread saves, and there every sync is slow

use std::env;
use std::time::Instant;

use home_pages::keeper;
use home_pages::osd_set::{OsdSet, When};

use super::*;

const TONES: &str = "data/analog/picture.conf";
/// The core ends a page that draws nothing for 5 s (tg_life.h)
const STILL_MOST: Duration = Duration::from_millis(4500);
const NAME: &str = "walk_test::slow_storage::the_last_change_is_saved_too";

#[test]
fn the_last_change_is_saved_too() {
    if let Ok(ms) = env::var("SLOW_MS") {
        return in_its_own_process(ms.parse().unwrap());
    }
    let slow = env::temp_dir().join(format!("home-slow-{}.so", std::process::id()));
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/walk_test/slow_fsync.c");
    assert!(Command::new("cc").args(["-shared", "-fPIC", "-o"]).arg(&slow).arg(source).status().unwrap().success());
    for ms in ["0", "400", "1500"] {
        let done = Command::new(env::current_exe().unwrap()).args(["--exact", NAME]).env("SLOW_MS", ms).env("LD_PRELOAD", &slow).output().unwrap();
        let said = String::from_utf8_lossy(&done.stdout);
        assert!(done.status.success() && said.contains("1 passed"), "{ms} ms: {said}{}", String::from_utf8_lossy(&done.stderr));
    }
    fs::remove_file(slow).unwrap();
}

fn in_its_own_process(ms: u64) {
    let w = World::new();
    env::set_var("TG_ROOT", &w.0);
    env::set_var("TG_UI_FONTS", Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
    keeper::begin();
    for way in ["start", "program", "power", "end"] {
        let mut app = w.calm(Air::Nothing);
        w.away(TONES);
        w.away("data/home/osd");
        app.look_at_picture();
        let begun = Instant::now();
        app.grant(Wish::Tones(app.bar.tones.step(0, 1)));
        std::thread::sleep(Duration::from_millis(20)); // that save has begun, and has the file
        app.grant(Wish::Tones(app.bar.tones.step(0, 3)));
        let mut osd = OsdSet::load(&app.places.osd());
        osd.all.when[0] = When::Always;
        app.grant(Wish::KeepOsd(Box::new(osd)));
        assert!(begun.elapsed() < Duration::from_millis(300), "{way}: the drawing does not wait");
        let begun = Instant::now();
        match way {
            "start" => app.start(r5()),
            "program" => app.open_program(app.parts.place("analog").unwrap(), 0),
            "power" => app.power(Do::Dji),
            _ => ends(&mut app),
        }
        assert!(begun.elapsed() < STILL_MOST, "{way}: {:?}", begun.elapsed());
        // a save is two syncs. Slower than this it is not waited for
        if ms <= 400 {
            let is = fs::read_to_string(w.0.join(TONES)).unwrap_or_default();
            assert!(is.contains("1=4 0 0\n"), "{way}: Analog reads {is:?}");
        }
        assert!(OsdSet::load(&app.places.osd()) == osd, "{way}");
        while !keeper::settle() {}
        drop(app);
    }
}

/// What else has to be done does not wait for the storage: Home may be killed meanwhile
fn ends(app: &mut App) {
    let note = app.places.djis_own();
    let _ = fs::remove_file(&note);
    let begun = Instant::now();
    let seen = std::thread::spawn(move || {
        while !fs::read_to_string(&note).is_ok_and(|text| text.contains("ended=1")) {
            assert!(begun.elapsed() < Duration::from_secs(1), "the end is not noted before the wait");
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    app.ends();
    seen.join().unwrap();
}
