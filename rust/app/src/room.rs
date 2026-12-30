//! The room behind Home: DJI's camera view is open, and Home lies over it, half-transparent.
//!
//! In that view DJI's screen, and with it a popup, is a small picture. So while the cameras are on a program of ours
//! (mods/home/over) shows Home's frames on a layer of their own. The rest is the same Home: same buttons, same pages.
//!
//! - `run/display/cameras.want`, locked by Home: core.display opens the view, again and again if need be (cameras.h), and closes
//!   it when the lock goes, if it was opened for us. `receiver` in it: a receiver starts, which closes the view itself
//! - `run/display/cameras`: it is open, no DJI aircraft is on, no other picture, and the User has not tapped Home away
//! - `run/display/over.lock`, held by that program while it shows Home over the room
//!
//! DJI's small picture is not to be seen while the view opens and closes: that program is there before the view and goes after it, and
//! shows Home's page as it is without the room meanwhile, all of it opaque
//!
//! The cameras' picture can be soft behind Home's buttons. The camera view's part does that (mods/realview_wide, soft.c), in DJI's video service:
//!
//! - `data/realview_wide/soft_room`: that part is to be ready for it. It comes in while the view is closed
//! - `run/display/cameras.wait`, locked by that part: it waits for the view to close, so the room goes for a moment
//! - `run/display/room`: how soft it is behind them now, said again and again. Without it the view is DJI's own. `over=1` in it: Home is
//!   on its own layer, and DJI's small picture, black in the corner, goes. So that part is needed without anything soft, too

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use home_pages::behind::{Blur, ROOM, ROOM_GROUND};
use home_pages::home::Place;
use home_pages::parts::CAMERA_VIEW;
use home_pages::services::Service;
use home_ui::{child, tg};

use crate::App;

/// Home may be open for a moment only
const RESTS_MS: i64 = 500;
/// DJI does not open it while nobody wears the goggles; else it takes 1.5 s
const OPENS_MS: i64 = 5000;
const AGAIN_MS: i64 = 10_000;
const PROGRAM_AGAIN_MS: i64 = 1000;
/// So often in a row it ended sooner than that
const TRIES: u32 = 3;
const HOLDS_MS: i64 = 3000;
/// Then it may be tried again
const BROKEN_MS: i64 = 60_000;
/// The kernel ended it, for want of memory: so long without it, longer each time. Then it stays away until it is switched on anew,
/// or Home starts anew: that is not kept
const KILLED_MS: [i64; 3] = [5000, 30_000, 120_000];
/// It was there that long: what was before does not count any more
const FORGOTTEN_MS: i64 = 20 * 60_000;
/// Home's icon says "on" without a picture for that long at most
const DARK_MS: i64 = 3000;
/// Its layer is given back within 20 ms
const ENDS_MS: i64 = 500;
/// The same when it waits for the view to close: at most 1.2 s
const ENDS_LATER_MS: i64 = 2000;
/// The view closes, that part comes in: 5 s. Restarting the cameras takes longer
const WAITS_MS: i64 = 40_000;
/// The other side lets a word count for 1500
const SAY_MS: i64 = 400;

/// What is new for the User
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum News {
    Nothing,
    /// Home is seen over the room from now on, or not any more
    Changed,
    /// The first time
    Refused,
    Broken,
}

