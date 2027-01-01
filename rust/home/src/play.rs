//! A recording has the screen, with a bar over it that goes away by itself. Never while something may be in the air.

use std::path::{Path, PathBuf};

use home_ui::{child, Canvas, Font, Key, WIDTH};

use crate::bar::{self, BAR, DIM, TRACK};
use crate::clips::Clip;
use crate::first::REPLAY_S;
use crate::fleet::Craft;
use crate::home::{Ground, Place, Wish};
use crate::jog::{self, Jog};
use crate::kit::{self, area, Area, ACCENT, TEXT, WARN};
use crate::link::{self, Stands};
use crate::movie::{self, Movie, State};
use crate::player::{Is, Player, NO_SCREEN, STOPPED};
use crate::power::ground_title;
use crate::recordings::sound_of;

const PLATE_H: i32 = 150;
const PLATE: Area = area(bar::X, bar::Y + bar::H - PLATE_H, bar::W, PLATE_H);
const PAD: i32 = 30;

const SHOWN_MS: i64 = 4000;
const STOPS_MS: i64 = 20_000;
/// DJI's UI may be busy for a moment
const UNKNOWN_MS: i64 = 1500;

/// The front camera closes in 2 s at most. After that it is tried all the same: the player says what is in the way
const CLOSES_MS: i64 = 4000;
/// So often the player is started when the screen was not free
const TRIES: u32 = 2;
const TAKEN: &str = "Screen in use by another program";

/// What the question is about
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Ask {
    #[default]
    Nothing,
    /// A receiver runs
    Stop,
    /// Nobody says what DJI's link has
    Unknown,
    /// The receiver is being stopped
    Stops,
    /// A DJI aircraft lost its connection, or was only switched off
    Lost,
    /// As `Unknown` and `Lost`, before a video is made
    Make,
    MakeLost,
}

/// What is around the recording, at this moment
pub struct Around<'a> {
    pub now: i64,
    pub place: Place,
    pub sel: i32,
    pub clips: &'a [Clip],
    pub folder: &'a Path,
    /// What is known of the nth; reads it when it is needed
    pub movie: &'a dyn Fn(usize) -> Movie,
    pub ground: &'a dyn Fn() -> Stands,
    /// Another program's picture has the screen
    pub taken: &'a dyn Fn() -> bool,
    /// The front camera has the screen, or is about to give it back
    pub camera: bool,
    /// The receiver that runs records
    pub records: &'a dyn Fn() -> bool,
    pub dji: String,
    /// A receiver of ours has the radio, or is being brought back
    pub receives: bool,
    /// Its radio is off
    pub off: bool,
    pub quiet: bool,
    pub armed: bool,
    /// The drone on it surely is: ELRS Backpack or a digital link says so
    pub drone_armed: bool,
    pub craft: Craft,
    /// A video is being made
    pub making: bool,
}

/// The recording that plays, or that is asked about
#[derive(Debug, Default)]
pub struct Play {
    /// The program, and HDZero's for the lossless ones, whether it is there or not
    pub program: PathBuf,
    pub lossless: PathBuf,
    pub player: Player,
    clip: usize,
    /// The same one, whatever the list has by now
    is: Option<Clip>,
    /// From its end, the joystick sets speed and direction
    jog: Option<Jog>,
    /// The page and the row before
    from: (Place, i32),
    ask: Ask,
    /// What `Lost` was asked about
    asked: Stands,
    /// The user said that DJI's drone is off, when nobody could tell
    vouched: bool,
    /// Since then nobody tells of DJI's link
    unknown_at: Option<i64>,
    /// The player is started when the screen is free, at the latest then
    starts_by: Option<i64>,
    tries: u32,
    /// Where it starts, ms
    start: i64,
    /// It goes on there after the question, ms
    again: Option<i64>,
    /// The question says "Drone armed"
    told: bool,
    /// What was stopped for it
    stopped: Option<Craft>,
    /// The receiver has to be off by then
    stops_by: i64,
    /// The bar is seen until then
    shown_until: i64,
    /// It is on the screen
    drawn: bool,
    /// Its sound is in a file next to it: not heard here
    sound: bool,
    note: String,
    /// How often the key has come again because it is held
    pub repeats: u32,
}

