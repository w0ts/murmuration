//! The strip over a receiver's picture, on a thread of its own: it goes on while Home waits for the storage or for a page, and
//! nothing of it is on the picture's way. Home and the receivers tell each other with two files in memory:
//!
//! - `run/radio/signs`, from the receiver: what it knows (osd_signs.rs). And `run/radio/status`: whether a picture comes
//! - `run/radio/strip`, from here: `at=` when it was last written, `up=1` while our strip is on the card, and which of DJI's own
//!   signs go for it. `battery=1`: we have the value, also when that sign is Off, which means nowhere (a low battery is warned
//!   of all the same). `recording=1`: only while the recording is in our strip, so that a running one is always to be seen.
//!   Over DJI's own picture also `bitrate` and `link`, and there each of them only while it is really in our strip.
//!   While the file is fresh the receiver draws nothing. When it gets old, the receiver shows its own strip again
//!
//! With fpvOS's look (Hud in osd_set.rs) a program of its own has the card and draws (hud.rs); it is told the same signs. When it
//! fails, the strip is there again.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use home_pages::channels::Source;
use home_pages::days::{moment, Moment};
use home_pages::goggles_osd::{draw, Layout, Osd};
use home_pages::hud_say::{bar, say, More};
use home_pages::notes::{self, field, of_boot};
use home_pages::osd_set::{self, OsdSet, Set, Sign, When, RECEIVERS};
use home_pages::osd_signs::{Goggles, Rate, Shown, Signs, Space};
use home_pages::readings::processor_degrees;
use home_pages::recorder::card_free;
use home_pages::scan::number;
use home_pages::slot;
use home_ui::card::Card;
use home_ui::{tg, Canvas};

use crate::djis_own::Told;
use crate::drone_values::ForStrip;
use crate::hud::Hud;
use crate::places::Places;
use crate::receiver::wall;

const ROUND: Duration = Duration::from_millis(100);
/// While no receiver runs
const IDLE: Duration = Duration::from_millis(300);
/// Shorter than what the receivers take for old (radio_signs.h)
const BEAT_MS: i64 = 400;
const SETTINGS_MS: i64 = 500;
const BATTERY_MS: i64 = 5000;
const CARD_MS: i64 = 5000;
const TROUBLE_MS: i64 = 10_000;
/// The storage is full, say: not again before
const REST_MS: i64 = 5000;
const FILE: u64 = 1023;

/// Why the last recording ended, told once here. The bar takes the file away when it has told it, too
#[derive(Default)]
struct Trouble {
    was: String,
    text: String,
    until: i64,
}

impl Trouble {
    fn look(&mut self, text: String, boot: &str, records: bool, now: i64) {
        if text == self.was {
            return;
        }
        let why = of_boot(&text, boot).and_then(|t| field(t, "why")).unwrap_or_default();
        if !why.is_empty() {
            let what = if records { "Recording stopped" } else { "No recording" };
            (self.text, self.until) = (what.into(), now + TROUBLE_MS);
        }
        self.was = text;
    }
}

/// The folder with home_hud's, wherever this module lies
fn fonts() -> PathBuf {
    tg::installed("mods/home/assets/hud_big.tgf").with_file_name("")
}

struct Strip {
    root: PathBuf,
    card_folder: PathBuf,
    boot_file: PathBuf,
    set_file: PathBuf,
    boot: String,
    card: Card,
    /// Of all drones, as last read, and with those of the one that is on
    common: OsdSet,
    set: OsdSet,
    hud: Hud,
    /// The goggles' processor, for the HUD
    heat: Option<i32>,
    /// The black bar beside the picture, for the HUD
    bar: i32,
    goggles: Goggles,
    /// Of this receiver's recordings
    rate: (Source, Rate),
    trouble: Trouble,
    shown: Shown,
    /// What is on the card, and by which settings
    drawn: Option<(Osd, Set)>,
    /// The recording is in what is on the card
    records: bool,
    /// Until then the receiver shows its own: ours cannot be shown, or not be told
    rest: i64,
    beat: i64,
    said: String,
    next: Next,
    complained: bool,
    told: Arc<Told>,
    /// The OSD of the drone that is on
    drone: Arc<ForStrip>,
}

