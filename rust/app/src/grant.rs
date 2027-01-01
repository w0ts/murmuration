//! What a page wants is done here.

use home_pages::afresh::File;
use home_pages::behind::ROOM;
use home_pages::channels::Source;
use home_pages::field::{find, Kind};
use home_pages::first::{Focus, Line};
use home_pages::fleet::{Craft, Fleet};
use home_pages::home::{Place, Typed, Wish};
use home_pages::keyboard::Typing;
use home_pages::region::{self, Here, Zone};
use home_pages::services::{BROWSER, GOGGLES, NETWORK};
use home_pages::web::PASSWORD;
use home_pages::{aircraft, first, recordings};
use home_ui::tg;

use crate::receiver::pairs_on;
use crate::web_slides::Kept;
use crate::{remote, App, On, Pressed, NOT_SAVED};

/// The longest text of a setting, in bytes
const TEXT: usize = 127;
/// Aircraft on the first page
const SHOWN: usize = 4;

/// What is said when the press for it came in one with a push of the joystick: a recording would go for good, now or
/// later as the oldest one
pub(crate) fn slipped(wish: &Wish) -> Option<&'static str> {
    match wish {
        Wish::Card(recordings::Wish::Delete(_)) => Some("Not deleted: press again"),
        Wish::Clear(true) => Some("Not changed: press again"),
        _ => None,
    }
}

impl App {
    pub(crate) fn grant_all(&mut self, wishes: Vec<Wish>) {
        wishes.into_iter().for_each(|wish| self.grant(wish));
    }

