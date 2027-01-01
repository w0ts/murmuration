//! How the goggles are doing. The readings, their sources and their arithmetic are the ones of tinkerglass's console
//! (device/core/settings/settings.c, "Info"), so both say the same. What cannot be read says "Unknown".

use std::fs;

use home_ui::contract::{PATH_DATA_ROOT, PATH_SOC_MONITOR, PATH_VENDOR_MOUNT};
use home_ui::tg::{self, Room};

use crate::battery::Course;
use crate::scan::{after, number};
use crate::slot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Battery,
    Processor,
    ProcessorHeat,
    RadioHeat,
    Fan,
    Memory,
    Swap,
    Card,
    Data,
    Vendor,
    Uptime,
}

impl What {
    pub const ALL: [What; 11] = [
        What::Battery,
        What::Processor,
        What::ProcessorHeat,
        What::RadioHeat,
        What::Fan,
        What::Memory,
        What::Swap,
        What::Card,
        What::Data,
        What::Vendor,
        What::Uptime,
    ];

    pub fn label(self) -> &'static str {
        match self {
            What::Battery => "Battery",
            What::Processor => "CPU",
            What::ProcessorHeat => "CPU temperature",
            What::RadioHeat => "Radio temperature",
            What::Fan => "Fan",
            What::Memory => "Memory",
            What::Swap => "Swap",
            What::Card => "SD card",
            What::Data => "Settings storage",
            What::Vendor => "System storage",
            What::Uptime => "Uptime",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub value: String,
    pub detail: String,
    /// Of a bar
    pub percent: Option<i32>,
    /// Nearly full is a problem
    pub fills: bool,
}

impl Default for Reading {
    fn default() -> Self {
        Self::of("Unknown", "")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tone {
    Fine,
    Warning,
    Bad,
}

impl Reading {
    fn of(value: impl Into<String>, detail: impl Into<String>) -> Self {
        Self { value: value.into(), detail: detail.into(), percent: None, fills: false }
    }

    pub fn tone(&self) -> Tone {
        match self.percent {
            Some(95..) if self.fills => Tone::Bad,
            Some(80..) if self.fills => Tone::Warning,
            _ => Tone::Fine,
        }
    }
}

fn read(path: &str) -> Option<String> {
    let bytes = fs::read(tg::path(path)).ok().filter(|b| !b.is_empty())?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The number at the beginning of a file, 0 when there is none
fn read_number(path: &str) -> Option<i64> {
    read(path).map(|text| number(&text).map_or(0, |(n, _)| n))
}

/// "64 GB", "1.5 GB". Whole numbers only: printing or reading a decimal number costs the program 20 KB
pub(crate) fn size(bytes: f64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let bytes = bytes as u64;
    let step = (1..UNITS.len()).take_while(|&step| bytes >> (10 * step) > 0).count();
    let (shift, unit) = (10 * step, UNITS[step]);
    if step == 0 || bytes >> shift >= 10 {
        return format!("{} {unit}", rounded(bytes, shift));
    }
    let tenths = rounded(bytes * 10, shift);
    format!("{}.{} {unit}", tenths / 10, tenths % 10)
}

/// n / 2^shift, a half to the even number, as C prints it
fn rounded(n: u64, shift: usize) -> u64 {
    let (whole, rest, half) = (n >> shift, n & ((1 << shift) - 1), (1 << shift) / 2);
    whole + u64::from(rest > half || (rest == half && half > 0 && whole % 2 == 1))
}

fn usage(room: Room) -> Reading {
    let percent = (room.used * 100.0 / room.all) as i32;
    Reading { percent: Some(percent), ..Reading::of(format!("{} free", size(room.left)), format!("{} of {} used", size(room.used), size(room.all))) }
}

/// Two lines of /proc/meminfo, in bytes
fn meminfo(all: &str, left: &str) -> Option<Room> {
    let text = read("/proc/meminfo")?;
    let bytes = |key| after(&text, key).map(|kb| kb as f64 * 1024.0);
    let (all, left) = (bytes(all)?, bytes(left)?);
    (left >= 0.0 && left <= all).then_some(Room { left, used: all - left, all })
}

fn memory() -> Option<Reading> {
    meminfo("MemTotal:", "MemAvailable:").filter(|room| room.all > 0.0).map(usage)
}

/// Full is usual: what is free says little
fn swap() -> Option<Reading> {
    let room = meminfo("SwapTotal:", "SwapFree:")?;
    if room.all == 0.0 {
        return Some(Reading::of("None", ""));
    }
    Some(Reading { value: format!("{} used", size(room.used)), ..usage(room) })
}

fn disk(mount: &str) -> Option<Reading> {
    tg::room(&tg::path(mount)).map(|room| Reading { fills: true, ..usage(room) })
}

fn card(card: slot::State) -> Option<Reading> {
    if card.is == slot::Is::Ready {
        return disk(slot::CARD);
    }
    Some(Reading::of(card.brief(), card.help()))
}

fn uptime() -> Option<Reading> {
    let minutes = read_number("/proc/uptime")? / 60;
    let value = if minutes >= 60 { format!("{} h {} min", minutes / 60, minutes % 60) } else { format!("{minutes} min") };
    Some(Reading::of(value, "Since power-on"))
}

fn degrees(tenths: i64) -> i64 {
    (tenths + if tenths < 0 { -5 } else { 5 }) / 10
}

/// The processor's sensors, in 1/1000 degree, the coldest first; empty: nobody knows.
/// DJI starts the monitor; a stopped one keeps its last values, so they are not shown
fn sensors() -> Vec<i64> {
    let on = read_number(&format!("{PATH_SOC_MONITOR}/start")).is_some_and(|on| on != 0);
    let one = |n| read_number(&format!("{PATH_SOC_MONITOR}/temp{n}")).filter(|t| (1..150_000).contains(t));
    let mut heat: Vec<i64> = (0..8).take_while(|_| on).filter_map(one).collect();
    heat.sort_unstable();
    heat
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Heat {
    #[default]
    Fine,
    Hot,
    /// No sensor can be read. Not to be taken for cool
    Unknown,
}

/// In 1/1000 degree. As HDZero's program has it (GUARD_HOT)
pub const HOT: i64 = 80_000;

/// Unless it is fine, nothing that can wait should make it hotter
pub fn heat() -> Heat {
    heat_from(HOT)
}

/// With another limit than [`HOT`], for what has to rest earlier
pub fn heat_from(hot: i64) -> Heat {
    match sensors().last() {
        None => Heat::Unknown,
        Some(most) if *most >= hot => Heat::Hot,
        Some(_) => Heat::Fine,
    }
}

/// The one in the middle, in 1/1000 degree
fn middle(heat: &[i64]) -> Option<i64> {
    let n = heat.len();
    let upper = *heat.get(n / 2)?;
    Some(if n % 2 == 1 { upper } else { (heat[n / 2 - 1] + upper) / 2 })
}

fn whole(t: i64) -> i64 {
    (t + 500) / 1000
}

/// "CPU temperature" as a number
pub fn processor_degrees() -> Option<i32> {
    i32::try_from(whole(middle(&sensors())?)).ok()
}

fn processor_heat() -> Option<Reading> {
    let heat = sensors();
    let n = heat.len();
    let (first, last, middle) = (*heat.first()?, *heat.last()?, middle(&heat)?);
    let s = if n == 1 { "" } else { "s" };
    Some(Reading::of(format!("{} °C", whole(middle)), format!("{n} sensor{s}, {} to {} °C", whole(first), whole(last))))
}

fn radio_heat() -> Option<Reading> {
    let line = tg::dji_report(c"rf_temperature_group")?;
    let (_, rest) = number(line.strip_prefix("rf_temperature_group,")?)?;
    let (tenths, _) = number(rest.strip_prefix("<->")?).filter(|(t, _)| *t != 0)?;
    Some(Reading::of(format!("{} °C", degrees(tenths)), ""))
}

fn fan() -> Option<Reading> {
    let line = tg::dji_report(c"fan capture cnt[")?;
    let reading = Reading::of(format!("{} rpm", after(&line, "rpm[")?), "");
    Some(match after(&line, "target[") {
        Some(t @ 0..=100) => Reading { percent: Some(t as i32), detail: format!("Set to {t}%"), ..reading },
        _ => reading,
    })
}

/// The time all cores were busy, and all of it, since the goggles started
#[derive(Clone, Copy, Debug)]
struct Times {
    busy: u64,
    all: u64,
    at: i64,
}

fn times(now: i64) -> Option<Times> {
    let text = read("/proc/stat")?;
    let mut rest = text.strip_prefix("cpu")?;
    let v: Vec<u64> = std::iter::from_fn(|| {
        let (n, after) = number(rest)?;
        rest = after;
        u64::try_from(n).ok()
    })
    .take(8)
    .collect();
    if v.len() < 4 {
        return None;
    }
    let all = v.iter().sum();
    // not idle, not waiting for storage
    let busy = all - v[3] - v.get(4).unwrap_or(&0);
    Some(Times { busy, all, at: now })
}

/// Takes the readings. It remembers what only shows between two looks.
#[derive(Debug, Default)]
pub struct Meter {
    pub battery: Course,
    last: Option<Times>,
    /// Percent of the time that the processor was busy
    share: Option<i32>,
}

impl Meter {
    pub fn take(&mut self, now: i64, slot: slot::State) -> [Reading; What::ALL.len()] {
        What::ALL.map(|what| {
            match what {
                What::Battery => self.battery(now),
                What::Processor => self.processor(now),
                What::ProcessorHeat => processor_heat(),
                What::RadioHeat => radio_heat(),
                What::Fan => fan(),
                What::Memory => memory(),
                What::Swap => swap(),
                What::Card => card(slot),
                What::Data => disk(PATH_DATA_ROOT),
                What::Vendor => disk(PATH_VENDOR_MOUNT),
                What::Uptime => uptime(),
            }
            .unwrap_or_default()
        })
    }

    fn battery(&mut self, now: i64) -> Option<Reading> {
        let b = tg::battery()?;
        self.battery.note(b.percent, b.charging, now);
        let detail = match (self.battery.minutes(), b.heat) {
            (Some(left), _) => {
                let (before, end) = if b.charging { ("Charging, ", "to full") } else { ("About ", "left") };
                format!("{before}{} h {:02} min {end}", left / 60, left % 60)
            }
            (None, Some(tenths)) => format!("{} °C{}", degrees(tenths.into()), if b.charging { ", charging" } else { "" }),
            (None, None) => if b.charging { "Charging" } else { "" }.into(),
        };
        let percent = Some(b.percent).filter(|p| (0..=100).contains(p));
        Some(Reading { percent, ..Reading::of(format!("{}%", b.percent), detail) })
    }

    /// The share of time all cores were busy since the last look
    fn processor(&mut self, now: i64) -> Option<Reading> {
        const SHORTEST_MS: i64 = 500;
        /// It is not "now" any more: the page was closed
        const LONGEST_MS: i64 = 10_000;
        let t = times(now)?;
        match self.last {
            Some(last) if now - last.at <= LONGEST_MS => {
                if now - last.at >= SHORTEST_MS {
                    if t.all > last.all && t.busy >= last.busy {
                        let all = t.all - last.all;
                        self.share = i32::try_from(((t.busy - last.busy) * 100 + all / 2) / all).ok();
                    }
                    self.last = Some(t);
                }
            }
            _ => (self.last, self.share) = (Some(t), None),
        }
        let value = self.share.map_or("–".into(), |s| format!("{s}%"));
        Some(Reading { percent: self.share, ..Reading::of(value, load().unwrap_or_default()) })
    }
}

fn load() -> Option<String> {
    let text = read("/proc/loadavg")?;
    let mut loads = text.split_ascii_whitespace().map_while(one_decimal);
    let (one, five, fifteen) = (loads.next()?, loads.next()?, loads.next()?);
    Some(format!("{one}, {five}, {fifteen}"))
}

/// "1.27" as "1.3"
fn one_decimal(text: &str) -> Option<String> {
    let (whole, part) = text.split_once('.').unwrap_or((text, "0"));
    let digit = |at: usize| part.as_bytes().get(at).map_or(0, |d| u32::from(d.wrapping_sub(b'0')));
    let good = !part.is_empty() && part.bytes().all(|d| d.is_ascii_digit());
    let tenths = whole.parse::<u32>().ok().filter(|_| good)?.checked_mul(10)?.checked_add(digit(0) + u32::from(digit(1) >= 5))?;
    Some(format!("{}.{}", tenths / 10, tenths % 10))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        let said = [0.0, 1023.0, 1024.0, 10.0 * 1024.0, (1.55f64 * 1073741824.0).ceil(), 5e15].map(size);
        assert_eq!(said, ["0 B", "1023 B", "1.0 KB", "10 KB", "1.6 GB", "4547 TB"]);
        assert_eq!([1280.0, 1408.0, 10.5 * 1024.0, 11.5 * 1024.0, 9.99 * 1024.0].map(size), ["1.2 KB", "1.4 KB", "10 KB", "12 KB", "10.0 KB"]);
    }

    #[test]
    fn one_place_behind_the_point() {
        assert_eq!(["1.27", "0.05", "12.349", "9.96", "3"].map(|t| one_decimal(t).unwrap()), ["1.3", "0.1", "12.3", "10.0", "3.0"]);
        assert_eq!(["x", "1.", "1.x", "-1.0", "", "4294967295.0"].map(one_decimal), [const { None }; 6]);
    }

    #[test]
    fn nearly_full() {
        let at = |percent, fills| Reading { percent, fills, ..Reading::default() }.tone();
        assert_eq!([at(Some(79), true), at(Some(80), true), at(Some(95), true)], [Tone::Fine, Tone::Warning, Tone::Bad]);
        assert_eq!([at(Some(99), false), at(None, true)], [Tone::Fine, Tone::Fine]);
    }

    #[test]
    fn degrees_are_rounded() {
        assert_eq!([254, 255, -255, 0].map(degrees), [25, 26, -26, 0]);
    }
}