/// The next looks
#[derive(Default)]
struct Next {
    set: i64,
    battery: i64,
    heat: i64,
    card: i64,
}

impl Strip {
    fn new(places: &Places, told: Arc<Told>, drone: Arc<ForStrip>) -> Option<Self> {
        let card = Card::new()?;
        let mut s = Self {
            root: places.root.clone(),
            card_folder: places.card.clone(),
            boot_file: places.boot.clone(),
            set_file: places.osd(),
            boot: String::new(),
            card,
            common: OsdSet::default(),
            set: OsdSet::default(),
            hud: Hud::new(places.player.with_file_name("home_hud"), fonts(), places.root.join("run")),
            heat: None,
            bar: 0,
            goggles: Goggles::default(),
            rate: Default::default(),
            trouble: Trouble::default(),
            shown: Shown::default(),
            drawn: None,
            records: false,
            rest: 0,
            beat: 0,
            said: String::new(),
            next: Next::default(),
            complained: false,
            told,
            drone,
        };
        s.boot = notes::beginning(&s.boot_file, 63).unwrap_or_default().trim().into();
        // an old one is no news
        s.trouble.was = s.read("record.why");
        Some(s)
    }

    fn read(&self, name: &str) -> String {
        notes::read(&self.root.join("run/radio").join(name), FILE).unwrap_or_default()
    }

    fn look(&mut self, source: Source, now: i64) {
        if now >= self.next.set {
            self.next.set = now + SETTINGS_MS;
            let all = OsdSet::load(&self.set_file);
            // one that cannot be read for a while changes nothing over the picture
            self.common = if all.is_unread { self.common } else { all };
            self.set = self.drone.over(self.common);
            if self.set.hud.is_for(source) {
                self.bar = bar(tg::setting("analog", "picture_shape").as_deref());
            }
        }
        if now >= self.next.battery {
            self.next.battery = now + BATTERY_MS;
            self.goggles.battery = tg::battery().filter(|b| (0..=100).contains(&b.percent)).map(|b| (b.percent, b.charging));
        }
        if self.set.hud.is_for(source) && now >= self.next.heat {
            (self.next.heat, self.heat) = (now + BATTERY_MS, processor_degrees());
        }
        self.goggles.clock = moment(wall()).map(Moment::time).unwrap_or_default();
        self.look_at_recording(source, now);
        if source != self.rate.0 {
            (self.rate, self.next.card) = ((source, Rate::default()), 0);
        }
        // also without its sign: a full one is told, since DJI's own sign of it is gone
        if now >= self.next.card {
            self.next.card = now + CARD_MS;
            let free = card_free(&self.card_folder);
            let space = self.rate.1.look(free, self.goggles.recording, now);
            let space = if space == Space::Missing && slot::is_at_the_computer() { Space::Away } else { space };
            self.goggles.card = (source != Source::Dji).then_some(space);
        }
    }

    fn look_at_recording(&mut self, source: Source, now: i64) {
        let text = self.read("recording");
        let name = RECEIVERS.iter().find(|r| r.0 == source).map_or("", |r| r.1);
        let ours = of_boot(&text, &self.boot).filter(|t| field(t, "source") == Some(name));
        let since = ours.filter(|t| field(t, "on") == Some("1")).and_then(|t| number(field(t, "since")?)).map(|(ms, _)| ms);
        let why = self.read("record.why");
        let recorded = self.goggles.recording.is_some() || since.is_some();
        self.trouble.look(why, &self.boot, recorded, now);
        self.goggles.recording = since;
        self.goggles.trouble = (now < self.trouble.until).then(|| self.trouble.text.clone());
    }

