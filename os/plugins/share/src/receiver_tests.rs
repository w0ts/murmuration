use super::*;
use crate::testing::Goggles;

const RESTS: Duration = Duration::from_secs(60);
const LOG: &str = "data/tinkerglass/data/analog/radio.log";
const ID: Option<&str> = Some("analog");

/// Looks once a second, at a time of its own.
struct Bench {
    g: Goggles,
    receiver: Receiver,
    now: Instant,
    count: u64,
    dropped: u64,
    repeats: u64,
    words: u32,
}

impl Bench {
    fn new(name: &str) -> Self {
        let g = Goggles::new(name);
        let receiver = Receiver::new(g.root(), RESTS);
        Bench {
            g,
            receiver,
            now: Instant::now(),
            count: 1000,
            dropped: 5,
            repeats: 7,
            words: 0,
        }
    }

    /// Measured, with so many pictures a second.
    fn measured(name: &str, pictures: u64) -> Self {
        let mut bench = Bench::new(name);
        assert_eq!(bench.goes(10, false, pictures, 0), Some(MEASURES));
        assert_eq!(bench.goes(10, false, pictures, 0), None);
        bench
    }

    fn second(&mut self, pictures: u64, drops: u64) {
        self.now += Duration::from_secs(1);
        (self.count, self.dropped) = (self.count + pictures, self.dropped + drops);
        // the panel shows the last one again
        self.repeats += 60u64.saturating_sub(pictures);
        let text = format!(
            "VOP 0 - vop_lcdc0:\n\tplane 4 - video:\n\t\tstatus   : user enabled, actually enabled, src: offline\n\t\tframe    : res: 1920x1080, fmt: yuv420sp-8, idx: 5, phy: 0x31640000\n\t\t           frame cnt: {}, in queue: 1, out queue: 1\n\t\t           frame total drop: {}, repeat: 0, total repeat: {}\n\t\tcrop     : disabled\n\t\tblending : pos: 0-0, order: 0, alpha: 255, alg: 0\n",
            self.count, self.dropped, self.repeats
        );
        self.g.write("proc/display/plane", &text);
    }

    /// So many seconds with so many pictures in each: what it says at the end.
    fn goes(&mut self, seconds: u32, watched: bool, pictures: u64, drops: u64) -> Option<&str> {
        let mut why = None;
        for _ in 0..seconds {
            self.second(pictures, drops);
            why = self.receiver.look(self.now, ID, watched);
        }
        why
    }

    fn says(&mut self, late: u64) {
        self.words += 1;
        let line = format!(
            "{} late at the panel: {late} of 590 clear fields (0 groups of rows, 0.00 ms at most), 0 of 9 noisy ones (0, 0.00 ms)\n",
            self.words
        );
        self.g.write(LOG, &line);
    }
}

#[test]
fn fewer_pictures_than_alone_end_the_view_for_a_while() {
    let mut bench = Bench::measured("loses", 60);
    assert_eq!(bench.goes(20, true, 60, 0), None);
    // a moment, also a long one
    assert_eq!(bench.goes(1, true, 20, 0), None);
    assert_eq!(bench.goes(20, true, 60, 0), None);
    assert_eq!(bench.goes(10, true, 55, 0), Some(LOSES));
    // nobody gets it now, and it is as before
    assert_eq!(bench.goes(45, false, 60, 0), Some(LOSES));
    assert_eq!(bench.goes(20, false, 60, 0), None);
    assert_eq!(
        bench.goes(10, true, 60, 3),
        Some(LOSES),
        "left out by the display"
    );
}

/// Three bad seconds in as many minutes are no measure for what it may lose.
#[test]
fn a_bad_moment_alone_does_not_hide_what_it_loses() {
    for (pictures, drops) in [(52, 0), (60, 2)] {
        let mut bench = Bench::measured("moment", 60);
        assert_eq!(bench.goes(80, false, 60, 0), None);
        assert_eq!(bench.goes(3, false, 20, 8), None);
        assert_eq!(bench.goes(80, false, 60, 0), None);
        assert_eq!(bench.goes(20, true, 60, 0), None);
        assert_eq!(bench.goes(12, true, pictures, drops), Some(LOSES));
    }
}