fn say(text: &str) -> Vec<Wish> {
    vec![Wish::Say(text.into())]
}

fn is_on(a: &Around) -> String {
    let who = if a.dji.is_empty() { "a DJI drone" } else { &a.dji };
    format!("Not available: {who} active")
}

/// What DJI's link has while one plays: its picture must have the screen
fn in_the_air(a: &Around, g: Ground) -> Option<String> {
    match g {
        Ground::Linked => Some(is_on(a)),
        Ground::Lost => Some(format!("Not available: {}", link::LOST_ARMED)),
        Ground::Free | Ground::Unknown => None,
    }
}

/// A recording while a receiver of ours runs: never by itself, only after a question. The one place for this rule. `Err`: why not
fn receiver_may_stop(a: &Around) -> Result<(), String> {
    let who = a.craft.said();
    if a.armed {
        Err("Not available: drone armed".into())
    } else if (a.records)() {
        Err("Stop recording first".into()) // it would end, and the newest file is not closed yet
    } else if a.quiet {
        Err(format!("{who} is starting. Try again"))
    } else {
        Ok(())
    }
}

/// What the question says of the drone: only what is sure
fn stop_text(armed: bool) -> &'static str {
    if armed {
        "Drone armed"
    } else {
        ""
    }
}

impl Play {
    /// The page and the row before
    /// The recording that it is about
    pub fn clip(&self) -> usize {
        self.clip
    }

    /// The list was read again. Gone: no place in it
    pub fn find_again(&mut self, clips: &[Clip]) {
        let Some(is) = &self.is else { return };
        let found = clips.iter().position(|c| c == is);
        self.clip = found.unwrap_or(clips.len());
        if let (Some(at), Place::Clips) = (found, self.from.0) {
            self.from.1 = at as i32;
        }
    }

    fn choose(&mut self, clips: &[Clip], i: usize) {
        (self.clip, self.is) = (i, clips.get(i).cloned());
    }

    pub fn from(&self) -> (Place, i32) {
        self.from
    }

    fn leave(&self) -> Wish {
        match &self.stopped {
            Some(craft) if matches!(self.from.0, Place::Live | Place::Home) => Wish::HomeAt(craft.clone()),
            _ => Wish::Go(self.from.0, self.from.1),
        }
    }

    fn refuse(&self, a: &Around, why: &str) -> Vec<Wish> {
        let mut wishes = say(why);
        if matches!(a.place, Place::Play | Place::PlayAsk) {
            wishes.insert(0, self.leave());
        }
        wishes
    }

    fn show_bar(&mut self, now: i64) {
        self.shown_until = now + SHOWN_MS;
    }

    fn begin(&mut self, a: &Around) -> Vec<Wish> {
        let ms = (a.movie)(self.clip).ms;
        let from = self.again.take().unwrap_or(if self.jog.is_some() { ms } else { 0 });
        (self.ask, self.unknown_at) = (Ask::Nothing, None);
        let Some(clip) = a.clips.get(self.clip) else { return self.refuse(a, "Not on the SD card") };
        self.sound = sound_of(&clip.file(a.folder, 1)).is_some();
        self.player.close();
        self.note.clear();
        (self.start, self.tries, self.starts_by) = (from, 0, None);
        if a.camera {
            // Home takes it away once this page is open
            self.waits(a.now);
        } else {
            self.start(a);
        }
        self.show_bar(a.now);
        vec![Wish::Go(Place::Play, 0)]
    }

    fn waits(&mut self, now: i64) {
        self.player = Player::to_come(self.start);
        self.starts_by = Some(now + CLOSES_MS);
    }

    fn start(&mut self, a: &Around) {
        (self.starts_by, self.tries) = (None, self.tries + 1);
        let Some(clip) = a.clips.get(self.clip) else { return self.player.fail("Not on the SD card") };
        let program = if clip.parts > 0 { &self.lossless } else { &self.program };
        self.player = Player::open(program, &clip.file(a.folder, 1), self.start, self.jog.map(Jog::percent), a.now);
    }

