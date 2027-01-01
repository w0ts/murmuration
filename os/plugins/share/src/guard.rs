//! What sharing leaves to the receiver: memory, coolness and the processor. When one of them gets little it takes less, then nothing, and
//! does not begin again for a while. The limits are guesses until the bench test.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MEMORY: &str = "proc/meminfo";
const PROCESSORS: &str = "proc/stat";
/// The usual place (`/sys/class/thermal`) is empty on these goggles. In thousandths of a degree.
const HEAT: &str = "sys/devices/platform/soc/f8100000.apb/f8046000.omc";
const SENSORS: [&str; 5] = ["temp0", "temp1", "temp2", "temp3", "temp4"];

/// Less, and nothing. The goggles alone have 56 MB available and 54 degrees; with Analog a fifth of the processors rests.
const MEMORY_KB: [u64; 2] = [46_000, 40_000];
const DEGREES: [u64; 2] = [70, 75];
const RESTS_PERCENT: [u64; 2] = [12, 8];
const UNKNOWN: &str = "State of the goggles unknown";
const BUSY: &str = "Paused: receiver needs the processor";
/// So often one after the other: the processors are all busy for a moment now and then.
const TIMES: u32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Fine,
    /// Fewer pictures, where we make them.
    Less,
    /// Why, for the user.
    Stop(&'static str),
}

pub struct Guard {
    root: PathBuf,
    /// After a stop.
    rests: Duration,
    stopped: Option<(Instant, &'static str)>,
    /// The processors' ticks: at rest, all.
    before: Option<(u64, u64)>,
    busy: [u32; 2],
}

impl Guard {
    pub fn new(root: &Path, rests: Duration) -> Self {
        Guard {
            root: root.into(),
            rests,
            stopped: None,
            before: None,
            busy: [0; 2],
        }
    }

    /// `beside`: a receiver runs. Then nothing may be unknown, and the processors count.
    pub fn look(&mut self, beside: bool) -> Level {
        let level = self.level(beside);
        if let Level::Stop(why) = level {
            self.stopped = Some((Instant::now(), why));
        }
        self.stopped.take_if(|(at, _)| at.elapsed() >= self.rests);
        // without the receiver there is nothing to spare. But it may be gone for one look only: the rest goes on
        let counts = |why: &str| beside || ![UNKNOWN, BUSY].contains(&why);
        match self.stopped.filter(|(_, why)| counts(why)) {
            Some((_, why)) => Level::Stop(why),
            None => level,
        }
    }

    fn level(&mut self, beside: bool) -> Level {
        let (memory, heat, rest) = (memory(&self.root), heat(&self.root), self.rest());
        let is_known = memory.is_some() && heat.is_some();
        if beside && !is_known {
            return Level::Stop(UNKNOWN);
        }
        let few = memory.map(|kb| MEMORY_KB.map(|limit| kb < limit));
        let hot = heat.map(|degrees| DEGREES.map(|limit| degrees >= limit));
        let rest = rest.filter(|_| beside);
        for (busy, limit) in self.busy.iter_mut().zip(RESTS_PERCENT) {
            let is_busy = rest.is_some_and(|rest| rest < limit);
            *busy = if is_busy { *busy + 1 } else { 0 };
        }
        let busy = self.busy.map(|times| times >= TIMES);
        let all = [
            (few.unwrap_or_default(), "Paused: memory is low"),
            (hot.unwrap_or_default(), "Paused: high temperature"),
            (busy, BUSY),
        ];
        if let Some((_, why)) = all.iter().find(|([_, stop], _)| *stop) {
            return Level::Stop(why);
        }
        if all.iter().any(|([less, _], _)| *less) {
            Level::Less
        } else {
            Level::Fine
        }
    }

