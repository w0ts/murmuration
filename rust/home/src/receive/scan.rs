//! A scan: one receiver listens on all channels, for the page of the channels.

use std::fs;

use home_radio::{Because, Channel, Failure};

use super::{can_scan, lower, scans_by, About, Doing, No, Receive, Turn};
use crate::channels::Source;
use crate::levels::{self, Levels};
use crate::notes::read;
use crate::quietest;

impl Receive {
    pub fn scan(&mut self, t: &mut Turn, source: Source) {
        self.scans_for = source;
        if !can_scan(&t.a, source) {
            // its channels can be chosen all the same
            self.levels = Levels::default();
            self.note = "Scan not supported".into();
            return;
        }
        if !self.receives() && self.asks_first(t, About::Scan(source)) {
            return;
        }
        self.scan_now(t, source, Because::DjiFree);
    }

    pub(super) fn scan_now(&mut self, t: &mut Turn, source: Source, because: Because) {
        self.levels = Levels::default();
        if self.receives() {
            self.note = format!("No scan: {} active", self.running.said());
            return;
        }
        // of an earlier scan; when it cannot be taken away the new one writes over it
        let _ = fs::remove_file(self.file("levels"));
        // by its own receiver in the order of the screen. Another one goes by MHz, as this one's list does, when it is told a channel
        let by = scans_by(source);
        let first = source.about().channels.iter().copied().flatten().next();
        let mhz = first.filter(|_| by != source).map_or(0, |c| c.mhz);
        self.note = match self.ask_for(t, by.about().id, Channel::SCAN, mhz, because) {
            Ok(()) => {
                self.doing = Doing::Scanning;
                self.ends = false;
                self.resume = None;
                String::new()
            }
            Err(No::Armed) => "No scan: drone armed".into(),
            Err(No::ArmedUnknown) => format!("No scan: {}", lower(Failure::ArmedUnknown.text())),
            Err(No::Full) => "No scan: storage is full".into(),
            Err(No::Unknown | No::NotWritten) => "No scan: storage error".into(),
        };
    }

    pub(super) fn scan_tick(&mut self, t: &mut Turn) {
        if !self.is_on_channels(t.a.place) {
            self.back = None;
            // left without a choice: the radio goes back. Refused: again in the next round
            if self.ask_for_dji(t).is_ok() {
                self.let_go(t);
            }
            return;
        }
        if t.is_djis() {
            let switch = t.radio.switch();
            let why = switch.failure().map(Failure::text).or(switch.ended().and_then(|e| e.reason.as_deref()));
            self.note = why.map_or("Scan stopped".into(), |why| format!("Scan stopped: {why}"));
            self.let_go(t);
            t.dirty();
            return;
        }
        self.look_at_levels(t);
    }

    /// A receiver may listen on the other channels beside its picture, too
    pub fn look_at_levels(&mut self, t: &mut Turn) {
        let file = self.file("levels");
        let lives = self.pulse.beats(fs::metadata(&file).and_then(|m| m.modified()).ok(), t.a.now);
        let Some(levels) = read(&file, 2047).filter(|l| !l.is_empty()).map(|l| levels::parse(&l)) else { return };
        let levels = if levels.live.is_empty() && levels.say.is_empty() || lives { levels } else { levels.at_rest() }.after(&self.levels);
        let shown: Vec<i32> = self.scans_for.about().channels.iter().copied().flatten().map(|c| c.mhz).collect();
        let levels = levels.with_quietest(&shown, quietest::ANALOG, &self.levels);
        if levels != self.levels {
            self.levels = levels;
            t.dirty();
        }
    }
}
