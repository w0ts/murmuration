//! Looking for a paired fpvOS aircraft, and the questions "Is this <aircraft>?", "<aircraft> is on" and "DJI drone connected" over the page that is open:
//! when they are asked, and when not.

use home_radio::{Because, Channel, Phase};
use home_ui::{Canvas, Edge, Font, Key};

use crate::channels::Source;
use crate::fleet::Craft;
use crate::home::{Ground, Place};
use crate::kit::{area, center, tile, ACCENT, BACK, DIM, TEXT};
use crate::notes::read;
use crate::receive::{self, Doing, No, Receive, Turn};
use crate::seen::{self, Seen};

const EVERY_MS: i64 = 500;
/// An answer older than this says nothing about now
const FRESH_MS: i64 = 60_000;
/// A look that takes longer is ended
const LOOK_MS: i64 = 15_000;
/// After power-on the radio is left alone for so long
pub(crate) const SETTLED_MS: i64 = 60_000;
/// A question that comes by itself waits until nobody has pressed anything for so long
const STILL_MS: i64 = 1000;
/// And a press in its first moment was meant for the page: the page gets it, and the question waits again
const KEYS_MS: i64 = 800;
const FAILS_MOST: u32 = 2;
/// "Not now", seconds
const LATER_S: i64 = 3600;
/// A linked DJI aircraft that does not say which one it is gets so long to
const NAMED_MS: i64 = 3000;

/// "<aircraft> is on", "Is this <aircraft>?" about this id, or "DJI drone connected": one that is not in the list
#[derive(Clone, Debug, PartialEq, Eq)]
enum About {
    IsOn,
    Who(String),
    Stranger,
}

impl About {
    fn answers(&self) -> &'static [&'static str] {
        match self {
            Self::IsOn => &["Connect", "Ignore", "Not now"],
            Self::Who(_) => &["Yes", "No", "Remind later"],
            Self::Stranger => &["Open", "Ignore"],
        }
    }
}

#[derive(Clone, Debug)]
struct Open {
    craft: usize,
    about: About,
    since: i64,
    /// None: nothing is in focus, so a press that comes late connects nothing
    sel: Option<usize>,
}

/// In every question: yes, no, and not now where it can be put off
const YES: usize = 0;
const NO: usize = 1;
const LATER: usize = 2;

#[derive(Default)]
pub struct Search {
    /// One look is to come
    pub due: bool,
    /// The installed fpvOS can look
    able: bool,
    fails: u32,
    /// What the last look heard. None: not known
    pub heard: Option<bool>,
    /// When the last one began, and its request
    at: Option<i64>,
    seq: u32,
    /// The answer that was read
    noted: Option<u32>,
    next: i64,
    /// The last press, whoever it was for
    pressed: Option<i64>,
    open: Option<Open>,
    /// What DJI's link has
    dji: Option<Seen>,
    /// Asked who this is: not now. Until it goes
    put_off: Option<String>,
    /// Since when a DJI aircraft is linked
    linked: Option<i64>,
    /// The user knows of the one that is linked, whichever it is. Until it goes
    known: bool,
}

/// What only Home's main loop knows
#[derive(Clone, Copy, Debug, Default)]
pub struct Busy {
    /// A program of a part, or another picture, has the screen
    pub screen: bool,
    pub wall: i64,
}

pub(crate) fn idle(r: &Receive, t: &Turn, busy: Busy) -> bool {
    let page = matches!(t.a.place, Place::Starting | Place::Failed | Place::Ground);
    let djis = r.doing == Doing::Idle || (r.doing == Doing::Running && r.running.source == Source::Dji);
    // while the last one still ends, nobody has looked at DJI's link
    djis && t.is_djis() && !r.still_ends() && !r.waits_to_ask() && !busy.screen && !page && !t.radio.says_armed()
}

/// The channel of the one that is remembered by its id, or of the first fpvOS aircraft
fn look_mhz(crafts: &[Craft]) -> i32 {
    let of = || crafts.iter().filter(|c| c.source == Source::Fpvos);
    let who = of().find(|c| !c.id.is_empty()).or_else(|| of().next());
    who.and_then(|c| c.source.mhz(&c.channel)).unwrap_or(0)
}

impl Search {
    pub fn new(able: bool) -> Self {
        Self { able, ..Self::default() }
    }

    /// Home is out of the way of DJI's picture
    pub fn put_away(&mut self) {
        (self.due, self.open) = (false, None);
    }

