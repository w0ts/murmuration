//! What a page wants is done here.

use home_pages::channels::Source;
use home_pages::first::{Focus, Line};
use home_pages::fleet::{Craft, Fleet};
use home_pages::home::{Place, Typed, Wish};
use home_pages::keyboard::Typing;
use home_pages::osd_set::OsdSet;
use home_pages::services::{GOGGLES, NETWORK};
use home_pages::{aircraft, first, recordings};
use home_ui::tg;

use crate::remote::NOT_HERE;
use crate::{App, Pressed, NOT_SAVED};

/// The longest text of a setting, in bytes
const TEXT: usize = 127;
/// The shortest password that the core takes
pub(crate) const PASSWORD: usize = 8;
/// Aircraft on the first page
const SHOWN: usize = 4;

impl App {
    pub(crate) fn grant_all(&mut self, wishes: Vec<Wish>) {
        wishes.into_iter().for_each(|wish| self.grant(wish));
    }

    pub(crate) fn grant(&mut self, wish: Wish) {
        if !self.remote_may(&wish) {
            return self.say(NOT_HERE);
        }
        match wish {
            Wish::Go(place, sel) => self.go(place, sel),
            Wish::Enter(place, at) => self.enter(place, at),
            Wish::Leave => self.leave(),
            Wish::Section(place, at) => self.section(place, at),
            Wish::Settings => self.open_settings(),
            Wish::About(at) => self.at = at,
            Wish::First => (self.focus.at, self.focus.first) = (0, 0),
            Wish::HomeAt(craft) => self.home_at(&craft),
            Wish::Say(what) => self.say(what),
            Wish::Quiet => self.notice.clear(),
            Wish::Redraw => self.dirty = true,
            Wish::Warn(what) => tg::log('W', &what),
            Wish::Keep(fleet) => self.keep(*fleet),
            Wish::KeepOsd(set) => self.keep_osd(*set),
            Wish::Tones(tones) => {
                (self.bar.tones, self.dirty) = (tones, true);
                let saved = tones.store(&self.places.root).is_ok();
                self.say_when_not_saved(saved);
            }
            Wish::OwnLook(look) => {
                (self.bar.own, self.dirty) = (look, true);
                let saved = look.store(&self.places.root).is_ok();
                self.say_when_not_saved(saved);
            }
            Wish::Remember(fleet) => self.fleet = *fleet,
            Wish::Edit(i) => self.craft = Some(i),
            Wish::Draft(craft) => self.draft = Some(*craft),
            Wish::Called(name) => self.receive.running = Craft { name, ..self.receive.running.clone() },
            Wish::TakePhoto => self.take_photo(),
            Wish::Type { title, text, key, most, typed } => {
                let (plain, secret) = (matches!(typed, Typed::Goggles | Typed::User), typed == Typed::Password);
                let least = if secret { PASSWORD } else { 0 };
                self.typing = Typing { title, text, setting: !key.is_empty(), plain, secret, least, most: most.min(TEXT), ..Typing::default() };
                self.typed = Some((typed, key));
                self.enter(Place::Name, self.at);
            }
            Wish::Power(what) => self.ask_power(what),
            Wish::PowerYes(what) => self.power(what),
            _ => self.grant_part(wish),
        }
    }

    /// Of the parts, the services and the logs
    fn grant_part(&mut self, wish: Wish) {
        match wish {
            Wish::Set(part, all) => {
                let saved = all.into_iter().all(|(key, value)| self.set(part, &key, &value));
                self.say_when_not_saved(saved);
            }
            Wish::OpenPart(i) => self.open_part(i),
            Wish::MakeKey(radio) => self.make_key(radio),
            Wish::KeepKey => self.keep_key(),
            Wish::DropRadio(radio) => self.drop_radio(radio),
            Wish::Program(part, entry) => self.open_program(part, entry),
            Wish::Press(part, entry) => self.press(part, entry),
            Wish::Ask { what, a, b } => self.ask(what, &a, &b),
            Wish::Service(id) => {
                if !self.open_service(id) {
                    self.say("Not available");
                }
            }
            Wish::ShowLog(log) => {
                self.log = log;
                self.load_log();
            }
            Wish::OpenLog { part, level } => {
                self.show_log(&part, level);
                self.enter(Place::Logs, 0);
            }
            _ => self.grant_receiver(wish),
        }
    }