#[test]
fn a_viewer_who_was_there_first_waits_until_it_is_measured() {
    let mut bench = Bench::new("first");
    assert_eq!(bench.goes(2, true, 50, 0), Some(MEASURES));
    // his view was closed
    assert_eq!(bench.goes(10, false, 60, 0), Some(MEASURES));
    assert_eq!(bench.goes(1, false, 60, 0), None);
    assert_eq!(bench.goes(30, true, 60, 0), None);
    assert_eq!(bench.goes(10, true, 50, 0), Some(LOSES));
}

#[test]
fn counts_that_begin_anew_are_measured_once_more() {
    let mut bench = Bench::measured("anew", 60);
    assert_eq!(bench.goes(20, true, 60, 0), None);
    bench.count = 10;
    assert_eq!(bench.goes(2, true, 30, 0), Some(MEASURES));
    assert_eq!(bench.goes(12, false, 30, 0), None);
    assert_eq!(bench.goes(30, true, 30, 0), None);
}

/// The display counts on: only Home says that it is another channel.
#[test]
fn another_channel_is_measured_once_more() {
    let mut bench = Bench::new("channel");
    let wants = |bench: &Bench, seq: u32, channel: &str| {
        let text =
            format!("boot=this-start\nseq={seq}\nsource=analog\nchannel={channel}\nmhz=5800\n");
        bench.g.write("data/tinkerglass/run/radio/want", &text);
    };
    wants(&bench, 1, "R1");
    // weak there, for long
    bench.goes(200, false, 30, 0);
    assert_eq!(bench.goes(20, true, 30, 0), None);
    // the same one is asked for again
    wants(&bench, 2, "R1");
    assert_eq!(bench.goes(1, true, 30, 0), None);
    wants(&bench, 3, "R2");
    assert_eq!(bench.goes(1, true, 60, 0), Some(MEASURES));
    assert_eq!(bench.goes(12, false, 60, 0), None);
    assert_eq!(bench.goes(20, true, 60, 0), None);
    assert_eq!(bench.goes(10, true, 45, 0), Some(LOSES));
}

/// Until the receiver has found the signal there are no pictures: that is not how many it has.
#[test]
fn the_dark_moment_between_two_channels_is_no_measure() {
    let mut bench = Bench::new("dark");
    let wants = |bench: &Bench, channel: &str| {
        let text = format!("boot=this-start\nseq=1\nsource=analog\nchannel={channel}\nmhz=5800\n");
        bench.g.write("data/tinkerglass/run/radio/want", &text);
    };
    wants(&bench, "R1");
    bench.goes(30, false, 60, 0);
    wants(&bench, "R2");
    // of the channel before
    assert_eq!(bench.goes(1, true, 60, 0), Some(MEASURES));
    assert_eq!(bench.goes(4, false, 0, 0), Some(MEASURES));
    // one window later the view is there, and stays as long as nothing is lost
    assert_eq!(bench.goes(10, false, 60, 0), Some(MEASURES));
    assert_eq!(bench.goes(1, false, 60, 0), None);
    assert_eq!(bench.goes(20, true, 60, 0), None);
    assert_eq!(bench.goes(10, true, 45, 0), Some(LOSES));
    // where nothing is sent it does not wait for ever
    wants(&bench, "R3");
    bench.goes(9, false, 0, 0);
    assert_eq!(bench.goes(12, false, 5, 0), Some(LOSES), "its rest");
    assert!(!bench.receiver.alone.is_empty());
}

#[test]
fn who_cannot_be_sent_away_does_not_hold_up_the_others_for_ever() {
    let mut bench = Bench::new("before");
    assert_eq!(bench.goes(14, true, 60, 0), Some(MEASURES));
    assert_eq!(bench.goes(3, true, 60, 0), None);
    assert_eq!(bench.goes(10, true, 50, 0), Some(LOSES));
}