    /// Whether it goes on waiting for the screen
    fn waits_for_screen(&mut self, a: &Around) -> bool {
        let Some(by) = self.starts_by else { return false };
        let is_taken = (a.taken)();
        if a.now < by && (a.camera || is_taken) {
            return true;
        }
        if is_taken {
            (self.starts_by, self.tries) = (None, TRIES);
            self.player.fail(if a.camera { "Front camera on" } else { TAKEN });
        } else {
            self.start(a);
        }
        false
    }

    /// The receiver is off: only DJI's link can be in the way now
    pub fn ground_first(&mut self, a: &Around) -> Vec<Wish> {
        self.asked = (a.ground)();
        self.ask = match self.asked.why {
            Ground::Linked => return self.refuse(a, &is_on(a)),
            Ground::Free => return self.begin(a),
            Ground::Unknown if self.vouched => return self.begin(a),
            Ground::Unknown => Ask::Unknown,
            Ground::Lost => Ask::Lost,
        };
        vec![Wish::Go(Place::PlayAsk, 0)]
    }

    /// Why the nth does not play
    fn cannot(&self, a: &Around, i: usize) -> Option<&'static str> {
        let m = (a.movie)(i);
        if m.state != State::Good {
            return Some(m.why());
        }
        let lossless = a.clips.get(i).is_some_and(|c| c.parts > 0);
        (lossless && !child::can_run(&self.lossless)).then_some("Not supported")
    }

    /// The nth of the card is wanted
    pub fn play(&mut self, a: &Around, i: usize, replay: bool) -> Vec<Wish> {
        if i >= a.clips.len() {
            return say("No recordings");
        }
        if let Some(why) = self.cannot(a, i) {
            return say(why);
        }
        if a.making {
            return say("Export running. Wait or cancel");
        }
        if !a.receives && !a.camera && (a.taken)() {
            return say(TAKEN);
        }
        if let Some(why) = a.receives.then(|| receiver_may_stop(a).err()).flatten() {
            return say(&why);
        }
        self.choose(a.clips, i);
        self.jog = replay.then(Jog::default);
        self.from = (if a.place == Place::Bar { Place::Live } else { a.place }, a.sel);
        (self.vouched, self.again, self.stopped, self.told) = (false, None, None, a.drone_armed);
        if !a.receives {
            return self.ground_first(a);
        }
        self.ask = Ask::Stop;
        vec![Wish::Go(Place::PlayAsk, 0)]
    }

    // ---- the question ----

    /// Before a video of the nth is made
    pub fn ask_make(&mut self, a: &Around, i: usize) -> Vec<Wish> {
        self.asked = (a.ground)();
        let ask = if self.asked.why == Ground::Lost { Ask::MakeLost } else { Ask::Make };
        self.choose(a.clips, i);
        (self.from, self.ask, self.stopped) = ((a.place, a.sel), ask, None);
        vec![Wish::Go(Place::PlayAsk, 0)]
    }

    pub fn draw_ask(&self, c: &mut impl Canvas, a: &Around) {
        let name = a.clips.get(self.clip).map(Clip::title).unwrap_or_default();
        let stops = self.ask == Ask::Stops;
        let receiver = a.craft.receiver();
        let title = match self.ask {
            Ask::Make | Ask::MakeLost => format!("Export {name}?"),
            Ask::Stop => format!("Stop {receiver} and play?"),
            _ if self.again.is_some() => format!("Continue with {name}?"),
            _ => format!("Play {name}?"),
        };
        let (text, yes) = match self.ask {
            Ask::Unknown => (format!("{}. Drone off? Playback covers DJI video.", link::NO_ANSWER), "Drone off"),
            Ask::Make => (format!("{}. Drone off?", link::NO_ANSWER), "Drone off"),
            Ask::Lost | Ask::MakeLost => (format!("{}. {}", ground_title(Ground::Lost, &a.dji), link::ASK), link::YES),
            Ask::Stops => (format!("Stopping {receiver}"), ""),
            Ask::Stop | Ask::Nothing => (stop_text(self.told).into(), "Stop and play"),
        };
        kit::center(c, Font::Title, area(0, 360, WIDTH, 80), &title, TEXT);
        kit::center(c, Font::Body, area(0, 455, WIDTH, 60), &text, kit::DIM);
        for (i, word) in (0..).zip(["Cancel", yes]).take(if stops { 1 } else { 2 }) {
            let b = area(if stops { 800 } else { 630 + i * 340 }, 600, 320, 76);
            kit::tile(c, b, 20, stops || a.sel == i);
            kit::center(c, Font::Small, b, word, TEXT);
        }
    }

    /// `sel`: the answer in focus
    pub fn key_ask(&mut self, a: &Around, sel: &mut i32, key: Key) -> Vec<Wish> {
        match key {
            Key::Left => *sel = 0,
            Key::Right if self.ask != Ask::Stops => *sel = 1,
            Key::Back => return vec![self.leave()],
            Key::Ok if *sel == 0 => return vec![self.leave()],
            Key::Ok => return self.yes(a, sel),
            _ => {}
        }
        vec![]
    }

    fn yes(&mut self, a: &Around, sel: &mut i32) -> Vec<Wish> {
        match self.ask {
            Ask::Make if self.asked.why != Ground::Unknown => return vec![self.leave(), Wish::Make],
            Ask::Make | Ask::MakeLost => return vec![Wish::Disarmed(self.asked), self.leave(), Wish::Make],
            Ask::Lost => return vec![Wish::Disarmed(self.asked), Wish::PlayOn],
            Ask::Unknown => {
                self.vouched = true;
                return std::iter::once(Wish::Disarmed(self.asked)).chain(self.ground_first(a)).collect();
            }
            _ if !a.receives => {
                // it ended meanwhile, but the radio may still be on its way back: tick waits for that
                self.stops(a, sel);
                return vec![];
            }
            _ => {}
        }
        if let Err(why) = receiver_may_stop(a) {
            return self.refuse(a, &why);
        }
        if a.drone_armed && !self.told {
            (self.told, *sel) = (true, 0); // armed since: the question is another one now
            return vec![];
        }
        self.stops(a, sel);
        vec![Wish::StopToPlay(self.from.0, self.from.1)]
    }

    fn stops(&mut self, a: &Around, sel: &mut i32) {
        (self.ask, self.stops_by, *sel) = (Ask::Stops, a.now + STOPS_MS, 0);
    }

    // ---- the bar ----

    fn is_seen(&self, now: i64) -> bool {
        now < self.shown_until || matches!(self.player.is, Is::Opens | Is::Failed)
    }

    fn draw_bar(&self, c: &mut impl Canvas, a: &Around) {
        let (p, b, all) = (&self.player, PLATE, (a.movie)(self.clip).ms);
        let title = a.clips.get(self.clip).map(Clip::title).unwrap_or_default();
        let said = match p.is {
            Is::Failed => &*p.why,
            Is::Opens => "Opening",
            Is::End => "End",
            Is::Start => "Start",
            _ if self.jog.is_some() => self.jog.map_or("", Jog::word),
            _ => &*self.note,
        };
        c.rect(b.x, b.y, b.w, b.h, 28, BAR);
        if matches!(p.is, Is::Goes | Is::Paused) {
            draw_sign(c, b.x + PAD, b.y + 25, p.is == Is::Goes, self.jog.is_some_and(Jog::is_back));
        }
        kit::left(c, Font::Strong, area(b.x + 70, b.y + 14, 560, 50), 0, &title, TEXT);
        let middle = area(b.x + 450, b.y + 14, b.w - 900, 50);
        if said.is_empty() && self.sound {
            kit::center(c, Font::Small, middle, "Audio: separate file", DIM);
        } else {
            kit::center(c, Font::Strong, middle, said, if p.is == Is::Failed { WARN } else { ACCENT });
        }
        let time = format!("{} / {}", movie::time(p.at), movie::time(all));
        kit::right(c, Font::Strong, area(b.x, b.y + 14, b.w, 50), PAD, &time, TEXT);
        draw_line(c, area(b.x + PAD, b.y + 78, b.w - 2 * PAD, 10), p.at, all);
        kit::left(c, Font::Small, area(b.x, b.y + 98, b.w, 44), PAD, if self.jog.is_some() { jog::hint(p.is) } else { hint(p.is) }, DIM);
    }

    /// `alone`: the screen is only as large as the bar
    pub fn draw(&mut self, c: &mut impl Canvas, a: &Around, alone: bool) {
        self.drawn = self.is_seen(a.now);
        if alone {
            bar::clear(c);
        }
        if self.drawn {
            self.draw_bar(c, a);
        } else if self.player.is == Is::Paused {
            // only that it stands still
            let foot = bar::Y + bar::H;
            c.rect(bar::X, foot - 64, 64, 64, 16, BAR);
            draw_sign(c, bar::X + 20, foot - 46, false, false);
        }
    }

    // ---- the joystick ----

    fn jump(&mut self, a: &Around, key: Key) {
        if matches!(self.player.is, Is::Opens | Is::Failed) {
            return;
        }
        let by = match self.repeats {
            ..3 => 10,
            3..9 => 30,
            _ => 60,
        };
        let (way, word) = if key == Key::Right { (1, "forward") } else { (-1, "back") };
        let to = (self.player.at + way * by * 1000).min((a.movie)(self.clip).ms).max(0);
        self.player.seek(to, a.now);
        self.note = format!("{by} s {word}");
    }

    /// The next one that plays. The list has the newest first, and Down goes on in it
    fn other(&mut self, a: &Around, older: bool) -> Vec<Wish> {
        let plays = |i: &usize| self.cannot(a, *i).is_none();
        let next = if older { (self.clip + 1..a.clips.len()).find(plays) } else { (0..self.clip.min(a.clips.len())).rev().find(plays) };
        let Some(i) = next else {
            self.note = if older { "Oldest recording" } else { "Newest recording" }.into();
            return vec![];
        };
        self.choose(a.clips, i);
        self.jog = None;
        let mut wishes = Vec::new();
        match self.from.0 {
            Place::Clips => self.from.1 = i as i32,
            Place::Clip => wishes.push(Wish::About(i)),
            _ => {}
        }
        wishes.extend(self.begin(a));
        wishes
    }

    /// The joystick of a replay
    fn turn(&mut self, key: Key, now: i64) {
        let Some(jog) = &mut self.jog else { return };
        if matches!(self.player.is, Is::Opens | Is::Failed) || !jog.key(key, self.player.is) {
            return;
        }
        if jog.is_still() {
            self.player.pause(true, now);
        } else {
            self.player.speed(jog.percent(), now);
        }
    }

    pub fn key(&mut self, a: &Around, key: Key) -> Vec<Wish> {
        self.note.clear();
        if self.jog.is_some() && key != Key::Back {
            self.turn(key, a.now);
            self.show_bar(a.now);
            return vec![];
        }
        let mut wishes = Vec::new();
        match (key, self.player.is) {
            (Key::Back, _) => return vec![self.leave()],
            (Key::Left | Key::Right, _) => self.jump(a, key),
            (Key::Up | Key::Down, _) => wishes = self.other(a, key == Key::Down),
            (Key::Ok, Is::End) => {
                self.player.seek(0, a.now);
                self.player.pause(false, a.now);
            }
            (Key::Ok, is @ (Is::Goes | Is::Paused)) => self.player.pause(is == Is::Goes, a.now),
            _ => {}
        }
        self.show_bar(a.now);
        wishes
    }

    // ---- meanwhile ----

    /// Nobody tells any more whether a DJI aircraft is on: the recording gives the screen back and the user is asked
    fn asks_again(&mut self, a: &Around, g: Ground) -> bool {
        if g == Ground::Free {
            self.vouched = false; // what was said counts only for as long as nobody knows
        }
        if g != Ground::Unknown || self.vouched || self.player.is == Is::Failed {
            self.unknown_at = None;
            return false;
        }
        if a.now - *self.unknown_at.get_or_insert(a.now) < UNKNOWN_MS {
            return false;
        }
        (self.again, self.ask) = (Some(self.player.at.max(1)), Ask::Unknown);
        true
    }

    /// Whether it looks different now, and what follows
    pub fn tick(&mut self, a: &Around) -> (bool, Vec<Wish>) {
        if a.place == Place::PlayAsk && self.ask == Ask::Stops {
            let wishes = match (!a.receives && a.off, a.now >= self.stops_by) {
                (true, _) => {
                    self.stopped = Some(a.craft.clone());
                    self.ground_first(a)
                }
                (_, true) => self.refuse(a, "Playback failed: receiver not stopped"),
                _ => vec![],
            };
            return (false, wishes);
        }
        if a.place == Place::PlayAsk && self.ask == Ask::Stop && a.drone_armed != self.told {
            self.told = a.drone_armed;
            // armed since: Cancel is in focus again
            return (true, if self.told { vec![Wish::Go(Place::PlayAsk, 0)] } else { vec![] });
        }
        if a.place != Place::Play {
            return (false, vec![]);
        }
        let g = (a.ground)().why;
        if let Some(why) = in_the_air(a, g) {
            return (false, self.refuse(a, &why)); // it was switched on meanwhile
        }
        if self.asks_again(a, g) {
            return (false, vec![Wish::Go(Place::PlayAsk, 0)]); // which ends the player
        }
        let was = self.player.is;
        if self.waits_for_screen(a) {
            return (self.is_seen(a.now) != self.drawn, vec![]);
        }
        let news = self.player.step(a.now);
        let is = self.player.is;
        if was == Is::Opens && is == Is::Failed && self.tries < TRIES && NO_SCREEN.contains(&&*self.player.why) {
            self.waits(a.now);
            return (true, vec![]);
        }
        let turned = was != is && (was == Is::Opens || matches!(is, Is::End | Is::Start | Is::Failed));
        if turned {
            self.show_bar(a.now);
        }
        if was == Is::Opens && is == Is::Failed && self.player.why == STOPPED && self.jog.take().is_some() {
            // an older HDZero does not know a replay: the last seconds, as any recording
            self.again = Some(((a.movie)(self.clip).ms - REPLAY_S * 1000).max(0));
            let wishes = self.begin(a);
            self.note = "Forward only".into();
            return (true, wishes);
        }
        (turned || (news && self.drawn) || self.is_seen(a.now) != self.drawn, vec![])
    }
}