    fn grant_receiver(&mut self, wish: Wish) {
        match wish {
            Wish::Start(craft) => {
                if craft.source == Source::Dji {
                    self.choose_dji(true);
                }
                self.start(craft);
            }
            Wish::DjiLegacy => {
                self.choose_dji(false);
                self.start(Craft { source: Source::Dji, ..Craft::default() });
            }
            Wish::StartAgain => self.start(self.receive.back.clone().unwrap_or_default()),
            Wish::Pair => self.pair(),
            Wish::Tune(craft) => {
                self.act(|r, _, t, _| r.change(t, craft));
            }
            Wish::Scan(source) => {
                self.act(|r, _, t, _| r.scan(t, source));
            }
            Wish::ScanPicture => {
                self.act(|r, _, t, _| r.scan_picture(t));
            }
            Wish::Look => {
                self.act(|r, s, t, busy| s.look(r, t, busy));
            }
            // start() asks again; but the page of the channels would scan first
            Wish::Channels(source) => match self.fault(source) {
                Some(why) => self.say(why),
                None => {
                    (self.craft, self.receiver) = (None, source);
                    self.go(Place::Channel, -1);
                    self.grant(Wish::Scan(source));
                }
            },
            Wish::PressTile => self.pressed = self.tile_in_focus().map(|tile| Pressed { tile, at: self.now, seen: self.now }),
            Wish::Lift(number) => {
                let mut focus = self.focus;
                self.with_home(|h| first::lift(h, &mut focus, number));
                self.focus = focus;
            }
            Wish::Receiver(source) => (self.craft, self.receiver) = (None, source),
            Wish::Heard => self.heard_at = self.now,
            Wish::ShowPicture => self.backs.held_at = None,
            Wish::StopToPlay(place, sel) => {
                // refused, and it says why
                if !self.stop() && self.place != Place::Ground {
                    self.go(place, sel);
                }
            }
            Wish::Adjust(key, value) => {
                let part = self.receivers_part().map(|p| p.id.clone()).and_then(|id| self.parts.place(&id));
                if !part.is_some_and(|i| self.set(i, &key, &value)) {
                    self.bar.say(NOT_SAVED);
                    self.dirty = true;
                }
            }
            Wish::More => {
                if let Some(i) = self.receivers_part().map(|p| p.id.clone()).and_then(|id| self.parts.place(&id)) {
                    // its Back is the panel
                    self.trail.clear();
                    self.open_part(i);
                    self.base = self.trail.len();
                }
            }
            Wish::BarSay(what) => {
                self.bar.say(what);
                self.dirty = true;
            }
            _ => self.grant_recording(wish),
        }
    }

    fn grant_recording(&mut self, wish: Wish) {
        match wish {
            Wish::LookAtCard => self.look_at_card(),
            Wish::Clear(on) => self.set_clears(on),
            Wish::CardOverUsb(to) => self.card_over_usb(to),
            Wish::Replay => self.play(0, true),
            Wish::Make => self.make(),
            Wish::PlayOn => {
                let wishes = self.playing(true, |play, a| play.ground_first(a));
                self.grant_all(wishes);
            }
            Wish::Disarmed(asked) => {
                self.act(|r, _, t, _| r.disarmed(t, asked));
            }
            Wish::LeavePlayer => {
                let (place, sel) = self.play.from();
                self.go(place, sel);
            }
            Wish::Card(wish) => match wish {
                recordings::Wish::Play(i) => self.play(i, false),
                recordings::Wish::Open(i) => self.enter(Place::Clip, i),
                recordings::Wish::AskDelete(i) => self.enter(Place::ClipDelete, i),
                recordings::Wish::Share => self.share(),
                recordings::Wish::Favourite(i) => self.turn_favourite(i),
                recordings::Wish::Leave => self.leave(),
                recordings::Wish::Make(_) => self.make_or_end(false),
                recordings::Wish::MakeBare(_) => self.make_or_end(true),
                recordings::Wish::Deleted { say, gone } => {
                    let clip = self.recordings.clips.list.get(self.at).cloned();
                    self.leave(); // the question
                    if gone {
                        if let Some(Err(why)) = clip.map(|c| self.recordings.favourites.forget(&c)) {
                            tg::log('W', &format!("the mark of a deleted favourite stays: {why}"));
                        }
                        self.leave(); // and the recording's own page
                    }
                    self.say(say);
                }
            },
            other => tg::log('E', &format!("nobody does this: {other:?}")),
        }
    }

    // ---- the aircraft ----

    /// The list as it is from now on
    /// The strip reads it from there (strip.rs)
    fn keep_osd(&mut self, set: OsdSet) {
        (self.osd, self.dirty) = (set, true);
        let saved = set.store(&self.places.osd()).is_ok();
        self.say_when_not_saved(saved);
    }

