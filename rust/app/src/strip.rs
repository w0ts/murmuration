//! The strip over a receiver's picture, on a thread of its own: it goes on while Home waits for the storage or for a page, and
//! nothing of it is on the picture's way. Home and the receivers tell each other with two files in memory:
//!
//! - `run/radio/signs`, from the receiver: what it knows (osd_signs.rs). And `run/radio/status`: whether a picture comes
//! - `run/radio/strip`, from here: `at=` when it was last written, `up=1` while our strip is on the card, and which of DJI's own
//!   signs go for it. `battery=1`: we have the value, also when that sign is Off, which means nowhere (a low battery is warned
//!   of all the same). `recording=1`: only while the recording is in our strip, so that a running one is always to be seen.
//!   Over DJI's own picture also `bitrate` and `link`, and there each of them only while it is really in our strip.
//!   While the file is fresh the receiver draws nothing. When it gets old, the receiver shows its own strip again

use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use home_pages::channels::Source;
use home_pages::days::{moment, Moment};
use home_pages::goggles_osd::{draw, Layout, Osd};
use home_pages::notes::{self, field, of_boot};
use home_pages::osd_set::{OsdSet, Set, Sign, When, RECEIVERS};
use home_pages::osd_signs::{Goggles, Rate, Shown, Signs, Space};
use home_pages::recorder::card_free;
use home_pages::scan::number;
use home_pages::slot;
use home_ui::card::Card;
use home_ui::{tg, Canvas};

use crate::djis_own::Told;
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

struct Strip {
    root: PathBuf,
    card_folder: PathBuf,
    boot_file: PathBuf,
    set_file: PathBuf,
    boot: String,
    card: Card,
    set: OsdSet,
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
}

/// The next looks
#[derive(Default)]
struct Next {
    set: i64,
    battery: i64,
    card: i64,
}

impl Strip {
    fn new(places: &Places, told: Arc<Told>) -> Option<Self> {
        let card = Card::new()?;
        let mut s = Self {
            root: places.root.clone(),
            card_folder: places.card.clone(),
            boot_file: places.boot.clone(),
            set_file: places.osd(),
            boot: String::new(),
            card,
            set: OsdSet::default(),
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
            self.set = OsdSet::load(&self.set_file);
        }
        if now >= self.next.battery {
            self.next.battery = now + BATTERY_MS;
            self.goggles.battery = tg::battery().filter(|b| (0..=100).contains(&b.percent)).map(|b| (b.percent, b.charging));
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
            c.paint(0, 0, frame.w, frame.h, &|_, _, _| 0);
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

    fn round(&mut self) -> Duration {
        let now = tg::now();
        let Some(mut signs) = Signs::parse(&self.read("signs")).filter(|s| s.is_fresh(now)) else {
            self.away();
            self.shown = Shown::default();
            return IDLE;
        };
        signs.searching = signs.searches(&self.read("status"), now);
        self.look(signs.source, now);
        if signs.away || (signs.source == Source::Dji && !self.told.is_ours(now)) {
            self.away();
            self.beat(false, &signs, now);
            return ROUND;
        }
        // said before we have the card: a receiver that shows its own gives it to us then
        let up = now >= self.rest && self.card.take() && {
            let set = self.set.of(signs.source);
            let osd = self.shown.step(&signs, &self.goggles, &set, now);
            self.records = osd.recording.is_some();
            self.show(osd, set)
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
pub(crate) fn begin(places: &Places, told: Arc<Told>) {
    let places = places.clone();
    let begun = thread::Builder::new().name("strip".into()).spawn(move || {
        let Some(mut strip) = Strip::new(&places, told) else {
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
        fn paint(&mut self, _: i32, _: i32, _: i32, _: i32, _: &dyn Fn(i32, i32, u32) -> u32) {}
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