    /// For the walk over all pages (rust/app/src/walk_test.rs): the question is there
    pub fn opened(&mut self, who: bool, since: i64) {
        self.open = Some(Open { craft: 0, about: if who { About::Who(String::new()) } else { About::IsOn }, since, sel: None });
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn is_able(&self) -> bool {
        self.able
    }

    /// There is an aircraft to look for, too
    pub fn is_possible(&self, crafts: &[Craft]) -> bool {
        self.able && crafts.iter().any(|c| c.source == Source::Fpvos)
    }

    /// Home takes the radio from DJI for about 10 s, to listen. Once when it opens with nothing running, and when the user wants
    /// it; never by itself again. The user can look without one in the list, too: on fpvOS's own channel then
    pub fn look(&mut self, r: &mut Receive, t: &mut Turn, busy: Busy) {
        if r.doing == Doing::Looking || !self.able {
            return;
        }
        let armed = t.radio.says_armed();
        // for a look nobody takes the radio from one that is, or may be, connected
        let why = match r.ground(t) {
            _ if armed => "Not available: drone armed",
            _ if !idle(r, t, busy) => "Not available: receiver running",
            _ if self.fails >= FAILS_MOST => "Failed twice. Restart the goggles",
            Ground::Linked => "Not available: DJI drone connected",
            Ground::Lost => {
                r.asks_first(t, receive::About::Look); // its Yes comes back here
                return;
            }
            Ground::Unknown => "DJI drone status unknown",
            Ground::Free => {
                let mhz = look_mhz(&t.fleet.crafts);
                match r.ask_for(t, Source::Fpvos.about().id, Channel::PROBE, mhz, Because::DjiFree) {
                    Ok(()) => {
                        r.doing = Doing::Looking;
                        self.heard = None;
                        self.at = Some(t.a.now);
                        t.dirty();
                        return;
                    }
                    Err(No::Armed | No::ArmedUnknown | No::Unknown | No::NotWritten | No::Full) => "Search not available",
                }
            }
        };
        t.say(why);
    }

    fn ends(&mut self, r: &mut Receive, t: &mut Turn, well: bool) {
        r.let_go(t);
        self.fails = if well { 0 } else { self.fails + 1 };
        t.dirty();
    }

    fn look_tick(&mut self, r: &mut Receive, t: &mut Turn, busy: Busy, heard: Option<&Seen>) {
        if r.doing != Doing::Looking {
            if self.due && t.a.now >= SETTLED_MS {
                self.due = false;
                let free = self.is_possible(&t.fleet.crafts) && idle(r, t, busy) && t.a.place != Place::Live && r.surely_nobody(t);
                if free {
                    self.look(r, t, busy);
                }
            }
            return;
        }
        let at = *self.at.get_or_insert(t.a.now);
        match t.phase() {
            Phase::Starting | Phase::Up => self.seq = t.radio.switch().seq(),
            Phase::Off | Phase::Failed => {
                self.ends(r, t, heard.is_some_and(|h| h.seq == self.seq));
                return;
            }
            Phase::Stopping => {}
        }
        if t.a.now - at >= LOOK_MS && r.ask_for_dji(t).is_ok() {
            self.ends(r, t, false);
        }
    }

    // ---- who is there ----

    /// One that was answered for and has gone is asked about again when it comes back
    fn note(t: &mut Turn, seen: &Seen) {
        if let Some(bound) = seen.bind(&t.fleet) {
            t.keep(bound);
        }
        let mut fleet = t.fleet.clone();
        for c in fleet.crafts.iter_mut().filter(|c| c.source == seen.source) {
            c.here = seen.has(c);
            c.answered &= c.here;
        }
        t.remember(fleet);
    }

    /// Nothing else is being asked or used
    fn is_free(r: &Receive, t: &Turn, busy: Busy) -> bool {
        idle(r, t, busy) && !matches!(t.a.place, Place::Live | Place::Play | Place::PlayAsk | Place::Name)
    }

    fn may_ask(r: &Receive, t: &Turn, busy: Busy, i: usize) -> bool {
        let of = |c: &Craft| !r.runs(c) && c.here && !c.answered && !c.waits(busy.wall);
        Self::is_free(r, t, busy) && t.fleet.crafts.get(i).is_some_and(of)
    }

    /// Which aircraft "Is this ...?" is about, and which id. The serial number says that it is another one, not which one of the
    /// list: only the user knows. Once per aircraft, then it is known by itself
    fn may_ask_who(&self, r: &Receive, t: &Turn, busy: Busy) -> Option<(usize, String)> {
        let dji = self.dji.as_ref()?;
        let id = dji.ids.first().filter(|id| self.put_off.as_ref() != Some(id))?;
        let now = t.fleet.crafts.iter().rposition(|c| r.runs(c));
        Self::is_free(r, t, busy).then(|| dji.who(&t.fleet, now)).flatten().map(|i| (i, id.clone()))
    }

    /// Which one is on DJI's link. Empty: it does not say
    pub fn dji_id(&self) -> &str {
        self.dji.as_ref().and_then(|d| d.one(Source::Dji)).unwrap_or_default()
    }

    /// The DJI aircraft that is linked now, if any, needs no "DJI drone connected"
    pub fn knows(&mut self, r: &Receive, t: &Turn) {
        self.known = r.ground(t) == Ground::Linked;
    }

    /// "DJI drone connected": it is none of the list, and nobody has been asked about it
    fn may_ask_stranger(&self, r: &Receive, t: &Turn, busy: Busy) -> bool {
        let Some(since) = self.linked.filter(|_| !self.known && r.doing == Doing::Idle && self.put_off.is_none()) else { return false };
        let named = self.dji.as_ref().filter(|d| !d.ids.is_empty());
        let listed = named.is_some_and(|d| t.fleet.crafts.iter().any(|c| c.source == Source::Dji && d.has(c)));
        let told = named.is_some() || t.a.now - since >= NAMED_MS;
        told && !listed && Self::is_free(r, t, busy) && self.may_ask_who(r, t, busy).is_none()
    }

    fn link_tick(&mut self, r: &Receive, t: &Turn) {
        self.linked = (r.ground(t) == Ground::Linked).then(|| self.linked.unwrap_or(t.a.now));
        self.known &= self.linked.is_some();
    }

    // ---- the question ----

    fn close(&mut self, t: &mut Turn) {
        self.open = None;
        t.dirty();
    }

    fn open(&mut self, t: &mut Turn, craft: usize, about: About) {
        self.open = Some(Open { craft, about, since: t.a.now, sel: None });
        t.dirty();
    }

    fn answer_who(&mut self, r: &Receive, t: &mut Turn, busy: Busy, craft: usize, id: String, what: usize) {
        if what == LATER {
            self.put_off = Some(id);
            return;
        }
        let fleet = seen::tie(&t.fleet, craft, &id, what == YES);
        if what == YES {
            // and now it is one that is on: the other question
            t.keep(fleet);
            return;
        }
        t.remember(fleet);
        if self.may_ask_who(r, t, busy).is_none() {
            t.say("Unknown drone. Add with + on Home");
        }
    }

    fn answer_on(r: &mut Receive, t: &mut Turn, busy: Busy, i: usize, what: usize) {
        let Some(craft) = t.fleet.crafts.get(i).cloned() else { return };
        let later = if what == LATER { busy.wall + LATER_S } else { craft.later };
        let craft = Craft { answered: true, later, ..craft };
        let fleet = t.fleet.with(i, craft.clone());
        match what {
            LATER => t.keep(fleet),
            YES => {
                t.remember(fleet);
                r.start(t, craft);
            }
            _ => {
                t.remember(fleet);
                if craft.source == Source::Dji {
                    // its link stays: ending it while the aircraft is armed would be a failsafe, and "disarmed" is not proven yet
                    t.say("Connected in background");
                }
            }
        }
    }

    fn answer_stranger(&mut self, r: &mut Receive, t: &mut Turn, what: usize) {
        self.known = true;
        if what == YES {
            r.start(t, Craft { source: Source::Dji, ..Craft::default() });
        } else {
            t.say("Connected in background");
        }
    }

    fn answer(&mut self, r: &mut Receive, t: &mut Turn, busy: Busy, what: usize) {
        let Some(open) = self.open.take() else { return };
        t.dirty();
        match open.about {
            About::Who(id) => self.answer_who(r, t, busy, open.craft, id, what),
            About::IsOn => Self::answer_on(r, t, busy, open.craft, what),
            About::Stranger => self.answer_stranger(r, t, what),
        }
    }

    fn ask(&mut self, r: &mut Receive, t: &mut Turn, busy: Busy) {
        if self.pressed.is_some_and(|at| t.a.now - at < STILL_MS) {
            return;
        }
        if let Some((i, id)) = self.may_ask_who(r, t, busy) {
            self.open(t, i, About::Who(id));
            return;
        }
        let Some(i) = (0..t.fleet.crafts.len()).find(|i| Self::may_ask(r, t, busy, *i)) else {
            if self.may_ask_stranger(r, t, busy) {
                self.open(t, 0, About::Stranger);
            }
            return;
        };
        let (by_itself, dji) = (t.fleet.crafts[i].by_itself, t.fleet.crafts[i].source == Source::Dji);
        if !by_itself {
            self.open(t, i, About::IsOn);
        } else if t.a.place == Place::Home && (dji || r.ground(t) == Ground::Free) {
            // not out of a page that is being used, and never from a DJI aircraft
            Self::answer_on(r, t, busy, i, YES);
        }
    }

    pub fn tick(&mut self, r: &mut Receive, t: &mut Turn, busy: Busy) {
        let now = t.a.now;
        let load = |t: &Turn, name: &str| read(&r.file(name), 1023).and_then(|text| seen::parse(&text, t.radio.boot()));
        let heard = (r.doing == Doing::Looking || now >= self.next).then(|| load(t, "seen")).flatten();
        let dji = (now >= self.next).then(|| load(t, "seen.dji"));
        self.look_tick(r, t, busy, heard.as_ref());
        let Some(dji) = dji else { return };
        self.next = now + EVERY_MS;
        if let Some(dji) = &dji {
            Self::note(t, dji);
        }
        self.dji = dji;
        self.link_tick(r, t);
        if self.dji.as_ref().is_none_or(|d| d.ids.is_empty()) {
            self.put_off = None;
        }
        let counts = heard.filter(|h| h.seq == self.seq && self.at.is_some_and(|at| now - at < FRESH_MS));
        match counts {
            Some(heard) if self.noted != Some(heard.seq) => {
                self.noted = Some(heard.seq);
                self.heard = Some(!heard.ids.is_empty());
                t.dirty();
                Self::note(t, &heard);
            }
            Some(_) => {}
            None => {
                let mut fleet = t.fleet.clone();
                fleet.crafts.iter_mut().filter(|c| c.source == Source::Fpvos).for_each(|c| c.here = false);
                t.remember(fleet);
            }
        }
        match self.open.as_ref().map(|o| (o.craft, o.about.clone())) {
            None => self.ask(r, t, busy),
            Some((craft, About::Who(id))) if self.may_ask_who(r, t, busy).as_ref() != Some(&(craft, id.clone())) => self.close(t),
            Some((craft, About::IsOn)) if !Self::may_ask(r, t, busy, craft) => self.close(t),
            Some((_, About::Stranger)) if !self.may_ask_stranger(r, t, busy) => self.close(t),
            Some(_) => {}
        }
    }

    pub fn draw(&self, c: &mut impl Canvas, crafts: &[Craft], model: &str) {
        let Some(open) = &self.open else { return };
        let name = crafts.get(open.craft).map(|c| &c.name);
        let (title, sub) = match (&open.about, name) {
            (About::Stranger, _) if model.is_empty() => ("DJI drone connected".into(), "Open video?".into()),
            (About::Stranger, _) => ("DJI drone connected".into(), format!("{model}. Open video?")),
            (_, None) => return,
            (About::Who(_), Some(name)) => {
                let model = if model.is_empty() { "DJI drone" } else { model };
                (format!("Identify as {name}?"), format!("{model} connected"))
            }
            (About::IsOn, Some(name)) => (format!("{name} is on"), "Connect?".into()),
        };
        let words = open.about.answers();
        let all = area(410, 350, 1100, 330);
        c.rect(all.x, all.y, all.w, all.h, 28, BACK);
        c.outline(all.x, all.y, all.w, all.h, Edge { radius: 28, width: 3 }, ACCENT);
        center(c, Font::Title, area(all.x, all.y + 34, all.w, 80), &title, TEXT);
        center(c, Font::Body, area(all.x, all.y + 118, all.w, 60), &sub, DIM);
        let left = all.x + (all.w - words.len() as i32 * 345 + 25) / 2;
        for (i, word) in words.iter().enumerate() {
            let b = area(left + i as i32 * 345, all.y + 214, 320, 76);
            tile(c, b, 20, open.sel == Some(i));
            center(c, Font::Small, b, word, TEXT);
        }
    }

    /// Whether the key was for the question, not for the page
    pub fn key(&mut self, r: &mut Receive, t: &mut Turn, busy: Busy, key: Key) -> bool {
        let now = t.a.now;
        self.pressed = Some(now);
        if self.open.as_ref().is_some_and(|o| now - o.since < KEYS_MS) {
            self.close(t);
        }
        let Some(open) = self.open.as_mut() else { return false };
        let (at, last) = (open.sel, open.about.answers().len() - 1);
        match key {
            Key::Left => open.sel = Some(at.map_or(0, |i| i.saturating_sub(1))),
            Key::Right => open.sel = Some(at.map_or(last, |i| (i + 1).min(last))),
            Key::Up | Key::Down => open.sel = at.or(Some(NO)),
            Key::Back => {
                let what = if matches!(open.about, About::Who(_)) { LATER } else { NO };
                self.answer(r, t, busy, what);
            }
            Key::Ok => {
                if let Some(what) = at {
                    self.answer(r, t, busy, what);
                }
            }
            Key::Exit => return false,
        }
        true
    }
}