/// Why the room is not there although it is on
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Why {
    #[default]
    Unknown,
    /// This receiver of ours has the radio
    Receiver(&'static str),
    Dji,
    /// The goggles' picture goes to somebody else
    Sent,
    NotWorn,
}

impl Why {
    /// After "Front camera:"
    pub(crate) fn short(&self) -> String {
        match self {
            Why::Unknown => String::new(),
            Why::Receiver(name) => format!("{name} is running"),
            Why::Dji => "DJI drone connected".into(),
            Why::Sent => "screen is shared".into(),
            Why::NotWorn => "goggles not worn".into(),
        }
    }

    fn long(&self) -> String {
        match self {
            Why::Unknown => String::new(),
            Why::Receiver(name) => format!("Stop {name} first (hold Back)"),
            Why::Dji => "Front camera off: DJI drone connected".into(),
            Why::Sent => "Front camera off: screen mirroring active".into(),
            Why::NotWorn => "Front camera starts when goggles are worn".into(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Room {
    pub(crate) why: Why,
    /// As the switch was in the last round
    on: Option<bool>,
    /// It was switched on, and is neither there nor was it said why
    owes: bool,
    want: Option<File>,
    since: i64,
    /// The view was there since then
    opened: bool,
    program: Option<Child>,
    started: i64,
    /// It was asked to end, and has to have ended by then
    ends: Option<i64>,
    tries: u32,
    next: i64,
    /// So often the kernel ended it
    killed: usize,
    told: bool,
    shown: bool,
    /// Not shown since then
    dark: Option<i64>,
    waits: bool,
    /// That part was told that it is needed, or that it is not
    prepared: Option<bool>,
    prepares_again: i64,
    /// The room is away for that part since then
    away: Option<i64>,
    /// How soft it was said to be, whether Home is over it, and when
    said: Option<(Option<Blur>, bool, i64)>,
}

/// `run/display/room`
fn word(root: &Path) -> PathBuf {
    root.join("run/display/room")
}

fn ask(root: &Path) -> io::Result<Option<File>> {
    let mut file = OpenOptions::new().write(true).create(true).truncate(true).open(root.join("run/display/cameras.want"))?;
    file.write_all(b"home\n")?;
    // core.display may be looking this moment: the next round
    Ok(tg::lock(&file).then_some(file))
}

impl Room {
    #[cfg(test)]
    pub(crate) fn is_shown_in_test(&mut self, on: bool) {
        self.shown = on;
    }

    pub(crate) fn is_shown(&self) -> bool {
        self.shown
    }

    /// Home has been without it for more than a moment
    pub(crate) fn waits(&self) -> bool {
        self.waits
    }

    /// What is to be said now that it was switched on and does not come: once
    fn says(&mut self, on: bool, why: Why) -> Option<String> {
        let was = self.on.replace(on);
        self.owes = on && !self.shown && (self.owes || was == Some(false));
        self.why = why;
        let say = self.owes && self.why != Why::Unknown;
        self.owes &= !say;
        say.then(|| self.why.long())
    }

    /// Every round. `wanted` since: Home is open, nothing stands against it, and the User has it on
    pub(crate) fn step(&mut self, root: &Path, program: &Path, wanted: Option<i64>, now: i64) -> News {
        let mut news = if self.look_at_program(now) { News::Broken } else { News::Nothing };
        match wanted {
            None => self.leave(false, now),
            Some(since) if now - since < RESTS_MS || self.killed > KILLED_MS.len() => {}
            Some(_) => news = self.go_on(root, program, now),
        }
        let shows = self.program.is_some() && self.ends.is_none() && tg::is_held(&format!("{}/display/over.lock", home_ui::contract::PATH_RUN));
        self.dark = (!shows).then(|| self.dark.unwrap_or(now));
        let waits = self.dark.is_some_and(|since| now - since >= DARK_MS);
        let is_new = (shows, waits) != (self.shown, self.waits);
        (self.shown, self.waits) = (shows, waits);
        if is_new && news == News::Nothing {
            news = News::Changed;
        }
        news
    }

    fn prepare(&mut self, root: &Path, soft: bool, now: i64) {
        if self.prepared == Some(soft) || now < self.prepares_again {
            return;
        }
        self.prepared = Some(soft);
        let folder = root.join("data").join(CAMERA_VIEW);
        let file = folder.join("soft_room");
        let done = match soft {
            true if file.exists() => Ok(()),
            true => fs::create_dir_all(&folder).and_then(|()| File::create(&file)).map(drop),
            false => fs::remove_file(&file).or_else(|why| if why.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(why) }),
        };
        if let Err(why) = done {
            (self.prepared, self.prepares_again) = (None, now + AGAIN_MS);
            tg::log('W', &format!("{}: {why}", file.display()));
        }
    }

    /// Whether the room stays away for that part. `asked`: it waits. It may wait for longer than the User wants to
    fn makes_way(&mut self, asked: bool, now: i64) -> bool {
        self.away = asked.then(|| self.away.unwrap_or(now));
        self.away.is_some_and(|since| now - since < WAITS_MS)
    }

    /// Every round: from when the view is asked for, so that it is soft from its first picture on
    /// `blur`: how soft behind them (home_over lays that there). The rest stays sharp, `level=0`: soft.c could soften it, too
    fn say_soft(&mut self, root: &Path, blur: Option<Blur>, now: i64) {
        let file = word(root);
        if self.want.is_none() || (blur.is_none() && !self.shown) {
            if self.said.take().is_some() {
                let _ = fs::remove_file(file);
            }
            return;
        }
        if self.said.is_some_and(|(was, over, at)| (was, over) == (blur, self.shown) && (0..SAY_MS).contains(&(now - at))) {
            return;
        }
        self.said = Some((blur, self.shown, now));
        let new = file.with_extension("new");
        let [buttons, px] = blur.map(Blur::room_lines).unwrap_or_default();
        let over = if self.shown { "over=1\n" } else { "" };
        if let Err(why) = fs::write(&new, format!("level=0\n{buttons}at={now}\n{over}{px}")).and_then(|()| fs::rename(&new, &file)) {
            tg::log('W', &format!("{}: {why}", file.display()));
        }
    }

    fn go_on(&mut self, root: &Path, program: &Path, now: i64) -> News {
        if self.want.is_none() {
            if now >= self.next {
                match ask(root) {
                    Ok(file) => (self.want, self.since, self.opened, self.tries) = (file, now, false, 0),
                    Err(why) => {
                        tg::log('W', &format!("cameras.want: {why}"));
                        self.next = now + AGAIN_MS;
                    }
                }
            }
            return News::Nothing;
        }
        self.opened |= root.join("run/display/cameras").exists();
        // before the view, too: it waits for that, also while the User looks at the room without Home
        if self.program.is_none() && now >= self.next {
            if self.tries >= TRIES {
                // else the User would look at DJI's view with a small Home in it
                let first = !std::mem::replace(&mut self.told, true);
                self.want = None;
                self.next = now + BROKEN_MS;
                return if first { News::Broken } else { News::Nothing };
            }
            self.tries += 1;
            self.next = now + PROGRAM_AGAIN_MS;
            match child::start_with_us(child::give_picture(Command::new(program).stderr(Stdio::piped()))) {
                Ok(started) => (self.program, self.started) = (Some(started), now),
                Err(why) => tg::log('E', &format!("{}: {why}", program.display())),
            }
        }
        if !self.opened && now - self.since >= OPENS_MS && !std::mem::replace(&mut self.told, true) {
            return News::Refused;
        }
        News::Nothing
    }

    /// Whether it stays away from now on
    fn look_at_program(&mut self, now: i64) -> bool {
        let Some(program) = &mut self.program else { return false };
        if now - self.started >= HOLDS_MS {
            self.tries = 0;
        }
        match program.try_wait() {
            Ok(None) => {
                if self.ends.is_some_and(|by| now >= by) {
                    // the kernel takes the layer back
                    let _ = program.kill();
                }
            }
            ended => {
                // nobody of ours does that unasked
                let killed = self.ends.is_none() && ended.is_ok_and(|e| e.is_some_and(child::was_killed));
                // a few lines, and it has ended: nothing to wait for
                let mut said = String::new();
                if let Some(Err(why)) = program.stderr.take().map(|mut e| e.read_to_string(&mut said)) {
                    tg::log('W', &format!("over: {why}"));
                }
                said.lines().for_each(|line| tg::log('I', line));
                (self.program, self.ends) = (None, None);
                return killed && self.was_killed(now);
            }
        }
        false
    }

    /// The view closes meanwhile: else the User would look at DJI's with a small Home in it
    fn was_killed(&mut self, now: i64) -> bool {
        self.killed = if now - self.started >= FORGOTTEN_MS { 1 } else { self.killed + 1 };
        self.want = None;
        let wait = KILLED_MS.get(self.killed - 1);
        self.next = now + wait.unwrap_or(&0);
        let then = wait.map_or("off until the setting or Home is started anew".into(), |ms| format!("again in {} s", ms / 1000));
        tg::log('W', &format!("front camera: home_over was ended by the kernel, {} in a row; {then}", self.killed));
        wait.is_none()
    }

    /// It is switched off
    fn forget_killed(&mut self, now: i64) {
        if std::mem::take(&mut self.killed) > 0 {
            self.next = now;
        }
    }

    /// The program lets the view close once Home's page is opaque, and goes after it. A receiver closes the view itself, so then it goes
    /// at once
    pub(crate) fn leave(&mut self, for_receiver: bool, now: i64) {
        if let Some(program) = &self.program {
            if for_receiver {
                // it needs the layers
                child::end(program);
                self.ends = Some(self.ends.map_or(now + ENDS_MS, |by| by.min(now + ENDS_MS)));
            } else if self.ends.is_none() {
                child::end_later(program);
                self.ends = Some(now + ENDS_LATER_MS);
            }
        }
        if let Some(mut want) = self.want.take() {
            if for_receiver {
                if let Err(why) = want.write_all(b"receiver\n") {
                    tg::log('W', &format!("cameras.want: {why}"));
                }
            }
            self.next = now;
        }
        self.told = false;
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        self.leave(false, 0);
        if let Some(program) = &mut self.program {
            child::end(program);
            // asked to end: at most its one round
            let _ = program.wait();
        }
    }
}

impl App {
    fn own_program(&self) -> PathBuf {
        self.places.player.with_file_name("home_over")
    }

    /// These lie on a picture or show one
    pub(crate) fn page_is_opaque(&self) -> bool {
        matches!(
            self.place,
            Place::Live
                | Place::Bar
                | Place::Hold
                | Place::Starting
                | Place::Failed
                | Place::Ground
                | Place::Stop
                | Place::DjiAsk
                | Place::VtxAsk
                | Place::Play
                | Place::PlayAsk
        )
    }

    /// Whether the front camera is seen through this page now, and the ground over it
    pub(crate) fn room_ground(&self) -> Option<u32> {
        // the background is chosen by how it looks
        let through = self.place != Place::Background && self.room.is_shown() && !self.page_is_opaque() && !matches!(self.place, Place::Clips | Place::Name);
        through.then_some(ROOM_GROUND)
    }

    fn room_why(&self, has_radio: bool, is_sent: bool) -> Why {
        if has_radio {
            return Why::Receiver(self.tuned().source.about().name);
        }
        let unworn = || self.places.root.join("run/display/cameras.why").exists();
        match () {
            () if self.receive.dji.linked == Some(true) => Why::Dji,
            () if is_sent => Why::Sent,
            () if unworn() => Why::NotWorn,
            () => Why::Unknown,
        }
    }

    /// Every round
    pub(crate) fn room_step(&mut self) {
        let has_radio = self.has_radio();
        if has_radio {
            self.room.leave(true, self.now);
        }
        let on = self.own_setting(ROOM) == "on";
        if !on {
            self.room.forget_killed(self.now);
        }
        let blur = self.blur();
        // it clears DJI's small picture, too. Once the room was on, also while it is off: that part needs seconds to come in, and the
        // room would come back that much later. Not before: the blur is on from the start
        let ready = on || (blur.is_some() && self.room.prepared == Some(true));
        self.room.prepare(&self.places.root, ready, self.now);
        let asked = on && tg::is_held(&format!("{}/display/cameras.wait", home_ui::contract::PATH_RUN));
        let may = !self.room.makes_way(asked, self.now)
            && !has_radio
            && self.places.hides
            && self.screen.is_some()
            && self.frame.is_none()
            && !self.cover.is
            && !self.page_is_opaque()
            && self.receive.dji.linked != Some(true)
            && on;
        // the room is nobody else's business, and with it they would see nothing at all
        let is_sent = self.core.now.list.iter().any(Service::sends_picture);
        if may && is_sent && self.room_since.is_some() {
            self.say("Front camera off: screen mirroring active");
        }
        let may = may && !is_sent;
        if self.screen.is_some() && !self.page_is_opaque() {
            let why = if on { self.room_why(has_radio, is_sent) } else { Why::Unknown };
            self.dirty |= self.room.waits() && why != self.room.why;
            if let Some(say) = self.room.says(on, why) {
                self.say(say);
            }
        }
        self.room_since = may.then(|| self.room_since.unwrap_or(self.now));
        let program = self.own_program();
        let news = self.room.step(&self.places.root, &program, self.room_since, self.now);
        self.room.say_soft(&self.places.root, blur.filter(|_| on), self.now);
        match news {
            News::Nothing => {}
            News::Changed => self.dirty = true,
            News::Refused => {
                // why was said when it was switched on
                if self.room.why == Why::Unknown {
                    self.say("Front camera error. Retrying");
                }
            }
            News::Broken => self.say("Front camera error. See Logs"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::PoisonError;

    use super::*;
    use crate::run::tests::STARTS;

    fn is_wanted(root: &Path) -> bool {
        let file = File::open(root.join("run/display/cameras.want")).unwrap();
        !tg::lock(&file)
    }

    #[test]
    fn the_view_is_asked_for_and_given_back() {
        let _alone = STARTS.lock().unwrap_or_else(PoisonError::into_inner);
        let root = std::env::temp_dir().join(format!("home-room-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("run/display")).unwrap();
        let program = root.join("home_over");
        fs::write(&program, "#!/bin/sh\nexec sleep 60\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let cameras = root.join("run/display/cameras");
        let mut room = Room::default();

        // open for a moment only
        assert_eq!(room.step(&root, &program, Some(0), RESTS_MS - 1), News::Nothing);
        assert!(room.want.is_none());
        // nobody wears the goggles: said once, and it stays asked for
        room.step(&root, &program, Some(0), 1000);
        assert!(is_wanted(&root) && !room.waits());
        assert_eq!(room.step(&root, &program, Some(0), 1000 + OPENS_MS), News::Refused);
        assert_eq!(room.step(&root, &program, Some(0), 1000 + 3 * OPENS_MS), News::Nothing);
        assert!(is_wanted(&root) && room.waits());
        room.step(&root, &program, None, 30_000);

        // it opens: the program starts, and ends when Home closes
        room.step(&root, &program, Some(30_000), 31_000);
        fs::write(&cameras, "open\n").unwrap();
        room.step(&root, &program, Some(30_000), 31_100);
        assert!(room.program.is_some() && !room.is_shown());
        room.leave(true, 31_200);
        assert!(!is_wanted(&root));
        assert_eq!(fs::read_to_string(root.join("run/display/cameras.want")).unwrap(), "home\nreceiver\n");
        room.program.as_mut().unwrap().wait().unwrap();
        room.step(&root, &program, None, 31_300);
        assert!(room.program.is_none() && room.ends.is_none());

        // it is there before the view: it covers DJI's small picture
        fs::remove_file(&cameras).unwrap();
        room.step(&root, &program, Some(31_300), 32_000);
        assert!(is_wanted(&root) && room.program.is_none());
        room.step(&root, &program, Some(31_300), 32_100);
        assert!(room.program.is_some() && !room.opened);

        // it has ended, as when the view goes: still asked for, and a new one waits
        let first = room.program.take();
        first.into_iter().for_each(|mut p| p.kill().and_then(|()| p.wait()).map(drop).unwrap());
        room.step(&root, &program, Some(31_300), 33_000);
        assert!(is_wanted(&root) && room.program.is_none());
        fs::write(&cameras, "open\n").unwrap();
        room.step(&root, &program, Some(31_300), 33_100);
        assert!(room.program.is_some() && room.opened);

        // tapped away and back many times: each time it was there for a while
        for n in 1..10 {
            let now = 33_100 + n * 10_000;
            room.step(&root, &program, Some(31_300), now - 1000);
            let mut one = room.program.take().unwrap();
            one.kill().and_then(|()| one.wait()).unwrap();
            assert_eq!(room.step(&root, &program, Some(31_300), now), News::Nothing);
            assert!(room.program.is_some());
        }

        // one that waits for the view to close has its time; a receiver does not wait for that
        room.leave(false, 190_000);
        assert_eq!(room.ends, Some(190_000 + ENDS_LATER_MS));
        room.leave(true, 190_100);
        assert_eq!(room.ends, Some(190_100 + ENDS_MS));

        // one that does not come up is not started for ever, and DJI's view goes meanwhile
        room.leave(false, 191_000);
        room.program.as_mut().unwrap().wait().unwrap();
        let mut broken = 0;
        for now in (192_000..220_000).step_by(100) {
            broken += i32::from(room.step(&root, Path::new("/nowhere"), Some(191_000), now) == News::Broken);
        }
        assert_eq!(broken, 1);
        assert!(!is_wanted(&root));
        room.step(&root, &program, Some(191_000), 220_000 + BROKEN_MS);
        assert!(is_wanted(&root));
        drop(room);
        assert!(!is_wanted(&root));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn one_that_the_kernel_ends_comes_back_later_each_time_and_then_not_at_all() {
        let _alone = STARTS.lock().unwrap_or_else(PoisonError::into_inner);
        let root = std::env::temp_dir().join(format!("home-killed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("run/display")).unwrap();
        let program = root.join("home_over");
        fs::write(&program, "#!/bin/sh\nexec sleep 60\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let mut room = Room::default();
        let mut now = 1000;
        // asked for, started, killed, and noticed
        let round = |room: &mut Room, now: i64| {
            room.step(&root, &program, Some(0), now);
            room.step(&root, &program, Some(0), now + 100);
            assert!(room.program.is_some() && is_wanted(&root));
            child::kill(i32::try_from(room.program.as_ref().unwrap().id()).unwrap()).unwrap();
            let mut news = News::Nothing;
            while room.program.is_some() {
                news = room.step(&root, &program, Some(0), now + 4000);
            }
            assert!(!is_wanted(&root));
            news
        };
        for wait in KILLED_MS {
            assert_ne!(round(&mut room, now), News::Broken);
            now += 4000 + wait;
            room.step(&root, &program, Some(0), now - 1);
            assert!(room.want.is_none());
        }
        assert_eq!(round(&mut room, now), News::Broken);
        // Home closes and opens: it stays away, and that is not said again
        room.step(&root, &program, None, now + 5000);
        assert_ne!(room.step(&root, &program, Some(0), now + 100_000_000), News::Broken);
        assert!(room.want.is_none());
        // off and on
        room.forget_killed(now);
        assert_ne!(round(&mut room, now), News::Broken);
        // the last one was long ago
        room.killed = KILLED_MS.len();
        room.started = 0;
        assert!(!room.was_killed(FORGOTTEN_MS));
        assert_eq!(room.killed, 1);
        drop(room);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn it_is_said_once_why_the_room_does_not_come() {
        let mut room = Room::default();
        let running = || Why::Receiver("HDZero");
        // on since long ago: nobody asked
        assert_eq!(room.says(true, running()), None);
        assert_eq!((room.says(false, Why::Unknown), &*room.why.short()), (None, ""));
        assert_eq!(room.says(true, running()).as_deref(), Some("Stop HDZero first (hold Back)"));
        assert_eq!((room.says(true, running()), &*room.why.short()), (None, "HDZero is running"));
        // known a moment later only
        room.says(false, Why::Unknown);
        assert_eq!((room.says(true, Why::Unknown), room.says(true, Why::NotWorn).is_some(), room.says(true, Why::NotWorn)), (None, true, None));
        // it came, and the goggles are taken off later
        room.says(false, Why::Unknown);
        room.says(true, Why::Unknown);
        room.shown = true;
        room.says(true, Why::Unknown);
        room.shown = false;
        assert_eq!(room.says(true, Why::NotWorn), None);
    }

    #[test]
    fn it_is_said_how_soft() {
        let root = std::env::temp_dir().join(format!("home-soft-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("run/display")).unwrap();
        let mut room = Room::default();

        // the camera view's part is told once, and only what is new
        let needed = root.join("data/realview_wide/soft_room");
        room.prepare(&root, false, 0);
        // a file in the way of the folder: tried again later
        fs::write(root.join("data"), "").unwrap();
        room.prepare(&root, true, 1);
        fs::remove_file(root.join("data")).unwrap();
        room.prepare(&root, true, AGAIN_MS);
        assert!(!needed.exists());
        room.prepare(&root, true, 1 + AGAIN_MS);
        assert!(needed.exists());
        fs::remove_file(&needed).unwrap();
        room.prepare(&root, true, 90_000);
        assert!(!needed.exists());
        Room::default().prepare(&root, true, 90_000);
        room.prepare(&root, false, 90_000);
        assert!(!needed.exists());

        // it makes way, but not for ever
        assert!(!room.makes_way(false, 0) && room.makes_way(true, 1000) && room.makes_way(true, 1000 + WAITS_MS - 1));
        assert!(!room.makes_way(true, 1000 + WAITS_MS) && !room.makes_way(false, 90_000) && room.makes_way(true, 90_001));

        // said from when the view is asked for, again and again. The whole of it stays sharp: level=0
        let (light, strong) = (Blur::from_setting("20"), Blur::from_setting("100"));
        let read = || fs::read_to_string(word(&root)).ok();
        room.say_soft(&root, light, 100);
        assert_eq!(read(), None);
        room.want = ask(&root).unwrap();
        room.say_soft(&root, light, 100);
        room.say_soft(&root, light, 100 + SAY_MS - 1);
        assert_eq!(read().as_deref(), Some("level=0\nbuttons=1\nat=100\npx=10\n"));
        room.say_soft(&root, strong, 101);
        assert_eq!(read().as_deref(), Some("level=0\nbuttons=3\nat=101\npx=60\n"));
        room.say_soft(&root, strong, 101 + SAY_MS);
        assert_eq!(read().as_deref(), Some("level=0\nbuttons=3\nat=501\npx=60\n"));
        // over the room: DJI's small picture is to go, also without anything soft, and it is back at once
        room.shown = true;
        room.say_soft(&root, strong, 503);
        assert_eq!(read().as_deref(), Some("level=0\nbuttons=3\nat=503\nover=1\npx=60\n"));
        room.say_soft(&root, None, 504);
        assert_eq!(read().as_deref(), Some("level=0\nat=504\nover=1\n"));
        room.shown = false;
        room.say_soft(&root, None, 505);
        assert_eq!(read(), None);
        room.say_soft(&root, strong, 506);
        assert!(read().is_some());
        room.leave(false, 600);
        room.say_soft(&root, strong, 600);
        assert_eq!(read(), None);
        fs::remove_dir_all(&root).unwrap();
    }
}
