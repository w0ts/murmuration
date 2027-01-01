//! The program that draws the HUD in fpvOS's look (mods/home/hud): started for a receiver, told what to say, and heard. It has the
//! overlay card itself. When it falls or says nothing any more, the strip is shown again; after the third time until the receiver ends.

use std::io::{ErrorKind, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use home_ui::{child, tg};

/// Said again after that, also when nothing is new. Home_hud ends after 2.5 s of silence
const BEAT_MS: i64 = 500;
/// No answer, or no card, for so long since it was started or could have the card: it hangs
const HANGS_MS: i64 = 3000;
/// Once it has answered: a message without an answer for so long, 1.5 s after the last one at most. What stands there grows old, and
/// a new warning is not to be seen. When Home itself stood still, the answer lies there and is read first
const OLD_MS: i64 = 1000;
/// So long it may need for the card once the strip has let it go. Until then the receiver is not to take it
const TAKES_MS: i64 = 1000;
const REST_MS: i64 = 10_000;
const MOST: u32 = 3;
/// Asked to end, and still there
const LEAVES_MS: i64 = 1000;

struct Running {
    child: Child,
    said: String,
    at: i64,
    /// When it last had the card, answered first, or was started
    good: i64,
    /// Its first answer: it has its letters and can draw
    answered: Option<i64>,
    /// Said then, and nothing heard since
    waits: Option<i64>,
    up: bool,
}

pub(crate) struct Hud {
    program: PathBuf,
    fonts: PathBuf,
    run: PathBuf,
    running: Option<Running>,
    /// Asked to end since then, and not collected yet
    leaving: Vec<(Child, i64)>,
    falls: u32,
    rest: i64,
}

impl Hud {
    pub(crate) fn new(program: PathBuf, fonts: PathBuf, run: PathBuf) -> Self {
        Self { program, fonts, run, running: None, leaving: Vec::new(), falls: 0, rest: 0 }
    }

    /// It can be shown now
    pub(crate) fn is_fit(&self, now: i64) -> bool {
        self.falls < MOST && now >= self.rest && child::can_run(&self.program)
    }

    fn start(&mut self, now: i64) -> std::io::Result<()> {
        let mut command = Command::new(&self.program);
        command.arg(&self.fonts).arg(&self.run).arg(self.run.join("home/hud")).stderr(Stdio::inherit());
        let child = child::start(&mut command)?;
        self.running = Some(Running { child, said: String::new(), at: 0, good: now, answered: None, waits: None, up: false });
        Ok(())
    }

    fn falls(&mut self, why: &str, now: i64) {
        self.falls += 1;
        self.rest = now + REST_MS;
        tg::log('W', &format!("HUD: {why}, time {} of {MOST}. The strip is shown", self.falls));
        if let Some(mut r) = self.running.take() {
            // one that hangs has the card
            let _ = r.child.kill();
            let _ = r.child.wait();
        }
    }

    /// Whether the HUD is on the card
    pub(crate) fn show(&mut self, text: &str, now: i64) -> bool {
        self.collect(now);
        if self.running.is_none() {
            if let Err(why) = self.start(now) {
                self.falls(&format!("cannot be started: {why}"), now);
                return false;
            }
        }
        let Some(r) = &mut self.running else { return false };
        match r.step(text, now) {
            Ok(up) => up,
            Err(why) => {
                self.falls(&why, now);
                false
            }
        }
    }

    /// It cannot draw yet: the strip stays
    pub(crate) fn begins(&self) -> bool {
        self.running.as_ref().is_some_and(|r| r.answered.is_none())
    }

    /// It can have the card now, and will have it in a moment
    pub(crate) fn takes(&self, now: i64) -> bool {
        self.running.as_ref().and_then(|r| r.answered).is_some_and(|at| now - at < TAKES_MS)
    }

    /// No receiver, or another look
    pub(crate) fn end(&mut self, now: i64) {
        if let Some(mut r) = self.running.take() {
            // it ends when nobody can speak to it any more
            drop(r.child.stdin.take());
            self.leaving.push((r.child, now));
        }
        self.collect(now);
    }

    #[cfg(test)]
    pub(crate) fn kill_it(&mut self) -> bool {
        self.running.as_mut().is_some_and(|r| r.child.kill().is_ok())
    }

    /// It hangs from now on
    #[cfg(test)]
    pub(crate) fn stop_it(&self) -> bool {
        self.running.as_ref().is_some_and(|r| Command::new("kill").args(["-STOP", &r.child.id().to_string()]).status().is_ok_and(|s| s.success()))
    }

    /// The receiver has ended: the next one begins anew
    pub(crate) fn forget(&mut self, now: i64) {
        self.end(now);
        (self.falls, self.rest) = (0, 0);
    }

    fn collect(&mut self, now: i64) {
        self.leaving.retain_mut(|(child, since)| {
            if now - *since >= LEAVES_MS {
                let _ = child.kill();
            }
            matches!(child.try_wait(), Ok(None))
        });
    }
}

impl Running {
    fn step(&mut self, text: &str, now: i64) -> Result<bool, String> {
        if let Ok(Some(ended)) = self.child.try_wait() {
            return Err(format!("ended, {ended}"));
        }
        let mut answers = [0u8; 512];
        if let Some(out) = &mut self.child.stdout {
            match out.read(&mut answers) {
                Ok(n) => {
                    let text = String::from_utf8_lossy(&answers[..n]);
                    if let Some(last) = text.lines().last() {
                        self.up = last == "up=1";
                        self.waits = None;
                        if self.answered.is_none() {
                            (self.answered, self.good) = (Some(now), now);
                        }
                        if self.up {
                            self.good = now;
                        }
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        // also before we heard that it is on the card: it may be there already
        let silent = self.answered.is_some() && self.waits.is_some_and(|since| now - since >= OLD_MS);
        let hangs = silent || (!self.up && now - self.good >= HANGS_MS);
        if hangs {
            return Err("no answer or no card".into());
        }
        if text != self.said || now - self.at >= BEAT_MS {
            // whole or not at all: it is shorter than what a pipe takes in one piece
            match self.child.stdin.as_ref().map(|mut to| to.write(text.as_bytes())) {
                Some(Ok(_)) => {
                    (self.said, self.at) = (text.into(), now);
                    self.waits = self.waits.or(Some(now));
                }
                Some(Err(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                Some(Err(e)) => return Err(e.to_string()),
                None => return Err("no pipe".into()),
            }
        }
        Ok(self.up)
    }
}

impl Drop for Hud {
    fn drop(&mut self) {
        let all = self.running.take().map(|r| (r.child, 0)).into_iter().chain(self.leaving.drain(..));
        for (mut child, _) in all {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::thread::sleep;
    use std::time::Duration;

    struct Place(PathBuf);

    impl Place {
        fn new(name: &str, script: &str) -> (Self, Hud) {
            let folder = std::env::temp_dir().join(format!("home-hud-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(folder.join("home")).unwrap();
            let program = folder.join("home_hud");
            // another thread's child may have it open for a moment: written by a program that has ended
            let made = Command::new("sh").args(["-c", r#"printf %s "$1" >"$0""#]).arg(&program).arg(format!("#!/bin/sh\n{script}\n")).status();
            assert!(made.unwrap().success());
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            let hud = Hud::new(program, folder.join("fonts"), folder.clone());
            (Self(folder), hud)
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const GOOD: &str = r#"while read -r l; do echo "$l" >>"$2/heard"; [ "$l" = end ] && echo up=1; done; echo gone >>"$2/heard""#;

    /// Waits for a sign, and not for a time: on a busy computer a shell needs long to start. Half a minute only ends a test that fails
    fn until(mut is: impl FnMut() -> bool) -> bool {
        (0..3000).any(|_| {
            sleep(Duration::from_millis(10));
            is()
        })
    }

    fn heard(at: &Path) -> String {
        std::fs::read_to_string(at.join("heard")).unwrap_or_default()
    }

    #[test]
    fn it_is_told_what_is_new_and_ends_with_the_receiver() {
        let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (place, mut hud) = Place::new("good", GOOD);
        assert!(hud.is_fit(1000) && !hud.show("a=1\nend\n", 1000));
        assert!(until(|| hud.show("a=1\nend\n", 1010)));
        assert!(hud.show("a=1\nend\n", 1100) && hud.show("a=2\nend\n", 1200) && hud.show("a=2\nend\n", 1200 + BEAT_MS));
        assert!(until(|| heard(&place.0) == "a=1\nend\na=2\nend\na=2\nend\n"), "{}", heard(&place.0));
        hud.forget(2000);
        assert!(until(|| heard(&place.0).ends_with("gone\n")));
        assert!(until(|| {
            hud.collect(2000);
            hud.leaving.is_empty()
        }));
    }

    #[test]
    fn it_falls_three_times_and_then_the_strip_stays() {
        let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (_place, mut hud) = Place::new("falls", "exit 1");
        for n in 0..i64::from(MOST) {
            let now = 1000 + n * REST_MS;
            assert!(hud.is_fit(now));
            assert!(until(|| {
                assert!(!hud.show("end\n", now));
                hud.running.is_none()
            }));
            assert!(!hud.is_fit(now + REST_MS - 1));
        }
        assert!(!hud.is_fit(i64::MAX), "not again for this receiver");
        hud.forget(90_000);
        assert!(hud.is_fit(90_000), "the next receiver");
    }

    #[test]
    fn one_that_hangs_is_ended_by_force() {
        let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for (name, script) in [("silent", r#"echo there >"$2/heard"; exec sleep 60"#), ("no-card", "while read -r l; do echo up=0; done")] {
            let (place, mut hud) = Place::new(name, script);
            assert!(!hud.show("end\n", 1000) && hud.running.is_some());
            // it is there: the one has written a word, the other has answered
            assert!(until(|| !hud.show("end\n", 1000) && if name == "silent" { heard(&place.0) == "there\n" } else { !hud.begins() }), "{name}");
            assert!(hud.begins() == (name == "silent") && hud.takes(1000) == (name == "no-card"));
            assert!(!hud.show("end\n", 1000 + HANGS_MS - 1) && hud.running.is_some());
            assert!(!hud.show("end\n", 1000 + HANGS_MS) && hud.running.is_none() && hud.falls == 1, "{name}");
        }
    }

    /// What it drew last stands there with old figures
    #[test]
    fn one_that_hangs_on_the_card_is_ended_sooner() {
        let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (_place, mut hud) = Place::new("hangs", "read -r l; echo up=1; exec sleep 60");
        assert!(until(|| hud.show("end\n", 1000)));
        let said = 1000 + BEAT_MS;
        assert!(hud.show("end\n", said) && hud.show("end\n", said + OLD_MS - 1));
        assert!(!hud.show("end\n", said + OLD_MS) && hud.running.is_none() && hud.falls == 1);
    }

    /// Home's own pause is not its fault
    #[test]
    fn home_stood_still_and_it_did_not() {
        let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // a line is in `heard` once its answer is on the way
        let (place, mut hud) = Place::new("pause", r#"while read -r l; do echo up=1; echo "$l" >>"$2/heard"; done"#);
        assert!(until(|| hud.show("end\n", 1000)));
        assert!(hud.show("end\n", 1000 + 2 * OLD_MS), "nothing was asked meanwhile");
        assert!(until(|| heard(&place.0) == "end\nend\n"));
        assert!(hud.show("end\n", 1000 + 5 * OLD_MS) && hud.falls == 0, "it had answered");
    }

    #[test]
    fn without_the_program() {
        let hud = Hud::new("/nowhere/home_hud".into(), "/".into(), "/".into());
        assert!(!hud.is_fit(1000));
    }
}