/// A triangle, or two bars
fn draw_sign(c: &mut impl Canvas, x: i32, y: i32, goes: bool, back: bool) {
    if goes {
        (0..26).for_each(|i| c.rect(x + if back { 25 - i } else { i }, y + i / 2, 1, 28 - i / 2 * 2, 0, TEXT));
    } else {
        c.rect(x, y, 9, 28, 2, TEXT);
        c.rect(x + 16, y, 9, 28, 2, TEXT);
    }
}

fn draw_line(c: &mut impl Canvas, b: Area, at: i64, all: i64) {
    let on = if all > 0 { (i64::from(b.w) * at.min(all) / all) as i32 } else { 0 };
    c.rect(b.x, b.y, b.w, b.h, b.h / 2, TRACK);
    if on > b.h {
        c.rect(b.x, b.y, on, b.h, b.h / 2, ACCENT);
    }
    c.rect(b.x + on - 12, b.y + b.h / 2 - 12, 24, 24, 12, TEXT);
}

fn hint(is: Is) -> &'static str {
    match is {
        Is::Failed => "Up, Down: next, previous. Back: close.",
        Is::End | Is::Start => "Press: replay. Left: 10 s back. Up, Down: next, previous. Back: close.",
        Is::Paused => "Press: play. Left, Right: 10 s, hold: faster. Up, Down: next, previous. Back: close.",
        _ => "Press: pause. Left, Right: 10 s, hold: faster. Up, Down: next, previous. Back: close.",
    }
}

#[cfg(test)]
#[path = "play_test.rs"]
mod tests;
