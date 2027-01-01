//! The program that shows a recording. It is a process of its own: DJI's decoder library can take it down, and it gives back
//! the decoder and the screen only when it ends. A line goes to it for each wish, and it says how it is.
//!
//! ```text
//! to it     pause | go | seek <ms> | speed <percent>     its end: the pipe is closed. Less than 0: backwards
//! from it   at <ms> go|pause|end|start   a few times a second, and after each wish
//!           why <text>                   it cannot; then it ends
//! ```

use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

use home_ui::child;

use crate::scan::{cut, number};

/// It ended without saying why
pub const STOPPED: &str = "Player stopped";
/// What it says when the screen is not free (rust/player/edge/src/lease.rs)
pub const NO_SCREEN: [&str; 3] = ["Another program shows a picture", "The screen does not answer", "Front camera on"];
/// It must have said something by then
const SILENT_MS: i64 = 6000;
/// What it says so soon after a wish may be of before
const WISH_MS: i64 = 600;
const ENDS: Duration = Duration::from_millis(1500);
const LOOK: Duration = Duration::from_millis(10);
const LINE: usize = 199;
const WHY: usize = 95;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Is {
    #[default]
    Off,
    Opens,
    Goes,
    Paused,
    End,
    /// Backwards it has come to the first picture
    Start,
    Failed,
}

#[derive(Debug, Default)]
pub struct Player {
    pub is: Is,
    /// ms
    pub at: i64,
    /// Why it cannot
    pub why: String,
    child: Option<Child>,
    asked_at: i64,
    by: i64,
    line: Vec<u8>,
}

impl Player {
    /// A lossless recording is HDZero's own (open_ofdm, view/play_home.h). `percent`: only for a replay
    pub fn open(program: &Path, file: &Path, from: i64, percent: Option<i32>, now: i64) -> Self {
        let mut p = Self { is: Is::Opens, at: from, by: now + SILENT_MS, ..Self::default() };
        if !child::can_run(program) {
            p.fail("Player error");
            return p;
        }
        let mut command = Command::new(program);
        if file.extension().is_some_and(|e| e == "cells") {
            command.args(["play", "--home"]);
        }
        match child::start(command.arg(file).arg(from.to_string()).args(percent.map(|p| p.to_string()))) {
            Ok(child) => p.child = Some(child),
            Err(_) => p.fail("Player error"),
        }
        p
    }

    /// It is not started yet
    pub fn to_come(from: i64) -> Self {
        Self { is: Is::Opens, at: from, ..Self::default() }
    }

    pub(crate) fn fail(&mut self, why: &str) {
        self.close();
        self.is = Is::Failed;
        if self.why.is_empty() {
            self.why = why.into();
        }
    }

    /// Whether it is news
    fn heard(&mut self, line: &str, now: i64) -> bool {
        self.by = now + SILENT_MS;
        if let Some(why) = line.strip_prefix("why ") {
            self.why = cut(why, WHY).into();
            return true;
        }
        let said = line.strip_prefix("at ").and_then(number).and_then(|(at, rest)| Some((at.max(0), rest.split_whitespace().next()?)));
        let Some((at, word)) = said.filter(|_| now >= self.asked_at) else { return false };
        let is = match word {
            "pause" => Is::Paused,
            "end" => Is::End,
            "start" => Is::Start,
            _ => Is::Goes,
        };
        let news = is != self.is || at / 250 != self.at / 250;
        (self.is, self.at) = (is, at);
        news
    }

    fn take(&mut self, bytes: &[u8], now: i64) -> bool {
        let mut news = false;
        for b in bytes {
            if *b == b'\n' {
                let line = std::mem::take(&mut self.line);
                news |= self.heard(&String::from_utf8_lossy(&line), now);
            } else if self.line.len() < LINE {
                self.line.push(*b);
            }
        }
        news
    }

    /// Reads without waiting. Whether something is different
    pub fn step(&mut self, now: i64) -> bool {
        let (mut news, mut bytes) = (false, [0; 256]);
        while let Some(from) = self.child.as_mut().and_then(|c| c.stdout.as_mut()) {
            match from.read(&mut bytes) {
                Ok(n) if n > 0 => news |= self.take(&bytes[..n], now),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                _ => {
                    self.fail(STOPPED);
                    return true;
                }
            }
        }
        if self.child.is_some() && now >= self.by {
            self.fail("Player not responding");
            return true;
        }
        news
    }

    fn wish(&mut self, text: &str, now: i64) {
        let Some(to) = self.child.as_mut().and_then(|c| c.stdin.as_mut()) else { return };
        // a whole line or none: a pipe takes so little at once
        if to.write_all(text.as_bytes()).is_err() {
            self.fail("Player not responding");
        } else {
            self.asked_at = now + WISH_MS;
        }
    }

    pub fn pause(&mut self, on: bool, now: i64) {
        self.wish(if on { "pause\n" } else { "go\n" }, now);
        if self.is != Is::Failed {
            self.is = if on { Is::Paused } else { Is::Goes };
        }
    }