    /// `up`: the strip is on the card. The receivers and their parts inside DJI's UI go by it
    fn beat(&mut self, up: bool, signs: &Signs, now: i64) {
        let flag = |is: bool| i32::from(up && is);
        let dji = signs.source == Source::Dji;
        let when = self.set.of(signs.source).when;
        let on = |sign: Sign| when[sign as usize] != When::Off;
        // a sign that is off stays off, but over DJI's own picture DJI's is there then
        let battery = self.goggles.battery.is_some() && (!dji || on(Sign::Battery));
        let own = if dji {
            let link = signs.link.is_some() && on(Sign::Antennas);
            format!("bitrate={}\nlink={}\n", flag(signs.kbps.is_some() && on(Sign::BitRate)), flag(link))
        } else {
            String::new()
        };
        let text = format!("up={}\nbattery={}\nrecording={}\n{own}", i32::from(up), flag(battery), flag(self.records));
        if text == self.said && now < self.beat + BEAT_MS {
            return;
        }
        let stored = notes::store(&self.root.join("run/radio/strip"), &format!("{text}at={now}\n"));
        if let Err(why) = stored {
            return self.fails(why, now);
        }
        (self.said, self.beat) = (text, now);
    }

    /// The card goes to the receiver. Told once: it may be the same each time
    fn fails(&mut self, why: std::io::Error, now: i64) {
        self.away();
        self.rest = now + REST_MS;
        if !self.complained {
            self.complained = true;
            tg::log('W', &format!("the strip over the picture: {why}"));
        }
    }

    fn show(&mut self, osd: Osd, set: Set) -> bool {
        let frame = Layout::of(&set).frame;
        // also again each round: the card may be a receiver's, that has shown its own while we stood still
        if self.drawn.as_ref() != Some(&(osd.clone(), set)) {
            let c = self.card.canvas();
            c.wipe([0, 0, frame.w, frame.h]);
            draw(c, &osd, &set, (0, 0));
            self.drawn = Some((osd, set));
        } else if self.card.is_shown() {
            return true;
        }
        let shown = self.card.show((frame.x, frame.y, frame.w, frame.h));
        shown.map_err(|why| self.fails(why, tg::now())).is_ok()
    }

    fn away(&mut self) {
        if self.card.is_ours() {
            self.card.give();
        }
        self.drawn = None;
    }

    /// fpvOS's look. None: not wanted, or it cannot be shown now
    fn hud(&mut self, signs: &Signs, status: &str, now: i64) -> Option<bool> {
        let look: osd_set::Hud = self.set.hud;
        if !look.is_for(signs.source) || !self.hud.is_fit(now) {
            self.hud.end(now);
            return None;
        }
        let osd = self.shown.step(signs, &self.goggles, &self.set.of(signs.source), now);
        let more = More { heat: self.heat, mhz: signs.mhz(status, now), bar: self.bar };
        let up = self.hud.show(&say(&osd, more, look), now);
        // it fell just now, or has no letters yet: the strip, in this very round
        if !self.hud.is_fit(now) || self.hud.begins() {
            return None;
        }
        // it takes the card itself. "up" already for the moment that this needs: else the receiver takes it, and keeps it for 10 s
        self.away();
        self.records = osd.recording.is_some();
        Some(up || self.hud.takes(now))
    }

    fn round(&mut self) -> Duration {
        let now = tg::now();
        let Some(mut signs) = Signs::parse(&self.read("signs")).filter(|s| s.is_fresh(now)) else {
            self.away();
            self.hud.forget(now);
            self.shown = Shown::default();
            return IDLE;
        };
        let status = self.read("status");
        signs.searching = signs.searches(&status, now);
        self.look(signs.source, now);
        if signs.away || (signs.source == Source::Dji && !self.told.is_ours(now)) {
            self.away();
            self.hud.end(now);
            self.beat(false, &signs, now);
            return ROUND;
        }
        if let Some(up) = self.hud(&signs, &status, now) {
            self.beat(up, &signs, tg::now());
            return ROUND;
        }
        // said before we have the card: a receiver that shows its own gives it to us then
        let up = now >= self.rest && self.card.take() && {
            let set = self.set.of(signs.source);
            let osd = self.shown.step(&signs, &self.goggles, &set, now);
            self.records = osd.recording.is_some();
            let seen = osd.seen(&set);
            self.show(osd, seen)
        };
        if !up {
            // the receiver can have it
            self.away();
        }
        self.beat(up, &signs, tg::now());
        ROUND
    }
}

