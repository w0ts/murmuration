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
//! The cameras' picture can be blurred behind Home's buttons. The camera view's part gives a small one for that (mods/realview_wide, soft.c), in
//! DJI's video service, and the program of the layer blurs it (mods/home/over/behind.h):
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
use home_pages::home::{Ground, Place};
use home_pages::lease;
use home_pages::link::{LOST_ARMED, NO_ANSWER};
use home_pages::notes;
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
/// Its layer is given back once the view has closed, or after 1.2 s
const ENDS_LATER_MS: i64 = 2000;
/// The same when a receiver starts: at most 4.5 s, as the view may have to be closed twice
const ENDS_RECEIVER_MS: i64 = 5000;
/// The view closes, that part comes in: 5 s. Restarting the cameras takes longer
const WAITS_MS: i64 = 40_000;
/// While it is on its way the page has a plain ground, for so long at most, and then the usual background. After a picture it takes 3.5 s:
/// core.display opens the view again only when the layers are back (CAM_BACK_MS in cameras.h)
const COMES_MS: i64 = 6000;
/// The same while somebody else has the screen: a program that has just ended gives it back within that
const TAKEN_MS: i64 = 1000;
/// It starts for so long at most, also when that part has to come in first. Then it waits for something that nobody knows here
const STARTS_MS: i64 = 12_000;
const WAITING: &str = "waiting";
const RETRYING: &str = "error, retrying";
const SEE_LOGS: &str = "error, see Logs";
/// So long after it was let go the view may still be there (cameras.h)
const CLOSES_MS: i64 = 6000;
const OFF_SENT: &str = "Camera off while shared";
/// The view had the screen alone, and Home comes back over it: until its own layer is there
const RETURNS_MS: i64 = 2500;
/// The other side lets a word count for 1500
const SAY_MS: i64 = 400;

/// On the page of a drone's photo
pub(crate) const STARTS: &str = "Front camera starting";