/// 20 minutes with somebody who comes back whenever he may, at a very weak signal: half to all of the pictures, never the same for long.
/// Four stops at most, and in one of the eight runs a fifth: the goggles' own picture comes before the view of others, and what only a few
/// bad moments had without a viewer is no measure for it.
#[test]
fn an_uneven_weak_signal_is_not_stopped_again_and_again() {
    let mut fifths = 0;
    for seed in 1..=8u64 {
        let mut bench = Bench::new("uneven");
        let (mut random, mut left, mut pictures) = (seed, 0, 60);
        let (mut stops, mut was, mut watched) = (0, None, 0);
        for _ in 0..1200 {
            if left == 0 {
                random = random
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                left = 3 + (random >> 40) % 12;
                pictures = 30 + (random >> 50) % 31;
            }
            left -= 1;
            bench.second(pictures, 0);
            let why = bench.receiver.look(bench.now, ID, was.is_none());
            stops += u32::from(why == Some(LOSES) && was != why);
            watched += u32::from(why.is_none());
            was = why;
        }
        println!("stops in 20 minutes: {stops}, watched {watched} s");
        assert!(stops <= 5, "{seed}: {stops}");
        fifths += u32::from(stops == 5);
    }
    assert!(fifths <= 1, "{fifths} of 8 with a fifth stop");
}

#[test]
fn each_rest_is_longer_until_it_was_well_for_long() {
    let mut bench = Bench::measured("grows", 60);
    let rest = |bench: &mut Bench| {
        assert_eq!(bench.goes(12, true, 60, 0), None);
        let mut long = 0;
        while bench.goes(1, true, 40, 0).is_none() {}
        while bench.goes(1, false, 60, 0).is_some() {
            long += 1;
        }
        long + 1
    };
    let all: Vec<u32> = (0..6).map(|_| rest(&mut bench)).collect();
    assert_eq!(all, [60, 120, 240, 480, 960, 960]);
    assert_eq!(bench.goes(1300, true, 60, 0), None);
    assert_eq!(rest(&mut bench), 60);
}

#[test]
fn a_moment_without_the_receiver_forgets_nothing() {
    let mut bench = Bench::measured("moment", 60);
    assert_eq!(bench.goes(10, true, 50, 0), Some(LOSES));
    for _ in 0..3 {
        bench.now += Duration::from_secs(1);
        assert_eq!(bench.receiver.look(bench.now, None, false), Some(LOSES));
        assert_eq!(bench.goes(1, false, 60, 0), Some(LOSES));
    }
    // it has ended: Home alone is not held up
    let mut last = Some(LOSES);
    for _ in 0..12 {
        bench.now += Duration::from_secs(1);
        last = bench.receiver.look(bench.now, None, false);
    }
    assert_eq!(last, None);
    // back again before the rest is over, and to be measured after it
    assert_eq!(bench.goes(1, false, 60, 0), Some(LOSES));
    assert!(bench.receiver.alone.is_empty());
    // another one has nothing to do with it
    bench.second(60, 0);
    let other = bench.receiver.look(bench.now, Some("fpvos"), false);
    assert_eq!(other, Some(MEASURES));
}

#[test]
fn late_pictures_of_analogs_count_twice_in_a_row() {
    let mut bench = Bench::measured("lates", 60);
    bench.says(1);
    bench.goes(1, false, 60, 0);
    // about the time before the viewer
    bench.says(9);
    assert_eq!(bench.goes(12, true, 60, 0), None);
    let mut says = |late| {
        bench.says(late);
        bench.goes(10, true, 60, 0).is_some()
    };
    assert!(![4, 0, 4, 3, 3].into_iter().any(&mut says));
    assert!(!says(4) && says(5));
}

#[test]
fn without_a_picture_there_is_nothing_to_lose() {
    let mut bench = Bench::new("silent");
    for second in 0..30 {
        bench.now += Duration::from_secs(1);
        assert_eq!(bench.receiver.look(bench.now, ID, second > 10), None);
    }
}
