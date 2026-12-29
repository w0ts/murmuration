//! Whether the goggles still hear their network. Now and then the Wi-Fi chip goes deaf: what is sent to everybody no longer
//! arrives, so nobody finds the goggles, while the connection is there and answers to our own packets come (measured
//! 2026-12-28; why is not known). Joining again did not help. So this listens, calls, and tries one more thing after the
//! other; the log then says which one helped.

use std::fs;
use std::net::{Ipv4Addr, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::control::Control;
use crate::lease::Lease;
use crate::run::{run, Done, Stop};
use crate::system::System;

const EVERY: Duration = Duration::from_secs(20);
/// Answers to our own call do not count.
const SETTLES: Duration = Duration::from_secs(2);
const PACKETS: u32 = 5;
const BETWEEN: Duration = Duration::from_millis(50);
const LONGEST: Duration = Duration::from_secs(3);
/// Throws away what comes.
const DISCARD: u16 = 9;
/// A quiet network looks the same: that does not fill the log.
const LINES_MAX: u32 = 60;

/// What is tried, in this order, one with each call. Afterwards it only calls.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Try {
    Call,
    /// The driver only tells the chip when it changes.
    PowerSave,
    /// As Android does when its screen goes on: some chips leave out what goes to everybody while it is off.
    ScreenOn,
}
const TRIES: [Try; 4] = [Try::Call, Try::Call, Try::PowerSave, Try::ScreenOn];

#[derive(Debug, PartialEq)]
enum News {
    Deaf,
    HearsAgain(Duration, Try),
}

/// What was heard, without the goggles' part.
#[derive(Default)]
struct Heard {
    /// At the start of this stretch.
    from: Option<u64>,
    deaf: Option<Instant>,
    tries: usize,
    last: Option<Try>,
}

impl Heard {
    /// At the end of a stretch: what to try now, and what is new.
    fn judge(&mut self, count: u64, now: Instant) -> (Try, Option<News>) {
        // smaller: the interface is a new one
        let deaf = self.from.is_some_and(|from| from == count);
        self.from = None;
        if !deaf {
            let since = self.deaf.take();
            let last = self.last.take();
            self.tries = 0;
            let news = since.map(|at| News::HearsAgain(now - at, last.unwrap_or(Try::Call)));
            return (Try::Call, news);
        }
        let news = self.deaf.is_none().then_some(News::Deaf);
        self.deaf.get_or_insert(now);
        let what = TRIES.get(self.tries).copied().unwrap_or(Try::Call);
        self.tries += 1;
        self.last = Some(what);
        (what, news)
    }
}

pub struct Ear {
    counter: PathBuf,
    interface: String,
    next: Instant,
    settled: Instant,
    heard: Heard,
    lines: u32,
    /// Each kind of failure is told once.
    failed: Vec<&'static str>,
}

impl Ear {
    pub fn new(s: &System, interface: &str) -> Self {
        let now = Instant::now();
        Ear {
            counter: s
                .root
                .join("sys/class/net")
                .join(interface)
                .join("statistics/rx_packets"),
            interface: interface.into(),
            next: now + EVERY,
            settled: now + SETTLES,
            heard: Heard::default(),
            lines: 0,
            failed: vec![],
        }
    }

    /// The connection is new, or an aircraft is near: nothing is sent, and what was counted does not count.
    pub fn rest(&mut self) {
        let now = Instant::now();
        (self.next, self.settled) = (now + EVERY, now + SETTLES);
        self.heard = Heard::default();
    }

    /// Lines for the log. `Err` only when all of it stops.
    pub fn listen(
        &mut self,
        s: &System,
        control: &Control,
        busybox: &Path,
        lease: &Lease,
    ) -> Done<Vec<String>> {
        // no counter: nothing can be told, and nothing is done
        let Some(count) = count(&self.counter) else {
            return Ok(vec![]);
        };
        let now = Instant::now();
        if now >= self.settled && self.heard.from.is_none() {
            self.heard.from = Some(count);
        }
        if now < self.next {
            return Ok(vec![]);
        }
        let (what, news) = self.heard.judge(count, now);
        let mut lines: Vec<String> = news.map(tell).into_iter().collect();
        lines.extend(self.attempt(what, s, control)?);
        lines.extend(self.call(s, busybox, lease)?);
        let now = Instant::now();
        (self.next, self.settled) = (now + EVERY, now + SETTLES);
        let left = LINES_MAX.saturating_sub(self.lines);
        lines.truncate(usize::try_from(left).unwrap_or(0));
        self.lines += u32::try_from(lines.len()).unwrap_or(LINES_MAX);
        Ok(lines)
    }