/// The camera view has the screen, and Home is not to be seen in it as DJI's small picture
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Alone {
    #[default]
    No,
    /// It opens, or a receiver has it: the buttons are not for Home
    Opens,
    /// The User opened it over Home. The next button brings Home back
    Is,
}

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
    /// It was armed when it was lost, and the user has not answered for it
    LostArmed,
    /// One was linked, and DJI's user interface tells nothing any more
    NoAnswer,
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
            Why::LostArmed => format!("{LOST_ARMED}. OK: answer"),
            Why::NoAnswer => format!("{NO_ANSWER}. OK: answer"),
            Why::Sent => "screen is shared".into(),
            Why::NotWorn => "goggles not worn".into(),
        }
    }

    /// On the page of a drone's photo. A receiver has ended that page
    pub(crate) fn photo(&self) -> &'static str {
        match self {
            Why::Unknown | Why::Receiver(_) => "",
            Why::Dji => "DJI drone connected",
            Why::LostArmed => LOST_ARMED,
            Why::NoAnswer => NO_ANSWER,
            Why::Sent => "Screen shared",
            Why::NotWorn => "Goggles not worn",
        }
    }

    fn long(&self) -> String {
        match self {
            // the question is there and says it
            Why::Unknown | Why::LostArmed | Why::NoAnswer => String::new(),
            Why::Receiver(name) => format!("Stop {name} first (hold Back)"),
            Why::Dji => "Front camera off: DJI drone connected".into(),
            Why::Sent => OFF_SENT.into(),
            Why::NotWorn => "Front camera starts when goggles are worn".into(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Room {
    pub(crate) why: Why,
    /// As the switch was in the last round
    on: Option<bool>,
    /// Also while somebody watches: they see the cameras (`tg_panel::camera_share`)
    stays: bool,
    /// It was switched on while the goggles' picture is sent: the wearer has the last word, until it is switched off
    insists: bool,
    /// It was switched on, and is neither there nor was it said why
    owes: bool,
    want: Option<File>,
    /// Let go at that time, for no receiver
    gave_back: Option<(File, i64)>,
    since: i64,
    /// The view was there since then
    opened: bool,
    program: Option<Child>,
    /// The beginning of a line of its output
    line: Vec<u8>,
    started: i64,
    /// It was asked to end, and has to have ended by then
    ends: Option<i64>,
    /// For a receiver
    for_receiver: bool,
    tries: u32,
    next: i64,
    /// So often the kernel ended it
    killed: usize,
    told: bool,
    shown: bool,
    /// Not shown since then
    dark: Option<i64>,
    waits: bool,
    /// It has been on its way since then
    comes: Option<i64>,
    /// It starts since then, as its icon shows it
    begun: Option<i64>,
    pub(crate) starts: bool,
    /// Why it does not go on, after "Front camera:"
    fault: &'static str,
    /// The same, for what core.display waits for
    held: &'static str,
    /// The page has a plain ground for it
    covers: bool,
    /// That part was told that it is needed, or that it is not
    prepared: Option<bool>,
    prepares_again: i64,
    /// The room is away for that part since then
    away: Option<i64>,
    alone: Alone,
    /// It was, over Home, at that time
    was_alone: Option<i64>,
    /// It is on its way over the view again, and not seen until then
    returns: bool,
    /// How soft it was said to be, whether DJI's small picture is to go, and when
    said: Option<(Option<Blur>, bool, i64)>,
}

/// `run/display/room`
fn word(root: &Path) -> PathBuf {
    root.join("run/display/room")
}

/// Why core.display does not open it, or not for Home: `cam_why_not` in cameras.h. Empty: nothing stands against it
fn core_says(root: &Path) -> String {
    notes::beginning(&root.join("run/display/cameras.why"), 15).map(|s| s.trim().to_owned()).unwrap_or_default()
}

fn is_unworn(root: &Path) -> bool {
    core_says(root) == "not worn"
}

/// What only core.display knows that it waits for, after "Front camera:"
fn held(root: &Path) -> &'static str {
    match &*core_says(root) {
        // the goggles say it otherwise
        "" | "not worn" => "",
        "aircraft" => NO_ANSWER,
        "screen" => "screen in use",
        _ => WAITING,
    }
}

/// What core.display says of a view that the User opened with a double tap over Home, or alone behind it (cameras.h)
fn opened_by_tap(root: &Path) -> Alone {
    if core_says(root) == "aside" {
        return Alone::Is;
    }
    match notes::beginning(&root.join("run/display/cameras.full"), 15).as_deref().map(str::trim) {
        Some("open") => Alone::Is,
        Some("opens") => Alone::Opens,
        _ => Alone::No,
    }
}

/// This receiver has given the screen to the camera view, or is about to (camera_view.h of each)
fn lent_by(root: &Path, engine: &str) -> bool {
    notes::beginning(&root.join("run").join(engine).join("camera_view"), 15).and_then(|n| n.trim().parse::<i32>().ok()).is_some_and(|n| n > 0)
}

fn ask(root: &Path) -> io::Result<Option<File>> {
    let mut file = OpenOptions::new().write(true).create(true).truncate(true).open(root.join("run/display/cameras.want"))?;
    file.write_all(b"home\n")?;
    // core.display may be looking this moment: the next round
    Ok(tg::lock(&file).then_some(file))
}

/// What it has said since the last round goes into the log. `line`: the beginning of one that is not whole yet
fn hear(program: &mut Child, line: &mut Vec<u8>) {
    let Some(from) = &mut program.stderr else { return };
    let mut some = [0; 4096];
    // as much as a pipe holds: the rest in the next round
    for _ in 0..16 {
        match from.read(&mut some) {
            Ok(0) => break,
            Ok(n) => line.extend_from_slice(&some[..n]),
            Err(why) if why.kind() == io::ErrorKind::Interrupted => {}
            Err(why) if why.kind() == io::ErrorKind::WouldBlock => break,
            Err(why) => {
                tg::log('W', &format!("over: {why}"));
                break;
            }
        }
    }
    let whole = line.iter().rposition(|b| *b == b'\n').map_or(0, |at| at + 1);
    let rest = line.split_off(whole);
    String::from_utf8_lossy(&std::mem::replace(line, rest)).lines().for_each(|said| tg::log('I', said));
}

impl Room {
    /// For who watches, as with `camera_share=0`
    #[cfg(test)]
    pub(crate) fn closes_in_test(&mut self) {
        self.stays = false;
    }

    /// `data`: where Home keeps its files
    pub(crate) fn new(data: &Path) -> Self {
        let mut room = Room::default();
        room.stays = tg_panel::camera_share::is_on(data);
        room
    }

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

    /// It is open or opens, or has not closed yet
    pub(crate) fn has_screen(&self, root: &Path) -> bool {
        self.want.is_some() || self.program.is_some() || root.join("run/display/cameras").exists()
    }

    /// `is_sent`: somebody else gets the goggles' picture, or nearly
    fn hears_switch(&mut self, on: bool, is_sent: bool) {
        self.insists = on && (self.insists || (is_sent && self.on == Some(false)));
    }

    /// Whether it is about to be seen. `may`: this page shows it, and nothing stands against it. `longest`: so long it is waited for
    fn is_coming(&mut self, may: bool, longest: i64, now: i64) -> bool {
        // broken, or ended by the kernel: not soon
        let rests = self.want.is_none() && (self.next - now >= COMES_MS || self.killed > KILLED_MS.len());
        self.comes = (may && !self.shown && !rests).then(|| self.comes.unwrap_or(now));
        self.covers = self.comes.is_some_and(|since| now - since < longest);
        self.covers
    }

    /// Whether it is on its way. `may`: nothing stands against it, else it only waits
    fn starts(&mut self, may: bool, now: i64) -> bool {
        // broken, or ended by the kernel: not soon
        let rests = (self.want.is_none() && now < self.next) || self.killed > KILLED_MS.len();
        if !may || self.shown {
            self.fault = "";
        }
        if !may || self.shown || rests {
            self.begun = None;
            return false;
        }
        if self.begun.is_none() {
            (self.begun, self.fault) = (Some(now), "");
        }
        if self.fault.is_empty() && self.begun.is_some_and(|since| now - since >= STARTS_MS) {
            self.fault = WAITING;
        }
        self.fault.is_empty()
    }

    /// Why it is not there, after "Front camera:". Empty: nobody knows
    pub(crate) fn says_why(&self) -> String {
        match self.why {
            Why::Unknown if self.held.is_empty() => self.fault.into(),
            Why::Unknown => self.held.into(),
            _ => self.why.short(),
        }
    }

    /// What is to be said now that it was switched on and does not come: once
    fn says(&mut self, on: bool, why: Why) -> Option<String> {
        let was = self.on.replace(on);
        self.owes = on && !self.shown && (self.owes || was == Some(false));
        self.why = why;
        let say = self.owes && !matches!(self.why, Why::Unknown | Why::LostArmed | Why::NoAnswer);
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
        self.is_away(now)
    }

    fn is_away(&self, now: i64) -> bool {
        self.away.is_some_and(|since| now - since < WAITS_MS)
    }

    /// Every round: from when the view is asked for, so that it is soft from its first picture on
    /// `blur`: how soft behind them (home_over lays that there). The rest stays sharp, `level=0`: soft.c could soften it, too
    fn say_soft(&mut self, root: &Path, blur: Option<Blur>, now: i64) {
        let file = word(root);
        let over = self.shown || self.alone != Alone::No || self.returns;
        if !over && (self.want.is_none() || blur.is_none()) {
            if self.said.take().is_some() {
                let _ = fs::remove_file(file);
            }
            return;
        }
        if self.said.is_some_and(|(was, small, at)| (was, small) == (blur, over) && (0..SAY_MS).contains(&(now - at))) {
            return;
        }
        self.said = Some((blur, over, now));
        let new = file.with_extension("new");
        let [buttons, px] = blur.map(Blur::room_lines).unwrap_or_default();
        let over = if over { "over=1\n" } else { "" };
        if let Err(why) = fs::write(&new, format!("level=0\n{buttons}at={now}\n{over}{px}")).and_then(|()| fs::rename(&new, &file)) {
            tg::log('W', &format!("{}: {why}", file.display()));
        }
    }

    /// Every round. DJI's small picture goes for as long as the view has the screen alone, and until Home is over it again
    fn is_alone(&mut self, alone: Alone, over_home: bool, now: i64) {
        self.alone = alone;
        self.was_alone = match alone {
            Alone::Is if over_home => Some(now),
            // without the room behind it Home is seen only where DJI's screen is
            _ if self.want.is_none() => None,
            _ => self.was_alone.filter(|at| !self.shown && now - at < RETURNS_MS),
        };
        self.returns = alone == Alone::No && self.was_alone.is_some();
    }

    /// Whether this button only brings Home back, or came while it was on its way
    pub(crate) fn takes_button(&mut self, root: &Path) -> bool {
        if self.alone != Alone::Is {
            return self.returns;
        }
        let file = root.join("run/display/cameras.back");
        if let Err(why) = fs::write(&file, "home\n") {
            tg::log('W', &format!("{}: {why}", file.display()));
            return false;
        }
        true
    }

    fn go_on(&mut self, root: &Path, program: &Path, now: i64) -> News {
        if self.want.is_none() {
            if now >= self.next {
                match ask(root) {
                    Ok(file) => (self.want, self.gave_back, self.since, self.opened, self.tries) = (file, None, now, false, 0),
                    Err(why) => {
                        tg::log('W', &format!("cameras.want: {why}"));
                        self.next = now + AGAIN_MS;
                    }
                }
            }
            return News::Nothing;
        }
        self.opened |= root.join("run/display/cameras").exists();
        if !core_says(root).is_empty() {
            // DJI is not even asked: its time begins later
            self.since = now;
        }
        // before the view, too: it waits for that, also while the User looks at the room without Home
        // Not while nobody wears the goggles: that may be hours
        if self.program.is_none() && now >= self.next && !is_unworn(root) {
            if self.tries >= TRIES {
                // else the User would look at DJI's view with a small Home in it
                let first = !std::mem::replace(&mut self.told, true);
                self.want = None;
                self.next = now + BROKEN_MS;
                self.fault = SEE_LOGS;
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
                hear(program, &mut self.line);
                if self.ends.is_some_and(|by| now >= by) {
                    // the kernel takes the layer back
                    let _ = program.kill();
                }
            }
            ended => {
                // nobody of ours does that unasked
                let killed = self.ends.is_none() && ended.is_ok_and(|e| e.is_some_and(child::was_killed));
                hear(program, &mut self.line);
                if !self.line.is_empty() {
                    tg::log('I', &String::from_utf8_lossy(&std::mem::take(&mut self.line)));
                }
                (self.program, self.ends, self.for_receiver) = (None, None, false);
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
        if wait.is_none() {
            self.fault = SEE_LOGS;
        }
        tg::log('W', &format!("front camera: home_over was ended by the kernel, {} in a row; {then}", self.killed));
        wait.is_none()
    }

    /// It is switched off
    fn forget_killed(&mut self, now: i64) {
        if std::mem::take(&mut self.killed) > 0 {
            self.next = now;
        }
    }

    /// The program goes at once, whatever it waits for
    fn uncover(&self) {
        if let Some(program) = &self.program {
            child::end(program);
        }
    }

    /// The program lets the view close once Home's page is opaque, and goes after it: else DJI's small picture is seen, with a small Home
    /// in it. That holds for a receiver, too, which closes the view itself a moment later (2026-12-31: 0.9 s of it with Raven, 0.2 with Analog)
    pub(crate) fn leave(&mut self, for_receiver: bool, now: i64) {
        if let Some(program) = &self.program {
            if for_receiver {
                // in every round of the receiver, and asked once
                if !std::mem::replace(&mut self.for_receiver, true) {
                    child::end_after_receiver(program);
                    self.ends = Some(now + ENDS_RECEIVER_MS);
                }
            } else if self.ends.is_none() {
                child::end_later(program);
                self.ends = Some(now + ENDS_LATER_MS);
            }
        }
        let had = self.want.take();
        if had.is_some() {
            self.next = now;
        }
        if for_receiver {
            // also while the view still closes for somebody else: a second call would open it again
            let closes = self.gave_back.take().filter(|(_, at)| now - at < CLOSES_MS).map(|(file, _)| file);
            if let Some(Err(why)) = had.or(closes).map(|mut want| want.write_all(b"receiver\n")) {
                tg::log('W', &format!("cameras.want: {why}"));
            }
        } else if let Some(want) = had {
            // the lock goes with the last of its files
            match want.unlock() {
                Ok(()) => self.gave_back = Some((want, now)),
                Err(why) => tg::log('W', &format!("cameras.want: {why}")),
            }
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

    /// Whether this page is one that the front camera is seen through
    fn page_shows_room(&self) -> bool {
        // the background is chosen by how it looks
        !self.page_is_opaque() && !matches!(self.place, Place::Background | Place::Clips | Place::Name)
    }

    /// Whether the front camera is seen through this page now, and the ground over it
    pub(crate) fn room_ground(&self) -> Option<u32> {
        (self.room.is_shown() && self.page_shows_room()).then_some(ROOM_GROUND)
    }

    /// Whether it is about to be: then no other background is shown for a moment. `is_open`: Home is on the screen, which `draw` holds itself
    pub(crate) fn room_comes(&mut self, is_open: bool) -> bool {
        // core.display opens none beside a DJI aircraft, also one that was armed when it was lost, or another program's picture
        let dji = self.is_kept_from_dji();
        let may = is_open && self.page_shows_room() && self.room_is_asked(self.has_radio()) && !self.is_unworn() && !dji;
        let longest = if may && lease::is_held() { TAKEN_MS } else { COMES_MS };
        self.room.is_coming(may, longest, self.now)
    }

    /// DJI's drone is linked, was armed when it was lost, or nobody tells of it any more and the user has not answered
    fn is_kept_from_dji(&self) -> bool {
        self.receive.over_dji() != Ground::Free || self.receive.dji.armed == Some(true)
    }

    /// Nothing stands against it but that Home is hidden, the page, or that the picture is sent
    fn room_may(&self, has_radio: bool) -> bool {
        !has_radio && self.places.hides && self.frame.is_none() && !self.cover.is && self.receive.over_dji() != Ground::Linked && self.wants_room()
    }

    /// Home asks for it on this page. The one place for that: `room_step` asks, and `room_comes` waits for it
    fn room_is_asked(&self, has_radio: bool) -> bool {
        self.room_may(has_radio) && !self.page_is_opaque() && !self.room.is_away(self.now) && !self.room_is_shared()
    }

    /// Whether it is on its way, also while it is closed for that part to come in: else it only waits
    fn room_may_start(&self, has_radio: bool) -> bool {
        let dji = self.is_kept_from_dji();
        self.screen.is_some() && self.room_may(has_radio) && !self.page_is_opaque() && !self.room_is_shared() && !self.is_unworn() && !dji
    }

    /// Somebody else gets the goggles' picture, and the cameras close for them: it is set so, the pilot's room is not for them, or there is no
    /// video of it now
    fn room_is_sent(&self) -> bool {
        let list = &self.core.now.list;
        let stays = self.room.stays && list.iter().any(Service::lets_see_goggles) && !list.iter().any(Service::lacks_room);
        !stays && list.iter().any(Service::sends_picture)
    }

    /// The same, but the wearer may have decided otherwise
    fn room_is_shared(&self) -> bool {
        !self.room.insists && self.room_is_sent()
    }

    fn is_unworn(&self) -> bool {
        is_unworn(&self.places.root)
    }

    /// The User has it on; or takes a photo, also again
    pub(crate) fn wants_room(&self) -> bool {
        self.own_setting(ROOM) == "on" || matches!(self.place, Place::Shoot | Place::Crop)
    }

    fn room_why(&self, has_radio: bool, is_sent: bool) -> Why {
        if has_radio {
            return Why::Receiver(self.tuned().receiver());
        }
        match () {
            () if self.receive.over_dji() == Ground::Linked => Why::Dji,
            () if self.receive.over_dji() == Ground::Lost => Why::LostArmed,
            () if self.receive.over_dji() == Ground::Unknown => Why::NoAnswer,
            () if is_sent => Why::Sent,
            () if self.is_unworn() => Why::NotWorn,
            () => Why::Unknown,
        }
    }

    /// Whether the camera view has the screen alone. Never beside a DJI drone, and only when that part is in which takes the small picture away
    fn room_alone(&self, has_radio: bool) -> Alone {
        let dji = self.is_kept_from_dji();
        if dji || self.room.prepared != Some(true) {
            return Alone::No;
        }
        match (self.screen.is_some(), has_radio) {
            // our bars over a receiver's picture are in DJI's screen
            (true, true) => Alone::No,
            (true, false) => opened_by_tap(&self.places.root),
            (false, true) if lent_by(&self.places.root, &self.engine) => Alone::Opens,
            (false, _) => Alone::No,
        }
    }

    /// Every round
    pub(crate) fn room_step(&mut self) {
        let has_radio = self.has_radio();
        if has_radio {
            self.room.leave(true, self.now);
            // DJI's drone is on, or was armed when it was lost: nothing lies over its picture, not even for as long as the view closes
            if self.is_kept_from_dji() {
                self.room.uncover();
            }
        }
        let on = self.wants_room();
        if !on {
            self.room.forget_killed(self.now);
        }
        let is_sent = self.room_is_sent();
        // the page of a photo is no switch: who watches keeps the picture
        let is_switched_on = self.own_setting(ROOM) == "on";
        self.room.hears_switch(is_switched_on, is_sent);
        let blur = self.blur();
        // it clears DJI's small picture, too. Once the room was on, also while it is off: that part needs seconds to come in, and the
        // room would come back that much later. Not before: the blur is on from the start
        let ready = on || (blur.is_some() && self.room.prepared == Some(true));
        self.room.prepare(&self.places.root, ready, self.now);
        let asked = on && tg::is_held(&format!("{}/display/cameras.wait", home_ui::contract::PATH_RUN));
        self.room.makes_way(asked, self.now);
        // the room is nobody else's business, and with it they would see nothing at all
        let is_sent = self.room_is_shared();
        if is_sent && self.room_since.is_some() && self.screen.is_some() && self.room_may(has_radio) && !self.page_is_opaque() {
            self.say(OFF_SENT);
        }
        let may = self.screen.is_some() && self.room_is_asked(has_radio);
        if self.screen.is_some() && !self.page_is_opaque() {
            let why = if on { self.room_why(has_radio, is_sent) } else { Why::Unknown };
            self.dirty |= self.room.waits() && why != self.room.why;
            if let Some(say) = self.room.says(is_switched_on, why) {
                self.say(say);
            }
        }
        let was = (self.room.starts, self.room.fault, self.room.held);
        self.room.held = held(&self.places.root);
        self.room_since = may.then(|| self.room_since.unwrap_or(self.now));
        let program = self.own_program();
        let news = self.room.step(&self.places.root, &program, self.room_since, self.now);
        let alone = self.room_alone(has_radio);
        self.room.is_alone(alone, self.screen.is_some(), self.now);
        self.room.say_soft(&self.places.root, blur.filter(|_| on), self.now);
        let covered = self.room.covers;
        self.dirty |= self.room_comes(self.screen.is_some()) != covered;
        match news {
            News::Nothing => {}
            News::Changed => self.dirty = true,
            News::Refused => {
                // why was said when it was switched on
                if self.room.why == Why::Unknown && self.room.held.is_empty() {
                    self.room.fault = RETRYING;
                    self.say("Front camera error. Retrying");
                }
            }
            News::Broken => self.say("Front camera error. See Logs"),
        }
        let may = self.room.held.is_empty() && self.room_may_start(has_radio);
        self.room.starts = self.room.starts(may, self.now);
        self.dirty |= (self.room.starts, self.room.fault, self.room.held) != was;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::PoisonError;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::run::tests::STARTS;

    fn is_wanted(root: &Path) -> bool {
        let file = File::open(root.join("run/display/cameras.want")).unwrap();
        !tg::lock(&file)
    }

    /// It was asked to end, and needs a moment for that: longer beside other programs
    pub(crate) fn has_ended(room: &mut Room) {
        let Some(program) = &mut room.program else { return };
        let until = Instant::now() + Duration::from_secs(20);
        while program.try_wait().unwrap().is_none() {
            assert!(Instant::now() < until, "the program does not end");
            sleep(Duration::from_millis(2));
        }
    }

    /// Home's page is over DJI's small picture, by this program
    pub(crate) fn covered(room: &mut Room, program: Child) {
        room.program = Some(program);
    }

    pub(crate) fn is_covered(room: &mut Room) -> bool {
        room.program.as_mut().is_some_and(|p| p.try_wait().unwrap().is_none())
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
        has_ended(&mut room);

        // not worn, also after it was open: asked for, and the program that covers DJI's small picture comes with the wearer
        let why = root.join("run/display/cameras.why");
        fs::write(&why, "not worn\n").unwrap();
        for now in [31_000, 31_100, 40_000] {
            room.step(&root, &program, Some(30_000), now);
        }
        assert!(is_wanted(&root) && room.program.is_none());
        fs::remove_file(&why).unwrap();
        room.step(&root, &program, Some(30_000), 40_100);
        assert!(room.program.is_some());
        // DJI's time begins only now, and that it does not open is still said
        assert_eq!(room.step(&root, &program, Some(30_000), 40_000 + OPENS_MS - 1), News::Nothing);
        assert_eq!(room.step(&root, &program, Some(30_000), 40_000 + OPENS_MS), News::Refused);
        room.leave(true, 46_000);
        has_ended(&mut room);
        room.step(&root, &program, None, 46_100);
        room.next = 0;

        // it opens: the program starts, and ends when Home closes
        room.step(&root, &program, Some(30_000), 31_000);
        fs::write(&cameras, "open\n").unwrap();
        room.step(&root, &program, Some(30_000), 31_100);
        assert!(room.program.is_some() && !room.is_shown());
        room.leave(true, 31_200);
        assert!(!is_wanted(&root));
        assert_eq!(fs::read_to_string(root.join("run/display/cameras.want")).unwrap(), "home\nreceiver\n");
        has_ended(&mut room);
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

        // one that waits for the view to close has its time, also when a receiver closes it, and that is counted once
        room.leave(false, 190_000);
        assert_eq!(room.ends, Some(190_000 + ENDS_LATER_MS));
        for now in [190_100, 190_200, 193_000] {
            room.leave(true, now);
            assert_eq!(room.ends, Some(190_100 + ENDS_RECEIVER_MS));
        }

        // one that does not come up is not started for ever, and DJI's view goes meanwhile
        room.leave(false, 191_000);
        has_ended(&mut room);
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
    fn one_that_says_much_does_not_stand_still() {
        let _alone = STARTS.lock().unwrap_or_else(PoisonError::into_inner);
        let root = std::env::temp_dir().join(format!("home-says-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("run/display")).unwrap();
        let program = root.join("home_over");
        // three times what a pipe holds, and half a line
        let said = format!(
            "#!/bin/sh\nn=0\nwhile [ $n -lt 2000 ]; do echo {} >&2; n=$((n+1)); done\nprintf half >&2\n: > {}/all\nexec sleep 60\n",
            "x".repeat(99),
            root.display()
        );
        fs::write(&program, said).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let mut room = Room::default();
        let until = Instant::now() + Duration::from_secs(20);
        while !root.join("all").exists() || room.line != b"half" {
            assert!(Instant::now() < until, "it stands still");
            room.step(&root, &program, Some(0), 1000);
            sleep(Duration::from_millis(2));
        }
        room.leave(true, 1100);
        has_ended(&mut room);
        room.step(&root, &program, None, 1200);
        assert!(room.program.is_none() && room.line.is_empty());
        drop(room);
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
    fn the_page_waits_for_it_with_a_plain_ground() {
        let mut room = Room::default();
        assert!(room.is_coming(true, COMES_MS, 1000) && room.is_coming(true, COMES_MS, 1000 + COMES_MS - 1));
        assert!(!room.is_coming(true, COMES_MS, 1000 + COMES_MS) && !room.is_coming(true, COMES_MS, 90_000), "a few seconds only");
        // a recording, a receiver, or not worn: from then on anew
        assert!(!room.is_coming(false, COMES_MS, 90_100) && room.is_coming(true, COMES_MS, 90_200));
        room.shown = true;
        assert!(!room.is_coming(true, COMES_MS, 90_300));
        room.shown = false;
        assert!(room.is_coming(true, COMES_MS, 100_000));
        // another program has the screen
        assert!(room.is_coming(true, TAKEN_MS, 100_000 + TAKEN_MS - 1) && !room.is_coming(true, TAKEN_MS, 100_000 + TAKEN_MS));
        // it does not come soon
        room.next = 100_000 + BROKEN_MS;
        assert!(!room.is_coming(true, COMES_MS, 100_100));
        (room.next, room.killed) = (0, KILLED_MS.len() + 1);
        assert!(!room.is_coming(true, COMES_MS, 100_200));
    }

    #[test]
    fn it_starts_until_it_is_there_or_does_not_come() {
        let mut room = Room::default();
        room.want = Some(File::open("/dev/null").unwrap());
        assert!(room.starts(true, 1000) && room.starts(true, 1000 + STARTS_MS - 1));
        // it takes too long, and nobody knows of a fault: it does not turn for ever
        assert!(!room.starts(true, 1000 + STARTS_MS) && !room.starts(true, 900_000));
        assert_eq!(room.says_why(), "waiting");
        // it is there, and the reason goes
        room.shown = true;
        assert!(!room.starts(true, 900_100) && room.says_why().is_empty());
        // it goes, and core.display says nothing: it is on its way again, and that ends, too
        room.shown = false;
        assert!(room.starts(true, 900_110) && !room.starts(true, 900_110 + STARTS_MS));
        assert_eq!(room.says_why(), "waiting");
        // a receiver, a recording, or not worn: it only waits. Then it opens again
        assert!(!room.starts(false, 912_200) && room.says_why().is_empty());
        assert!(room.starts(true, 912_300) && !room.starts(false, 912_400) && room.starts(true, 950_000));
        room.why = Why::NotWorn;
        assert_eq!(room.says_why(), "goggles not worn");
        // it is left alone for a while, and tried anew
        room.why = Why::Unknown;
        (room.want, room.next, room.fault) = (None, 951_000, SEE_LOGS);
        assert!(!room.starts(true, 950_100) && room.says_why() == "error, see Logs");
        assert!(room.starts(true, 951_000) && room.says_why().is_empty());
        room.killed = KILLED_MS.len() + 1;
        assert!(!room.starts(true, 951_100));
        // what core.display says comes before a fault
        (room.killed, room.fault, room.held) = (0, RETRYING, "screen in use");
        assert_eq!(room.says_why(), "screen in use");
    }

    #[test]
    fn core_display_says_why() {
        let root = std::env::temp_dir().join(format!("home-why-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("run/display")).unwrap();
        assert!(!is_unworn(&root) && held(&root).is_empty());
        for (said, unworn, why) in [
            ("not worn", true, ""),
            ("aircraft", false, "DJI link unknown"),
            ("screen", false, "screen in use"),
            ("aside", false, WAITING),
            ("new", false, WAITING),
        ] {
            fs::write(root.join("run/display/cameras.why"), format!("{said}\n")).unwrap();
            assert_eq!((is_unworn(&root), held(&root)), (unworn, why), "{said}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    /// Who watches closes it, but the wearer has the last word
    #[test]
    fn the_wearer_switches_it_on_while_somebody_watches() {
        let mut room = Room::default();
        let mut round = |on: bool, is_sent: bool| {
            room.hears_switch(on, is_sent);
            room.says(on, Why::Unknown);
            room.insists
        };
        assert!(!round(true, false) && !round(true, true), "somebody comes");
        assert!(!round(false, true) && round(true, true), "off and on");
        assert!(round(true, false) && round(true, true), "also for the next one who watches");
        assert!(!round(false, true) && !round(false, false) && !round(true, false) && !round(true, true), "until it is switched off");
    }

    /// core.display closes it for who watches, and a receiver starts meanwhile: it is told, else its call opens the view again
    #[test]
    fn a_receiver_that_starts_while_it_closes_is_told_of() {
        let _alone = STARTS.lock().unwrap_or_else(PoisonError::into_inner);
        let root = std::env::temp_dir().join(format!("home-late-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("run/display")).unwrap();
        let said = || fs::read_to_string(root.join("run/display/cameras.want")).unwrap();
        let mut room = Room::default();
        room.want = ask(&root).unwrap();
        room.leave(false, 1000);
        assert_eq!((is_wanted(&root), &*said()), (false, "home\n"));
        room.leave(true, 2900);
        room.leave(true, 3000);
        assert_eq!((is_wanted(&root), &*said()), (false, "home\nreceiver\n"));
        // long closed
        room.want = ask(&root).unwrap();
        room.leave(false, 10_000);
        room.leave(true, 10_000 + CLOSES_MS);
        assert_eq!(said(), "home\n");
        fs::remove_dir_all(&root).unwrap();
    }

    /// Closed only when the program that covers DJI's small picture has gone, too
    #[test]
    fn it_has_the_screen_until_it_is_closed() {
        let _alone = STARTS.lock().unwrap_or_else(PoisonError::into_inner);
        let root = std::env::temp_dir().join(format!("home-has-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("run/display")).unwrap();
        let mut room = Room::default();
        assert!(!room.has_screen(&root));
        room.want = ask(&root).unwrap();
        assert!(room.has_screen(&root));
        room.program = Some(Command::new("sleep").arg("60").spawn().unwrap());
        room.leave(false, 100);
        assert!(room.want.is_none() && room.has_screen(&root));
        let mut program = room.program.take().unwrap();
        program.kill().and_then(|()| program.wait()).unwrap();
        fs::write(root.join("run/display/cameras"), "open\n").unwrap();
        assert!(room.has_screen(&root));
        fs::remove_file(root.join("run/display/cameras")).unwrap();
        assert!(!room.has_screen(&root));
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

    /// A double tap lets the view have the screen alone: DJI's small picture is gone all the while, and a button brings Home back
    #[test]
    fn the_view_has_the_screen_alone() {
        let root = std::env::temp_dir().join(format!("home-alone-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("run/display")).unwrap();
        fs::create_dir_all(root.join("run/analog")).unwrap();
        let put = |name: &str, text: &str| fs::write(root.join("run").join(name), text).unwrap();
        let small_is_gone = || fs::read_to_string(word(&root)).is_ok_and(|w| w.contains("\nover=1\n"));
        let pressed = || fs::remove_file(root.join("run/display/cameras.back")).is_ok();
        let light = Blur::from_setting("10");

        // the room is Home's ground, and the User taps it to the front
        let mut room = Room::default();
        (room.shown, room.want) = (true, ask(&root).unwrap());
        room.is_alone(opened_by_tap(&root), true, 0);
        assert!(!room.takes_button(&root) && !pressed());
        put("display/cameras.why", "aside\n");
        room.shown = false;
        room.is_alone(opened_by_tap(&root), true, 100);
        room.say_soft(&root, light, 100);
        assert!(small_is_gone() && room.takes_button(&root) && pressed());
        // it comes back: not seen for a moment, and nothing is pressed on it
        fs::remove_file(root.join("run/display/cameras.why")).unwrap();
        for (now, returns) in [(200, true), (100 + RETURNS_MS - 1, true), (100 + RETURNS_MS, false)] {
            room.is_alone(opened_by_tap(&root), true, now);
            room.say_soft(&root, light, now);
            assert_eq!((small_is_gone(), room.takes_button(&root), pressed()), (returns, returns, false), "{now}");
        }
        room.is_alone(Alone::Is, true, 5000);
        room.shown = true;
        room.is_alone(Alone::No, true, 5100);
        assert!(!room.takes_button(&root), "it is there");

        // another ground: the User's own view
        let mut room = Room::default();
        put("display/cameras.full", "opens\n");
        room.is_alone(opened_by_tap(&root), true, 6000);
        room.say_soft(&root, light, 6000);
        assert!(small_is_gone() && !room.takes_button(&root), "from before it is open. Home is still seen");
        put("display/cameras.full", "open\n");
        room.is_alone(opened_by_tap(&root), true, 6100);
        assert!(room.takes_button(&root) && pressed());
        fs::remove_file(root.join("run/display/cameras.full")).unwrap();
        room.is_alone(opened_by_tap(&root), true, 6200);
        room.say_soft(&root, light, 6200);
        assert!(!small_is_gone() && !room.takes_button(&root), "closed: Home is seen at once");

        // a receiver's
        assert!(!lent_by(&root, "analog"));
        put("analog/camera_view", "0\n");
        assert!(!lent_by(&root, "analog"));
        put("analog/camera_view", "7\n");
        assert!(lent_by(&root, "analog") && !lent_by(&root, "fpvos"));
        fs::remove_dir_all(&root).unwrap();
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
        let (light, strong) = (Blur::from_setting("10"), Blur::from_setting("15"));
        let read = || fs::read_to_string(word(&root)).ok();
        room.say_soft(&root, light, 100);
        assert_eq!(read(), None);
        room.want = ask(&root).unwrap();
        room.say_soft(&root, light, 100);
        room.say_soft(&root, light, 100 + SAY_MS - 1);
        assert_eq!(read().as_deref(), Some("level=0\nbuttons=2\nat=100\npx=10\n"));
        room.say_soft(&root, strong, 101);
        assert_eq!(read().as_deref(), Some("level=0\nbuttons=2\nat=101\npx=15\n"));
        room.say_soft(&root, strong, 101 + SAY_MS);
        assert_eq!(read().as_deref(), Some("level=0\nbuttons=2\nat=501\npx=15\n"));
        // over the room: DJI's small picture is to go, also without anything soft, and it is back at once
        room.shown = true;
        room.say_soft(&root, strong, 503);
        assert_eq!(read().as_deref(), Some("level=0\nbuttons=2\nat=503\nover=1\npx=15\n"));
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
