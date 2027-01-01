//! What a radio says about its drone: the door for whoever listens, and what Home makes of it (home_pages::offers has the rules, and what
//! comes in).
//!
//! `run/home/drone.sock` is a datagram socket. It is there only while a drone may be offered, and a listener needs to listen only
//! then: ELRS Backpack is on, nothing of ours has the radio, and DJI's radio itself has said that nobody is linked. And while a receiver
//! runs that does not know whether its aircraft is armed, for Auto-record, and while any
//! of ours runs, for the name that the linked drone has in itself ("Add drone"): then nothing is offered. Nobody is answered.

use std::fs::{self, File, Permissions};
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixDatagram;

use home_pages::afresh::File as Kept;
use home_pages::auto_record::Word;
use home_pages::call::Secret;
use home_pages::first::{self, Focus, Line};
use home_pages::fleet::{Craft, Mark};
use home_pages::home::Place;
use home_pages::offers::{Offers, Shown, DATAGRAM};
use home_pages::own_name::OwnName;
use home_pages::receive::{engine_for, Doing};
use home_pages::services::BACKPACK;
use home_pages::transmitter_pages::{self, NewKey};
use home_pages::transmitters::Transmitters;
use home_ui::{tg, Key};

use crate::leads::Leads;
use crate::{App, Places};

/// The look at DJI's link; a start looks once more
const GROUND_MS: i64 = 200;
/// Of two calls a round, that is more than ten radios send while Home stands still for a moment
pub(crate) const AT_ONCE: usize = 32;
/// While calls come, the counters are written this often
const KEEP_MS: i64 = 60_000;
/// The joystick goes to a drone that is on when nobody has pressed anything for so long
const STILL_MS: i64 = 1000;
/// And a press in the first moment after that was meant for what was there before
const KEYS_MS: i64 = 800;

#[derive(Default)]
pub(crate) struct Calls {
    door: Option<UnixDatagram>,
    /// It could not be opened: not again before
    again: i64,
    looked: i64,
    is_free: bool,
    paired: Transmitters,
    kept_at: i64,
    offers: Offers,
    /// Nothing waited any more in that round: what comes after it is younger
    emptied: i64,
    shown: Shown,
    pub(crate) new: Option<NewKey>,
    leads: Leads,
    /// Where the joystick was before it went to a drone, and when that was
    moved: Option<(Focus, i64)>,
    /// OK counts from then on
    ok_from: i64,
    /// Of the last button, held ones too
    used_at: i64,
    /// The one that the joystick was on at the last button
    was_on: Option<Mark>,
}

/// Lent to the pages
pub(crate) struct Lent {
    pub(crate) shown: Shown,
    pub(crate) radios: Vec<u8>,
    pub(crate) new_key: Option<NewKey>,
}

fn open(places: &Places) -> io::Result<UnixDatagram> {
    let path = places.calls();
    match fs::remove_file(&path) {
        Err(why) if why.kind() != io::ErrorKind::NotFound => return Err(why),
        _ => {}
    }
    let door = UnixDatagram::bind(&path)?;
    fs::set_permissions(&path, Permissions::from_mode(0o600))?;
    door.set_nonblocking(true)?;
    Ok(door)
}