    pub(crate) fn grant(&mut self, wish: Wish) {
        if self.remote_asks_again(&wish) {
            return;
        }
        match wish {
            Wish::Go(place, sel) => self.go(place, sel),
            Wish::Enter(place, at) => self.enter(place, at),
            Wish::Leave => self.leave(),
            Wish::Section(place, at) => self.section(place, at),
            Wish::Settings => self.open_settings(),
            Wish::About(at) => {
                self.at = at;
                self.open_nth(at);
            }
            Wish::First => (self.focus.at, self.focus.first) = (0, 0),
            Wish::HomeAt(craft) => self.home_at(&craft),
            Wish::Say(what) => self.say(what),
            Wish::Quiet => self.notice.clear(),
            Wish::Redraw => self.dirty = true,
            Wish::Warn(what) => tg::log('W', &what),
            Wish::Keep(_) if self.place == Place::Picture && self.is_of_a_guest() => self.say(remote::LOGIN),
            Wish::Keep(fleet) => self.keep(*fleet),
            Wish::KeepOsd(set) => self.keep_osd(*set),
            Wish::Tones(tones) => {
                (self.bar.tones, self.dirty) = (tones, true);
                self.keeps(Kept::Tones);
            }
            Wish::OwnLook(look) => {
                (self.bar.own, self.dirty) = (look, true);
                self.keeps(Kept::Look);
            }
            Wish::Remember(fleet) => self.fleet = *fleet,
            Wish::Afresh(file) => self.start_afresh(file),
            Wish::Edit(i) => self.craft = Some(i),
            Wish::Draft(craft) => self.draft = Some(*craft),
            Wish::TakePhoto => self.take_photo(),
            Wish::Called(name) => self.receive.running = Craft { name, ..self.receive.running.clone() },
            Wish::Type { typed, .. } if self.is_for_login(typed) => self.say(remote::LOGIN),
            Wish::Type { title, text, key, most, typed } => {
                let is_login = typed == Typed::Password;
                let (plain, secret) = (matches!(typed, Typed::Goggles | Typed::User), is_login || self.is_secret_field(typed, &key));
                let least = if is_login { PASSWORD } else { 0 };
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
            // whatever row it is, a browser writes no faster than a hand
            Wish::Set(part, all) if self.web.browser.acts => all.iter().for_each(|(key, value)| self.web_moves(part, key, value)),
            // the switch on Home goes on and off with one press: while the camera waits for an answer, that press asks
            Wish::Set(_, all) if self.place == Place::Home && self.wants_room() && all.iter().any(|(key, _)| key == ROOM) && self.asks_for_camera() => {}
            Wish::Set(part, all) => {
                let is_camera = all.iter().any(|(key, value)| key == ROOM && value == "on");
                let saved = all.into_iter().all(|(key, value)| self.set(part, &key, &value));
                self.say_when_not_saved(saved);
                if is_camera && saved {
                    self.asks_for_camera();
                }
            }
            Wish::Region(_) if self.is_of_a_guest() => self.say(remote::LOGIN),
            Wish::Region(zone) => {
                if let Err(why) = self.choose_region(zone) {
                    self.say(why);
                }
            }
            Wish::OpenPart(i) => self.open_part(i),
            Wish::Plugin(..) if self.is_of_a_guest() => self.say(remote::LOGIN),
            Wish::Plugin(id, on) => {
                let done = self.plugins.switch(&id, on);
                self.look_at_plugins();
                if let Err(why) = done {
                    self.say(why);
                }
            }
            Wish::MakeKey(radio) => self.make_key(radio),
            Wish::KeepKey => self.keep_key(),
            Wish::DropRadio(radio) => self.drop_radio(radio),
            Wish::Program(part, entry) => self.open_program(part, entry),
            Wish::Press(part, entry) => self.press(part, entry),
            Wish::Ask { what, a, b } => self.ask(what, &a, &b),
            Wish::Display(kind, up) => self.set_display(kind, up),
            Wish::View(view) => self.set_view(&view),
            Wish::TopPanel => self.open_top(),
            Wish::Uncover(row) => self.uncover(row),
            Wish::Unwatch(row) => self.ask_of(Some(BROWSER), "press", &row, ""),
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

    /// The drone on the receiver that runs is surely armed: "Stop Analog?" comes first. Whether it did
    fn asks_to_leave(&mut self, wish: &Wish) -> bool {
        let craft = match wish {
            Wish::Start(craft) => craft.clone(),
            Wish::Pair => pairs_on(),
            _ => Craft { source: Source::Dji, ..Craft::default() },
        };
        self.look_at_backpack();
        let asks = self.act(|r, _, t, _| r.asks_to_leave(t, &craft, wish.clone())) == Some(true);
        self.receive.page_asks |= asks && self.is_of_the_known();
        asks
    }

    /// Nothing is asked any more about the receiver that runs
    pub(crate) fn start_chosen(&mut self, wish: Wish) {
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
            Wish::Pair => self.pair(),
            _ => {}
        }
    }

    fn grant_receiver(&mut self, wish: Wish) {
        match wish {
            Wish::Start(_) | Wish::DjiLegacy | Wish::Pair => {
                if !self.asks_to_leave(&wish) {
                    self.start_chosen(wish);
                }
            }
            Wish::StartAgain => {
                // once: when that is refused, Back leads out
                let craft = self.receive.back.take().unwrap_or_default();
                self.start(craft);
            }
            Wish::ScanFirst(craft) => {
                self.grant(Wish::Channels(craft.source));
                self.receive.back = matches!(self.place, Place::Channel | Place::Ground).then_some(craft);
            }
            Wish::Tune(craft) => {
                self.act(|r, _, t, _| r.change(t, craft));
            }
            Wish::Scan(source) => {
                self.act(|r, _, t, _| r.scan(t, source));
            }
            Wish::Look => {
                self.act(|r, s, t, busy| s.look(r, t, busy));
            }
            Wish::EndLink(losses) => self.dji_off_begins(losses),
            // start() asks again; but the page of the channels would scan first
            Wish::Channels(source) => match self.fault(source) {
                Some(why) => self.say(why),
                None => {
                    (self.craft, self.receiver) = (None, source);
                    self.go(Place::Channel, -1);
                    self.grant(Wish::Scan(source));
                }
            },
            Wish::PressTile => self.pressed = self.tile_in_focus().map(|tile| Pressed { on: On::Tile(tile), at: self.now, seen: self.now }),
            Wish::Lift(number) => {
                let mut focus = self.focus;
                self.with_home(|h| first::lift(h, &mut focus, number));
                self.focus = focus;
            }
            Wish::Receiver(source) => (self.craft, self.receiver) = (None, source),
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
                    (self.base, self.root) = (self.trail.len(), None);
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
                self.act(|r, _, t, _| r.vouched(t, asked));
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
                // not by its place in the list: the one that was asked about
                recordings::Wish::Delete(_) => {
                    let is_on_home = self.is_open_on_home();
                    let (say, is_left) = self.delete_open();
                    self.leave(); // the question
                    if is_left {
                        self.leave(); // and the recording's own page
                    }
                    if is_left && is_on_home && self.place == Place::Home {
                        self.home_on_a_neighbour();
                    }
                    self.say(say);
                }
            },
            other => tg::log('E', &format!("nobody does this: {other:?}")),
        }
    }

    /// DJI's drone, or one of ours: surely
    pub(crate) fn is_any_armed(&self) -> bool {
        self.receive.any_armed(self.now) || self.says_armed() || self.receive.dji.armed == Some(true)
    }

    fn delete_open(&mut self) -> (String, bool) {
        if self.is_any_armed() {
            return ("Not deleted: drone armed".into(), false);
        }
        let r = &mut self.recordings;
        let previews = r.album.as_ref().map_or(std::path::Path::new(""), |a| a.folder());
        let making = r.making.goes_on().then_some(&*r.making.of);
        recordings::delete(&recordings::Of { folder: &self.places.card, previews, making }, r.open.as_ref(), &mut r.favourites)
    }

    // ---- the aircraft ----

    /// The list as it is from now on
    /// The strip reads it from there (strip.rs)
    /// Where it is changed, for the log
    pub(crate) fn by(&self) -> &'static str {
        if self.web.browser.acts {
            "web page"
        } else if self.remote.acts(self.now) {
            "web page, remote control"
        } else {
            "goggles' buttons"
        }
    }