    fn attempt(&mut self, what: Try, s: &System, control: &Control) -> Done<Option<String>> {
        match what {
            Try::Call => Ok(None),
            Try::PowerSave => Ok(self
                .change_power_save(s)?
                .and_then(|why| self.fails("power save", &why))),
            Try::ScreenOn => {
                let said = control.ask("DRIVER SETSUSPENDMODE 0");
                Ok(match said.as_deref().map(str::trim) {
                    Some("OK" | "0") => None,
                    said => self.fails("screen on", said.unwrap_or("no answer")),
                })
            }
        }
    }

    /// On and off again. Whatever comes between, a stop too, "off" is said, and once more when that fails.
    fn change_power_save(&self, s: &System) -> Done<Option<String>> {
        let set = |word: &str, stop: &Stop| {
            let mut iw = s.program("iw");
            iw.args(["dev", &self.interface, "set", "power_save", word]);
            run(&mut iw, LONGEST, stop)
        };
        let on = set("on", &s.stop);
        let whatever_comes = Stop::default();
        let mut off = set("off", &whatever_comes)?;
        if off.is_err() {
            off = set("off", &whatever_comes)?;
        }
        Ok(on?.and(off).err())
    }

    /// First packets to the router: they wake the chip. Then everybody is told our address: the driver sends that another
    /// way, which does not wake it.
    fn call(&mut self, s: &System, busybox: &Path, lease: &Lease) -> Done<Vec<String>> {
        let mut lines = vec![];
        if let Some(router) = lease.router {
            let own = lease.address.parse().unwrap_or(Ipv4Addr::UNSPECIFIED);
            let socket = UdpSocket::bind((own, 0));
            for _ in 0..PACKETS {
                // a refusal by the router is an answer, too
                if let Err(e) = &socket {
                    lines.extend(self.fails("call", &e.to_string()));
                    break;
                }
                let _ = socket.as_ref().map(|s| s.send_to(&[0], (router, DISCARD)));
                s.stop.nap(BETWEEN)?;
            }
        }
        let mut arping = std::process::Command::new(busybox);
        arping.args(["arping", "-U", "-c", "1", "-w", "1", "-I", &self.interface]);
        arping.arg(&lease.address);
        if let Err(why) = run(&mut arping, LONGEST, &s.stop)? {
            // nobody answers such a call, and some versions say that as a failure without a word
            if !why.contains("Received 0") {
                lines.extend(self.fails("arping", &why));
            }
        }
        Ok(lines)
    }

    fn fails(&mut self, what: &'static str, why: &str) -> Option<String> {
        if self.failed.contains(&what) {
            return None;
        }
        self.failed.push(what);
        let why = why.lines().next().unwrap_or_default();
        Some(format!("{what} does not work here: {why}"))
    }
}

fn count(file: &Path) -> Option<u64> {
    fs::read_to_string(file).ok()?.trim().parse().ok()
}

fn tell(news: News) -> String {
    match news {
        News::Deaf => "nothing is heard from the network: calling".into(),
        News::HearsAgain(after, last) => {
            format!(
                "heard again after {} s, tried last: {last:?}",
                after.as_secs()
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_thing_after_the_other_until_it_hears() {
        let mut heard = Heard::default();
        let now = Instant::now();
        // the first stretch has no start
        assert_eq!(heard.judge(10, now), (Try::Call, None));
        let mut tried = vec![];
        for turn in 0..6 {
            heard.from = Some(10);
            let (what, news) = heard.judge(10, now);
            assert_eq!(news, (turn == 0).then_some(News::Deaf));
            tried.push(what);
        }
        assert_eq!(tried[..4], TRIES);
        assert_eq!(tried[4..], [Try::Call; 2]);
        heard.from = Some(10);
        let later = now + Duration::from_secs(60);
        let again = News::HearsAgain(Duration::from_secs(60), Try::Call);
        assert_eq!(heard.judge(11, later), (Try::Call, Some(again)));
        // from the first again, and a counter that began anew is no silence
        heard.from = Some(11);
        assert_eq!(heard.judge(2, later), (Try::Call, None));
    }
}