fn random() -> io::Result<Secret> {
    let mut all = [0; 32];
    File::open("/dev/urandom")?.read_exact(&mut all)?;
    Secret::new(all).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

impl Calls {
    /// What the linked drone calls itself
    pub(crate) fn own_name(&self) -> Option<OwnName> {
        self.shown.own
    }

    pub(crate) fn is_unread(&self) -> bool {
        self.paired.is_unread()
    }

    pub(crate) fn read_again(&mut self, places: &Places) {
        self.paired = Transmitters::load(&places.radios());
    }

    pub(crate) fn load(places: &Places) -> Self {
        Self { paired: Transmitters::load(&places.radios()), ..Self::default() }
    }

    pub(crate) fn lend(&self) -> Lent {
        Lent { shown: self.shown.clone(), radios: self.paired.numbers(), new_key: self.new.clone() }
    }

    /// Armed or not, as a radio calls it. `None`: no radio is paired
    pub(crate) fn arm(&self, now: i64, down: i64) -> Option<Word> {
        (!self.paired.numbers().is_empty()).then(|| self.offers.arm(now, down))
    }

    /// Also what was heard long ago while Home stood still: its counter counts, its time is now. Not that of a "disarmed": Linux keeps
    /// only some, and refuses the newer ones, so an "armed" may be lost behind it. It is taken for as old as it may be
    fn listen(&mut self, now: i64) {
        let Some(door) = &self.door else { return };
        let mut bytes = [0; DATAGRAM];
        for _ in 0..AT_ONCE {
            match door.recv(&mut bytes) {
                Ok(n) => self.offers.hear(&bytes[..n], &mut self.paired, now, self.emptied),
                Err(why) if why.kind() == io::ErrorKind::Interrupted => {}
                Err(why) => {
                    if why.kind() == io::ErrorKind::WouldBlock {
                        self.emptied = now;
                    }
                    return;
                }
            }
        }
    }

    /// After an error it is tried again a minute later; what is in memory still counts
    fn keep_counters(&mut self, places: &Places, now: i64) {
        self.kept_at = now;
        if self.paired.is_unsaved() {
            if let Err(why) = self.paired.store(&places.radios()) {
                tg::log('W', &format!("the radios' counters are not saved: {why}"));
            }
        }
    }

    pub(crate) fn close(&mut self, places: &Places, now: i64) {
        if self.door.take().is_some() {
            let _ = fs::remove_file(places.calls());
            self.offers.closed();
            self.keep_counters(places, now);
        }
    }
}

impl App {
    /// Nothing stands against offering a drone, and the user wants it
    fn may_offer(&mut self) -> bool {
        // who has the Backpack on wants what it says: no second switch
        if !self.core.now.runs(BACKPACK) || self.has_radio() || self.says_armed() {
            self.calls.looked = i64::MIN / 2;
            return false;
        }
        if self.now - self.calls.looked >= GROUND_MS {
            self.calls.looked = self.now;
            self.calls.is_free = self.turn(|r, _, t, _| r.surely_nobody(t)).is_some_and(|(is_free, _)| is_free);
        }
        self.calls.is_free
    }

    /// A receiver runs: a radio can say whether its aircraft is armed (armed.rs)
    fn wants_arming(&self) -> bool {
        let runs = self.receive.doing == Doing::Running && self.receive.receives();
        self.core.now.runs(BACKPACK) && runs
    }

    /// Whether it is on the first page, as Home::drone says, without lending a whole Home in every round
    pub(crate) fn is_shown(&self, craft: &Craft) -> bool {
        self.receive.runs(craft) || engine_for(&|engine| self.parts.installed(engine), craft.source).is_some()
    }

    /// For "Add drone": what is received may say its own name
    fn wants_names(&self) -> bool {
        self.core.now.runs(BACKPACK) && self.receive.doing == Doing::Running && self.receive.receives()
    }

    pub(crate) fn calls_tick(&mut self) {
        if self.place != Place::RadioKey {
            self.calls.new = None;
        }
        let offers = self.may_offer();
        if !offers && !self.wants_arming() && !self.wants_names() {
            self.calls.close(&self.places, self.now);
        } else if self.calls.door.is_none() && self.now >= self.calls.again {
            match open(&self.places) {
                Ok(door) => (self.calls.door, self.calls.kept_at) = (Some(door), self.now),
                Err(why) => {
                    tg::log('W', &format!("no radio can be heard: {why}"));
                    self.calls.again = self.now + KEEP_MS;
                }
            }
        }
        self.calls.listen(self.now);
        if !offers {
            self.calls.offers.forget();
        }
        if self.now - self.calls.kept_at >= KEEP_MS {
            self.calls.keep_counters(&self.places, self.now);
        }
        // nothing is offered that is not on the first page
        let shown = self.calls.offers.shown(&self.fleet.crafts, &|c| self.is_shown(c), self.now);
        if shown != self.calls.shown {
            (self.calls.shown, self.dirty) = (shown, true);
        }
        self.look_where_the_user_went();
        // by name: a drone may have been moved in the list
        let crafts = &self.fleet.crafts;
        let on: Vec<_> = self.calls.shown.on.iter().filter_map(|i| crafts.get(*i)?.mark()).collect();
        self.calls.leads.see(&on, |mark| crafts.iter().any(|c| c.mark() == Some(*mark)), self.now);
        self.move_to_the_one_on();
    }

    /// The drone that the joystick is on
    fn mark_in_focus(&mut self) -> Option<Mark> {
        let (is_on_one, at) = (self.place == Place::Home && self.focus.line == Line::Craft && self.focus.lifted.is_none(), self.focus.at);
        if !is_on_one {
            return None;
        }
        self.with_home(|h| h.drone(*h.drones().get(at)?)?.mark())
    }

    fn look_where_the_user_went(&mut self) {
        let Some(was) = self.calls.was_on.take() else { return };
        if self.place == Place::Home && self.focus.lifted.is_none() && self.mark_in_focus() != Some(was) {
            self.calls.leads.left(&was, self.now);
        }
    }

    /// Then one press starts it. Only while nobody uses the joystick, and once for each that comes on (leads.rs)
    fn move_to_the_one_on(&mut self) {
        let is_calm = (self.screen.is_some() || !self.places.hides)
            && self.place == Place::Home
            && !self.is_covered_page()
            && self.pressed.is_none()
            && self.now - self.key_at.max(self.calls.used_at) >= STILL_MS;
        let Some(mark) = self.calls.leads.next(self.now).filter(|_| is_calm) else { return };
        self.calls.leads.done(self.now);
        let focus = self.focus;
        if let Some(to) = self.with_home(|h| first::to_the_one_on(h, focus, mark)) {
            (self.focus, self.calls.moved, self.calls.ok_from, self.dirty) = (to, Some((focus, self.now)), self.now + KEYS_MS, true);
        }
    }

    // ---- the radios' keys ----

    pub(crate) fn make_key(&mut self, radio: u8) {
        if let Some(why) = self.with_home(transmitter_pages::is_watched) {
            return self.say(why);
        }
        match random() {
            Ok(secret) => {
                self.calls.new = Some(NewKey { radio, secret });
                self.enter(Place::RadioKey, radio.into());
            }
            Err(why) => {
                tg::log('E', &format!("no random numbers for a key: {why}"));
                self.say("Key not created");
            }
        }
    }

    /// Whether they are saved. If not, the ones before stay
    fn keep_radios(&mut self, mut paired: Transmitters, changed: u8) -> bool {
        self.dirty = true;
        if let Err(why) = paired.store(&self.places.radios()) {
            tg::log('E', &format!("the radios are not saved: {why}"));
            let said = self.why_not_saved(Kept::Radios, &why);
            self.say(said);
            return false;
        }
        self.calls.paired = paired;
        self.calls.offers.without(changed);
        true
    }

    pub(crate) fn keep_key(&mut self) {
        let Some(NewKey { radio, secret }) = self.calls.new.clone() else { return };
        if self.keep_radios(self.calls.paired.with(radio, secret), radio) {
            self.leave();
            self.say(format!("Radio {radio} paired"));
        }
    }

    pub(crate) fn drop_radio(&mut self, radio: u8) {
        if self.keep_radios(self.calls.paired.without(radio), radio) {
            self.leave(); // the question
            self.leave(); // and its page
            self.say(format!("Radio {radio} deleted"));
        }
    }

    /// Every button, before it does something. Whether it is dropped: the tile in focus is not the one that the user saw when pressing.
    /// Another button than OK in that moment goes from where the user was, not from where the joystick went; and OK waits once more,
    /// as nobody knows which of both tiles the user had seen
    pub(crate) fn came_too_soon(&mut self, pressed: Key) -> bool {
        self.calls.used_at = self.now;
        let moved = self.calls.moved.take();
        if self.place != Place::Home || self.is_covered_page() {
            return false;
        }
        self.calls.leads.done(self.now);
        if pressed == Key::Ok {
            self.calls.moved = moved;
            return self.now < self.calls.ok_from;
        }
        self.calls.was_on = self.calls.was_on.or_else(|| self.mark_in_focus());
        if let Some((before, _)) = moved.filter(|(_, at)| self.now - at < KEYS_MS) {
            (self.focus, self.calls.ok_from) = (before, self.now + KEYS_MS);
        }
        false
    }
}