/// For as long as Home runs
pub(crate) fn begin(places: &Places, told: Arc<Told>, drone: Arc<ForStrip>) {
    let places = places.clone();
    let begun = thread::Builder::new().name("strip".into()).spawn(move || {
        let Some(mut strip) = Strip::new(&places, told, drone) else {
            return tg::log('W', "no strip over the picture: no memory, or no font. The receivers show their own");
        };
        loop {
            let wait = strip.round();
            thread::sleep(wait);
        }
    });
    if let Err(why) = begun {
        tg::log('W', &format!("no strip over the picture: {why}. The receivers show their own"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use home_pages::osd_set::Size;
    use home_ui::{Edge, Font};

    /// The goggles' own letters, and what was written with them
    struct Letters(Card, Vec<String>);

    impl Canvas for Letters {
        fn rect(&mut self, _: i32, _: i32, _: i32, _: i32, _: i32, _: u32) {}
        fn outline(&mut self, _: i32, _: i32, _: i32, _: i32, _: Edge, _: u32) {}
        fn wipe(&mut self, _: [i32; 4]) {}
        fn paint(&mut self, _: u64, _: [i32; 4], _: home_ui::Pixels) {}
        fn text(&mut self, _: Font, _: i32, _: i32, text: &str, _: u32) {
            self.1.push(text.into());
        }
        fn text_width(&mut self, font: Font, text: &str) -> i32 {
            self.0.canvas().text_width(font, text)
        }
        fn line_height(&mut self, font: Font) -> i32 {
            self.0.canvas().line_height(font)
        }
    }

    #[test]
    fn nothing_is_cut_off_in_the_strip() {
        let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        std::env::set_var("TG_UI_FONTS", std::path::Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
        let mut c = Letters(Card::new().unwrap(), Vec::new());
        let osd = |db, clock: &str| Osd {
            channel: Some("CH 15".into()),
            battery: Some((100, false)),
            db: Some(db),
            kbps: Some(24_000),
            latency: Some(128),
            clock: Some(clock.into()),
            card: Some(Space::Missing),
            picture: Some("1080p60".into()),
            heat: Some(100),
            loss: Some(888),
            aircraft: Some(100),
            recording: Some(3599),
            ..Osd::default()
        };
        for size in [Size::Normal, Size::Large] {
            // so few signs that the large ones have room, too
            for signs in Sign::ALL.chunks(4) {
                let when = Sign::ALL.map(|s| if signs.contains(&s) { When::Always } else { When::Off });
                for db in [-94, -100, 31] {
                    draw(&mut c, &osd(db, "20:44"), &Set { when, size, ..Set::default() }, (0, 0));
                }
            }
        }
        let cut: Vec<_> = c.1.iter().filter(|t| t.contains('…')).collect();
        assert!(cut.is_empty() && c.1.iter().any(|t| t == "-94dB"), "{cut:?}");
    }

    /// The OSD of the drone that is on, up to the card: another place and a sign less. And that of all again, as soon as it is off
    #[cfg(target_os = "linux")]
    #[test]
    fn the_osd_of_the_drone_that_is_on() {
        use home_pages::own_set::Values;
        use std::fs;
        use std::path::Path;
        let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let tmp = std::env::temp_dir().join(format!("home-strip-drone-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        std::env::set_var("TG_ROOT", &tmp);
        std::env::set_var("TG_UI_FONTS", Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
        let root = tg::path(home_ui::contract::PATH_DATA_ROOT);
        for folder in ["run/radio", "run/display", "run/home", "data/home"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(tmp.join("boot"), "b\n").unwrap();
        fs::write(root.join("data/home/osd"), "place=top\nclock=always\n").unwrap();
        let (boot, card, core, player) = (tmp.join("boot"), tmp.clone(), tmp.clone(), tmp.join("home_player"));
        let places = Places { root: root.clone(), boot, card, core, player, hides: false, camera: None };
        let drone = Arc::new(ForStrip::default());
        let mut strip = Strip::new(&places, Arc::default(), drone.clone()).unwrap();
        // the card's y, as core.display reads it, and the clock's sign
        let mut shows = |top: bool, clock: When| {
            (0..80).any(|_| {
                let now = tg::now();
                fs::write(root.join("run/radio/signs"), format!("source=analog\nchannel=R1\nants=3\nbars=3,2,0,0\ndb=-62\nat={now}\n")).unwrap();
                strip.round();
                thread::sleep(Duration::from_millis(50));
                let y = fs::read(root.join("run/display/overlay")).ok().filter(|b| b.len() > 40).map(|b| i32::from_ne_bytes(b[12..16].try_into().unwrap()));
                y.is_some_and(|y| (y < 540) == top) && strip.drawn.as_ref().is_some_and(|(_, set)| set.when[Sign::Clock as usize] == clock)
            })
        };
        assert!(shows(true, When::Always), "that of all drones");
        let own = |place: &str| Values::default().with("place", place).with("clock", "off");
        drone.tell(Some((0, own("bottom"))));
        assert!(shows(false, When::Off), "its own");
        drone.tell(Some((2, own("bottom"))));
        assert!(shows(true, When::Always), "of a drone on another receiver");
        drone.tell(Some((0, own("nowhere"))));
        assert!(shows(true, When::Off), "a value that cannot be is that of all, alone");
        drone.tell(None);
        assert!(shows(true, When::Always), "it is off");
        drop(strip);
        let _ = fs::remove_dir_all(&tmp);
    }

    /// With the real home_hud: Analog's own signs become the HUD, it is killed, the strip is there, and another look and the end
    #[cfg(target_os = "linux")]
    #[test]
    fn the_hud_and_the_strip_in_its_place() {
        use std::fs;
        use std::path::Path;
        use std::process::Command;
        let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let tmp = std::env::temp_dir().join(format!("home-strip-hud-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        std::env::set_var("TG_ROOT", &tmp);
        std::env::set_var("TG_UI_FONTS", Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
        let root = tg::path(home_ui::contract::PATH_DATA_ROOT);
        for folder in ["run/radio", "run/display", "run/home", "data/home"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let home = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/home");
        let program = tmp.join("home_hud");
        let sdk = Path::new(env!("TG_SRC")).join("device/sdk");
        let mut cc = Command::new("cc");
        cc.args(["-std=gnu11", "-O2", "-D_GNU_SOURCE", "-w", "-ffunction-sections", "-Wl,--gc-sections", "-I"]).arg(home.join("hud/authors"));
        cc.arg("-I").arg(home.join("hud")).arg("-I").arg(sdk).arg(home.join("hud/home_hud.c")).arg("-o").arg(&program).arg("-lm");
        assert!(cc.status().unwrap().success());
        fs::write(tmp.join("boot"), "b\n").unwrap();
        let places = Places {
            root: root.clone(),
            boot: tmp.join("boot"),
            card: tmp.clone(),
            core: tmp.clone(),
            player: tmp.join("home_player"),
            hides: false,
            camera: None,
        };
        let mut strip = Strip::new(&places, Arc::default(), Arc::default()).unwrap();
        strip.hud = Hud::new(program, home.join("assets"), root.join("run"));
        let look = |look: &str| fs::write(root.join("data/home/osd"), format!("hud={look}\n")).unwrap();
        // the card's x, y, w, h, as core.display reads them; nothing when nobody has its lock
        let card = || {
            let free = fs::File::open(root.join("run/display/overlay.lock")).is_ok_and(|f| tg::lock(&f));
            let head = fs::read(root.join("run/display/overlay")).ok().filter(|b| b.len() > 40 && !free)?;
            Some([2, 3, 4, 5].map(|i| i32::from_ne_bytes(head[i * 4..][..4].try_into().unwrap())))
        };
        let rounds = |strip: &mut Strip, more: &str, is: &dyn Fn(Option<[i32; 4]>, &str) -> bool| {
            (0..80).any(|_| {
                let now = tg::now();
                fs::write(root.join("run/radio/signs"), format!("source=analog\nchannel=R1\nants=3\nbars=3,2,0,0\ndb=-62\n{more}at={now}\n")).unwrap();
                strip.round();
                thread::sleep(Duration::from_millis(50));
                is(card(), &strip.read("strip"))
            })
        };
        const BAND: Option<[i32; 4]> = Some([0, 840, 1920, 240]);
        let hud = |c: Option<[i32; 4]>, said: &str| c == BAND && said.starts_with("up=1\n");
        let ours = |c: Option<[i32; 4]>, said: &str| c.is_some() && c != BAND && said.starts_with("up=1\n");

        assert!(rounds(&mut strip, "", &ours), "as delivered: the strip");
        look("fpvos");
        assert!(rounds(&mut strip, "", &hud), "the HUD");
        assert!(!strip.card.is_ours());
        assert!(rounds(&mut strip, "lost=1\n", &hud), "and with a warning");
        assert!(strip.hud.kill_it());
        assert!(rounds(&mut strip, "lost=1\n", &ours), "the strip in its place, with the warning");
        strip.hud.forget(tg::now());
        assert!(rounds(&mut strip, "", &hud), "the next receiver has the HUD again");
        // it hangs: before Home has heard that it is on the card, and later, at any moment between two messages. And Home stands still, too
        for (rounds_before, wait, still) in [(0, 0, 0), (20, 0, 0), (20, 270, 0), (20, 410, 0), (20, 0, 2000), (20, 300, 4000)] {
            assert!(rounds(&mut strip, "", &hud));
            for _ in 0..rounds_before {
                rounds(&mut strip, "", &|_, _| true);
            }
            thread::sleep(Duration::from_millis(wait));
            assert!(strip.hud.stop_it());
            strip.round();
            thread::sleep(Duration::from_millis(still));
            let from = std::time::Instant::now();
            assert!(rounds(&mut strip, "lost=1\n", &ours), "it hangs: the strip is back, with the warning");
            let took = from.elapsed().as_millis();
            assert!(took < if still > 0 { 1300 } else { 1800 }, "{took} ms: {rounds_before} rounds, wait {wait}, Home still {still}");
            strip.hud.forget(tg::now());
        }
        assert!(rounds(&mut strip, "", &hud));
        look("murmuration");
        assert!(rounds(&mut strip, "", &ours), "another look");
        look("fpvos");
        assert!(rounds(&mut strip, "", &hud));
        // the receiver ends
        fs::remove_file(root.join("run/radio/signs")).unwrap();
        strip.round();
        assert!((0..40).any(|_| {
            thread::sleep(Duration::from_millis(50));
            card().is_none() && !root.join("run/display/overlay").exists()
        }));
        drop(strip);
        let _ = fs::remove_dir_all(&tmp);
    }

    /// A receiver takes the card when nobody says that he draws, and keeps it for 10 s. home_hud needs a moment until it can draw
    #[cfg(target_os = "linux")]
    #[test]
    fn the_receiver_does_not_come_between_the_strip_and_the_hud() {
        use std::fs;
        use std::path::Path;
        use std::process::{Command, Stdio};
        let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let tmp = std::env::temp_dir().join(format!("home-strip-turns-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        std::env::set_var("TG_ROOT", &tmp);
        std::env::set_var("TG_UI_FONTS", Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
        let root = tg::path(home_ui::contract::PATH_DATA_ROOT);
        for folder in ["run/radio", "run/display", "run/home", "data/home"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let home = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/home");
        let make = |from: &Path, to: &Path, more: &[String]| {
            let mut cc = Command::new("cc");
            cc.args(["-std=gnu11", "-O2", "-D_GNU_SOURCE", "-w", "-ffunction-sections", "-Wl,--gc-sections"]).args(more).arg(from).arg("-o").arg(to);
            assert!(cc.arg("-lm").status().unwrap().success());
        };
        let include = |p: PathBuf| format!("-I{}", p.display());
        let sdk = Path::new(env!("TG_SRC")).join("device/sdk");
        make(&home.join("hud/home_hud.c"), &tmp.join("real"), &[include(home.join("hud/authors")), include(home.join("hud")), include(sdk)]);
        let analog = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../forks/analog");
        let its_root = [format!("-DRADIO_ROOT=\"{}\"", root.display()), format!("-DRADIO_HOME_DIR=\"{}\"", tmp.display()), include(analog)];
        make(&home.join("test/hud_receiver.c"), &tmp.join("receiver"), &its_root);
        // the goggles are slower than this computer
        let program = tmp.join("home_hud");
        let made = Command::new("sh")
            .args(["-c", r#"printf '#!/bin/sh\nsleep 0.4\nexec "%s" "$@"\n' "$1" >"$0" && chmod 755 "$0""#])
            .arg(&program)
            .arg(tmp.join("real"))
            .status();
        assert!(made.unwrap().success());
        fs::write(tmp.join("boot"), "b\n").unwrap();
        let places = Places {
            root: root.clone(),
            boot: tmp.join("boot"),
            card: tmp.clone(),
            core: tmp.clone(),
            player: tmp.join("home_player"),
            hides: false,
            camera: None,
        };
        let mut strip = Strip::new(&places, Arc::default(), Arc::default()).unwrap();
        strip.hud = Hud::new(program, home.join("assets"), root.join("run"));
        let look = |look: &str| fs::write(root.join("data/home/osd"), format!("hud={look}\n")).unwrap();
        // the card's height; 0: nothing is shown
        let tall = || {
            let head = fs::read(root.join("run/display/overlay")).ok().filter(|b| b.len() > 40);
            head.map_or(0, |b| i32::from_ne_bytes(b[20..24].try_into().unwrap()))
        };
        let rounds = |strip: &mut Strip, n: usize| -> Vec<i32> {
            let one = |_| {
                let now = tg::now();
                fs::write(root.join("run/radio/signs"), format!("source=analog\nchannel=R1\nants=3\nbars=3,2,0,0\ndb=-62\nlost=1\nat={now}\n")).unwrap();
                strip.round();
                thread::sleep(Duration::from_millis(50));
                tall()
            };
            (0..n).map(one).collect()
        };
        let longest_gap = |all: &[i32]| all.split(|h| *h != 0).map(<[i32]>::len).max().unwrap_or(0);
        const HUD: i32 = 240;
        for from in ["murmuration", "fpvos"] {
            look(from);
            strip.next = Next::default();
            let drew = tmp.join(format!("drew-{from}"));
            let mut receiver = Command::new(tmp.join("receiver"));
            let mut receiver = receiver.arg(root.join("run/display/overlay.lock")).stdout(Stdio::from(fs::File::create(&drew).unwrap())).spawn().unwrap();
            let before = rounds(&mut strip, 40);
            look("fpvos");
            let after = rounds(&mut strip, 80);
            let _ = receiver.kill();
            let _ = receiver.wait();
            let drew = fs::read_to_string(&drew).unwrap();
            assert!(after.ends_with(&[HUD; 20]), "from {from}: the HUD is there: {before:?} {after:?}, the receiver {drew}");
            assert!(!drew.contains('1'), "from {from}: the receiver draws nothing: {drew}");
            let all: Vec<_> = before.into_iter().chain(after).skip_while(|h| *h == 0).collect();
            assert!(longest_gap(&all) <= 6, "from {from}: never long without signs, a warning is among them: {all:?}");
            fs::remove_file(root.join("run/radio/signs")).unwrap();
            strip.round();
            thread::sleep(Duration::from_millis(500));
            strip.round();
        }
        drop(strip);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn a_recording_that_ended_is_told_once() {
        let mut t = Trouble::default();
        let text = || "boot=b\nsource=analog\nwhy=SD card full\n".to_owned();
        t.look(text(), "b", true, 1000);
        assert_eq!((&*t.text, t.until), ("Recording stopped", 1000 + TROUBLE_MS));
        t.look(text(), "b", false, 9000);
        t.look(String::new(), "b", false, 9500);
        assert_eq!(t.until, 1000 + TROUBLE_MS);
        t.look(text(), "b", false, 20_000);
        assert_eq!((&*t.text, t.until), ("No recording", 20_000 + TROUBLE_MS));
    }
}