    /// How much of all processors rested since the last look, in percent.
    fn rest(&mut self) -> Option<u64> {
        let text = fs::read_to_string(self.root.join(PROCESSORS)).ok();
        let now = text.as_deref().and_then(ticks);
        let before = std::mem::replace(&mut self.before, now);
        let ((rest, all), (rest_before, all_before)) = (now?, before?);
        let all = all.checked_sub(all_before).filter(|all| *all > 0)?;
        Some(rest.saturating_sub(rest_before) * 100 / all)
    }
}

fn memory(root: &Path) -> Option<u64> {
    let text = fs::read_to_string(root.join(MEMORY)).ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix("MemAvailable:"))?;
    line.split_whitespace().next()?.parse().ok()
}

/// The hottest one.
fn heat(root: &Path) -> Option<u64> {
    let folder = root.join(HEAT);
    let read = |name: &&str| fs::read_to_string(folder.join(name)).ok();
    let all = SENSORS.iter().filter_map(read);
    let all = all.filter_map(|text| text.trim().parse::<u64>().ok());
    all.max().filter(|t| *t > 0).map(|t| t / 1000)
}

/// Of the first line: user, nice, system, idle, waiting for the storage, and so on.
fn ticks(text: &str) -> Option<(u64, u64)> {
    let line = text.lines().next()?.strip_prefix("cpu ")?;
    let all: Vec<u64> = line
        .split_whitespace()
        .map_while(|n| n.parse().ok())
        .take(8)
        .collect();
    let rest = all.get(3)? + all.get(4)?;
    Some((rest, all.iter().sum()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Goggles;

    const REST: Duration = Duration::from_millis(80);

    fn stops(level: Level, word: &str) -> bool {
        matches!(level, Level::Stop(why) if why.contains(word))
    }

    #[test]
    fn little_memory_or_heat_is_less_then_nothing_and_not_again_at_once() {
        let g = Goggles::new("guard");
        let mut guard = Guard::new(g.root(), REST);
        assert_eq!(guard.look(true), Level::Fine);
        g.state(45_000, 54);
        assert_eq!(guard.look(false), Level::Less);
        g.state(39_000, 54);
        assert!(stops(guard.look(false), "memory"));
        g.state(60_000, 54);
        assert!(stops(guard.look(false), "memory"), "not again for a while");
        std::thread::sleep(REST);
        assert_eq!(guard.look(false), Level::Fine);
        g.state(60_000, 71);
        assert_eq!(guard.look(true), Level::Less);
        g.state(60_000, 75);
        assert!(stops(guard.look(true), "high temperature"));
    }

    #[test]
    fn beside_a_receiver_nothing_may_be_unknown() {
        let g = Goggles::new("unknown");
        g.write("proc/meminfo", "MemTotal: 5 kB\n");
        assert_eq!(Guard::new(g.root(), REST).look(false), Level::Fine);
        let mut guard = Guard::new(g.root(), REST);
        assert!(stops(guard.look(true), "unknown"));
        assert_eq!(guard.look(false), Level::Fine, "the receiver is gone");
        g.state(60_000, 54);
        assert!(stops(guard.look(true), "unknown"), "for a moment only");
        std::thread::sleep(REST);
        assert_eq!(guard.look(true), Level::Fine);
    }

    #[test]
    fn busy_processors_count_beside_a_receiver_and_only_when_they_stay_so() {
        let g = Goggles::new("busy");
        let mut guard = Guard::new(g.root(), REST);
        let mut all = [0, 0];
        let mut next = |guard: &mut Guard, beside, rest| {
            all = [all[0] + 100 - rest, all[1] + rest];
            g.write(
                "proc/stat",
                &format!("cpu  {} 0 0 {} 0 0 0 0 0 0\ncpu0 1\n", all[0], all[1]),
            );
            guard.look(beside)
        };
        for rest in [20, 5, 5, 20, 5, 5] {
            assert_eq!(next(&mut guard, true, rest), Level::Fine);
        }
        assert!(stops(next(&mut guard, true, 5), "processor"));
        std::thread::sleep(REST);
        for rest in [20, 10, 10] {
            assert_eq!(next(&mut guard, true, rest), Level::Fine);
        }
        assert_eq!(next(&mut guard, true, 10), Level::Less);
        for _ in 0..5 {
            assert_eq!(next(&mut guard, false, 0), Level::Fine);
        }
    }
}