    /// And it goes on, if it stood still
    pub fn speed(&mut self, percent: i32, now: i64) {
        self.wish(&format!("speed {percent}\ngo\n"), now);
        if self.is != Is::Failed {
            self.is = Is::Goes;
        }
    }

    pub fn seek(&mut self, ms: i64, now: i64) {
        self.wish(&format!("seek {ms}\n"), now);
        self.at = ms;
        if self.is == Is::End {
            self.is = Is::Goes;
        }
    }

    /// The screen is free when it returns. It ends when its pipe does. If not, it is made to: only the end of the process
    /// surely frees the screen
    pub fn close(&mut self) {
        self.is = Is::Off;
        let Some(mut child) = self.child.take() else { return };
        drop((child.stdin.take(), child.stdout.take()));
        let (began, mut killed) = (Instant::now(), false);
        // stuck in the driver: nothing helps
        while began.elapsed() < 2 * ENDS && matches!(child.try_wait(), Ok(None)) {
            if !killed && began.elapsed() >= ENDS {
                // it may have ended this moment
                let _ = child.kill();
                killed = true;
            }
            sleep(LOOK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;
    use std::fs;

    fn program(d: &Folder, text: &str) -> std::path::PathBuf {
        d.program("player", &format!("#!/bin/sh\n{text}\n"))
    }

    fn until(p: &mut Player, now: i64, done: impl Fn(&Player) -> bool) {
        let began = Instant::now();
        while !done(p) {
            assert!(began.elapsed() < Duration::from_secs(10), "{p:?}");
            p.step(now);
            sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn it_is_told_and_says() {
        let d = Folder::new("player-says");
        let player =
            program(&d, r#"echo "$*" >"$0.args"; echo "at $2 go"; while read -r w; do echo "$w" >>"$0.told"; echo "at 7000 end"; done; echo x >"$0.over""#);
        let mut p = Player::open(&player, Path::new("/card/a b.MOV"), 1200, Some(-50), 0);
        assert_eq!((p.is, p.at), (Is::Opens, 1200));
        until(&mut p, 0, |p| p.is == Is::Goes);
        p.pause(true, 1000);
        p.seek(300, 1000);
        until(&mut p, 1000 + WISH_MS - 1, |p| p.by == 1000 + WISH_MS - 1 + SILENT_MS);
        assert_eq!((p.is, p.at), (Is::Paused, 300)); // what it said counts only later
        p.speed(-25, 1000);
        assert_eq!(p.is, Is::Goes);
        p.pause(false, 0);
        until(&mut p, 5000, |p| p.is == Is::End);
        assert_eq!(p.at, 7000);
        p.seek(0, 5000);
        assert_eq!((p.is, p.at), (Is::Goes, 0));
        let told = "pause\nseek 300\nspeed -25\ngo\ngo\nseek 0\n";
        d.comes_to_read("player.told", told);
        p.close();
        assert_eq!((p.is, p.step(99_999)), (Is::Off, false));
        assert_eq!(fs::read_to_string(d.path("player.told")).unwrap(), told); // and nothing after it
        assert_eq!(fs::read_to_string(d.path("player.args")).unwrap(), "/card/a b.MOV 1200 -50\n");
        assert!(d.path("player.over").exists());
    }

    #[test]
    fn it_says_that_the_screen_is_not_free_as_it_is_heard() {
        let lease = concat!(env!("CARGO_MANIFEST_DIR"), "/../player/edge/src/lease.rs");
        let lease = fs::read_to_string(lease).unwrap();
        NO_SCREEN.iter().for_each(|why| assert!(lease.contains(&format!("\"{why}\"")), "{why}"));
    }

    #[test]
    fn a_lossless_one() {
        let d = Folder::new("player-cells");
        let mut p = Player::open(&program(&d, r#"echo "why $*""#), Path::new("/c/hdz.cells"), 5, None, 0);
        until(&mut p, 0, |p| p.is == Is::Failed);
        assert_eq!(p.why, "play --home /c/hdz.cells 5");
    }

    #[test]
    fn it_cannot() {
        let d = Folder::new("player-cannot");
        let p = Player::open(&d.path("nowhere"), Path::new("a"), 0, None, 0);
        assert_eq!((p.is, &*p.why), (Is::Failed, "Player error"));
        let mut p = Player::open(&program(&d, "exit 1"), Path::new("a"), 0, None, 0);
        until(&mut p, 0, |p| p.is == Is::Failed);
        assert_eq!(p.why, "Player stopped");
        let mut p = Player::open(&program(&d, "cat >/dev/null"), Path::new("a"), 0, None, 0);
        assert!(!p.step(SILENT_MS - 1) && p.step(SILENT_MS));
        assert_eq!((p.is, &*p.why), (Is::Failed, "Player not responding"));
    }

    #[test]
    fn one_that_does_not_end_is_made_to() {
        let d = Folder::new("player-stays");
        let mut p = Player::open(&program(&d, "echo at 1 go; exec sleep 30"), Path::new("a"), 0, None, 0);
        until(&mut p, 0, |p| p.is == Is::Goes);
        let began = Instant::now();
        p.close();
        assert!(began.elapsed() >= ENDS && began.elapsed() < 2 * ENDS);
    }
}