    pub(crate) fn keep(&mut self, fleet: Fleet) {
        let by = if self.remote.acts(self.now) { "web page, remote control" } else { "goggles' buttons" };
        self.keep_by(fleet, by);
    }

    /// `by`: where it was changed, for the log
    pub(crate) fn keep_by(&mut self, fleet: Fleet, by: &str) {
        if fleet.resume != self.fleet.resume {
            tg::log('I', &format!("Auto-start last receiver: {} ({by})", if fleet.resume { "on" } else { "off" }));
        }
        let photos = |f: &Fleet| f.crafts.iter().filter(|c| !c.picture.is_empty()).map(|c| c.picture.clone()).collect::<Vec<_>>();
        let changed = photos(&self.fleet) != photos(&fleet);
        self.fleet = fleet;
        self.dirty = true;
        let saved = self.fleet.store(&self.places.fleet()).is_ok();
        self.say_when_not_saved(saved);
        if saved && changed {
            if let Err(why) = self.photos.tidy(&self.fleet) {
                tg::log('W', &format!("an old photo of an aircraft stays: {why}"));
            }
        }
    }

    /// The first page, on what was stopped for a recording: one press starts it again; one that is not in the list has only its
    /// receiver
    fn home_at(&mut self, craft: &Craft) {
        let is = |c: &Craft| (c.source, &c.channel, &c.name) == (craft.source, &craft.channel, &craft.name);
        self.focus = match self.fleet.crafts.iter().position(is) {
            Some(at) => Focus { line: Line::Craft, at, first: (at + 1).saturating_sub(SHOWN), lifted: None },
            None => match self.with_home(|h| h.receivers().iter().position(|s| *s == craft.source)) {
                Some(at) => Focus { line: Line::Receiver, at, ..Focus::default() },
                // hidden, and it runs no more: the newest recording, and not the tile of another one
                None => Focus { line: Line::Clip, at: 1, ..Focus::default() },
            },
        };
        self.go(Place::Home, 0);
    }

    // ---- a text was typed ----

    pub(crate) fn keep_typed(&mut self) {
        let text = std::mem::take(&mut self.typing.text);
        match self.typed.take() {
            Some((Typed::Name, _)) if self.place == Place::Current => self.draft = self.draft.take().map(|c| Craft { name: String::new(), ..c }.called(&text)),
            Some((Typed::Name, _)) => {
                if let Some(fleet) = self.with_home(|h| aircraft::named(h, &text)) {
                    self.keep(fleet);
                }
            }
            Some((Typed::RadioName, _)) => {
                if let Some(fleet) = self.with_home(|h| aircraft::named_on_radio(h, &text)) {
                    self.keep(fleet);
                }
            }
            Some((Typed::Part, key)) => {
                let saved = self.set(self.at, &key, &text);
                self.say_when_not_saved(saved);
            }
            Some((Typed::Service, key)) => self.ask("set", &key, &text),
            Some((Typed::Goggles, key)) => self.ask_of(Some(NETWORK), "set", &key, &text),
            Some((Typed::User | Typed::Password, key)) => self.ask_of(Some(GOGGLES), "set", &key, &text),
            None => {}
        }
    }

    // ---- parts and services ----

    /// Whether it is saved
    pub(crate) fn set(&mut self, part: usize, key: &str, value: &str) -> bool {
        let Some(p) = self.parts.list.get_mut(part) else { return false };
        p.set(key, value).inspect_err(|why| tg::log('E', &format!("cannot save {} {key}: {why}", p.id))).is_ok()
    }

    fn press(&mut self, part: usize, entry: usize) {
        let Some(e) = self.parts.list.get_mut(part).and_then(|p| p.entries.get_mut(entry)) else { return };
        let asked = e.press(self.now).inspect_err(|why| tg::log('E', &format!("cannot ask for {}: {why}", e.id))).is_ok();
        self.say_when_not_saved(asked);
    }

    fn ask(&mut self, what: &str, a: &str, b: &str) {
        let id = self.core.now.list.get(self.at).map(|s| s.id.clone());
        self.ask_of(id.as_deref(), what, a, b);
    }

    fn ask_of(&mut self, id: Option<&str>, what: &str, a: &str, b: &str) {
        if !id.is_some_and(|id| self.core.ask(what, id, a, b).is_ok()) {
            self.say("Failed: no response");
        }
    }
}