    pub(crate) fn keep(&mut self, fleet: Fleet) {
        self.keep_by(fleet, self.by());
    }

    /// `by`: where it was changed, for the log
    pub(crate) fn keep_by(&mut self, fleet: Fleet, by: &str) {
        if fleet.resume != self.fleet.resume {
            tg::log('I', &format!("Auto-start last receiver: {} ({by})", if fleet.resume { "on" } else { "off" }));
        }
        if self.fleet.is_unread() && fleet.crafts != self.fleet.crafts {
            // nobody knows which ones there are: a new one would be gone as soon as the list can be read
            let said = self.why_not_saved(File::Drones, &std::io::ErrorKind::InvalidData.into());
            return self.say(said);
        }
        self.renamed(&fleet);
        self.files.highest = self.files.highest.max(self.fleet.highest());
        self.fleet = fleet.numbered_after(self.files.highest);
        self.dirty = true;
        self.keeps(Kept::Fleet);
    }

    /// The first page, on what was stopped for a recording: one press starts it again; one that is not in the list has only its
    /// receiver
    fn home_at(&mut self, craft: &Craft) {
        let is = |c: &Craft| (c.source, &c.channel, &c.name) == (craft.source, &craft.channel, &craft.name);
        let focus = match self.with_home(|h| h.drones().into_iter().position(|i| h.drone(i).is_some_and(is))) {
            Some(at) => Focus { line: Line::Craft, at, first: (at + 1).saturating_sub(SHOWN), lifted: None },
            None => match self.with_home(|h| h.receivers().iter().position(|s| *s == craft.source)) {
                Some(at) => Focus { line: Line::Receiver, at, ..Focus::default() },
                // hidden, and it runs no more: the newest recording, and not the tile of another one
                None => Focus { line: Line::Clip, at: 1, ..Focus::default() },
            },
        };
        self.go(Place::Home, 0);
        // only now: the look at the card keeps the joystick on the recording that was the newest until then
        self.focus = focus;
    }

    /// A Wi-Fi password and its like: hidden while it is typed, and not in the picture that goes to others
    fn is_secret_field(&self, typed: Typed, key: &str) -> bool {
        let fields = match typed {
            Typed::Service => self.core.now.list.get(self.at).map(|s| &s.fields),
            Typed::Part(part) => self.parts.list.get(part).map(|p| &p.fields),
            _ => None,
        };
        fields.and_then(|f| find(f, key)).is_some_and(|f| f.kind == Kind::Secret)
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
            Some((Typed::Part(part), key)) => {
                let saved = self.set(part, &key, &text);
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
        if let Some(what) = self.held_by_fpvos(part, key) {
            return self.choose_held(what, value);
        }
        let Some(p) = self.parts.list.get_mut(part) else { return false };
        let saved = p.set(key, value).inspect_err(|why| tg::log('E', &format!("cannot save {} {key}: {why}", p.id))).is_ok();
        if saved {
            self.band_pressed(part, key);
        }
        saved
    }

    /// Whose rules count for fpvOS's air unit. The receiver reads it as it starts: one that runs keeps the rules that it has
    fn choose_region(&mut self, zone: Option<Zone>) -> Result<(), &'static str> {
        let done = region::choose(&tg::path(region::CHOSEN), zone);
        self.parts.list.iter_mut().filter(|p| p.region.is_some()).for_each(|p| p.look_at_settings());
        self.dirty = true;
        let by = self.by();
        match done {
            Ok(()) => tg::log('I', &format!("fpvOS region: {} ({by})", zone.map_or("DJI region file", Zone::name))),
            Err(why) => {
                let now = self.parts.find("fpvos").and_then(|p| p.region.as_ref()).map_or("unknown", Here::counts);
                tg::log('E', &format!("cannot save fpvOS region, now {now}: {why}"));
                return Err(NOT_SAVED);
            }
        }
        Ok(())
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

    pub(crate) fn ask_of(&mut self, id: Option<&str>, what: &str, a: &str, b: &str) {
        if !id.is_some_and(|id| self.core.ask(what, id, a, b).is_ok()) {
            self.say("Failed: no response");
        }
    }
}
