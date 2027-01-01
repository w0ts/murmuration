//! The recordings: what is on the card, playing one, and making a video of a lossless one.

use std::io;
use std::mem::take;
use std::ops::Range;
use std::path::Path;

use home_pages::clips::{self, Clips};
use home_pages::first;
use home_pages::gallery::{self, Gallery};
use home_pages::home::{Ground, Place};
use home_pages::making::{End, Told};
use home_pages::movie::{Movie, State};
use home_pages::play::{Around, Play};
use home_pages::player::Is;
use home_pages::previews::{self, Album, Quiet};
use home_pages::readings::heat;
use home_pages::recorded_by::HERE_MS;
use home_pages::recorder::card_free;
use home_pages::recordings::MISSING;
use home_pages::scan::cut;
use home_pages::services::Tone;
use home_pages::storage::{self, Room};
use home_pages::{cable_card, lease, slot};
use home_radio::Phase;
use home_ui::{tg, Canvas, Key};

use crate::card_look::{is_grown, known, missing, Look, Looking};
use crate::picture::row;
use crate::press::filled;
use crate::receiver::wall;
use crate::web::{Reads, READ_AT_ONCE};
use crate::{App, Recordings};

/// The joystick is held so long: not a press any more
pub(crate) const HELD_MS: i64 = 500;
/// The month is shown so long after the page has moved
const MONTH_MS: i64 = 900;
/// On the first page they are only made so long after the last key
const CALM_MS: i64 = 10_000;
/// Small pictures are only made while so much is free
const ROOM_BYTES: f64 = 200e6;
/// A card that comes later, or a note that could not be written, is looked for again
const CARD_MS: i64 = 2000;
const SLOT_MS: i64 = 1000;
const WATCH_MS: i64 = 3000;
const ROOM_MS: i64 = 5000;
const SLOT_SOON_MS: i64 = 200;
/// Checking and opening a large card
const TAKES_BACK_MS: i64 = 20_000;
/// The page asks again and again while the card is about to come
const WEB_WANTS_MS: i64 = 5000;
const NO_CARD: &str = slot::STAYS_AWAY;
/// DJI's UI may be busy for a moment: only then nobody knows about an aircraft
const UNKNOWN_MS: i64 = 1500;

fn say_when_not_noted(noted: io::Result<()>) {
    if let Err(why) = noted {
        tg::log('W', &format!("not noted who recorded what: {why}"));
    }
}

impl Recordings {
    /// What is known of the nth; reads it when it was not read yet
    pub(crate) fn movie(&self, card: &Path, i: usize) -> Movie {
        let Some(clip) = self.clips.list.get(i) else { return Movie::default() };
        let mut movies = self.movies.borrow_mut();
        if movies[i].state == State::Unknown {
            movies[i] = clip.movie(card);
        }
        movies[i].clone()
    }
}

impl App {
    // ---- the gallery ----

    fn gallery(&self) -> Gallery {
        Gallery::new(&self.recordings.clips.list, wall())
    }

    pub(crate) fn draw_gallery(&mut self, c: &mut impl Canvas) {
        let (g, sel, on_setting) = (self.gallery(), row(self.sel), self.sel == gallery::SETTING);
        let shown = &mut self.recordings.shown;
        shown.scroll = g.follow(sel, shown.scroll);
        shown.seen = g.seen(shown.scroll);
        let (scroll, moves, holds, notice) = (shown.scroll, shown.moved_at.is_some(), self.lets_go[1].is_told(), self.notice.clone());
        let at = self.recordings.shown.pressed_at;
        let (held, trouble) = (at.map(|_| filled(at, self.now, holds)), self.recordings.slot_trouble);
        self.with_home(|h| gallery::draw(c, h, &g, gallery::View { sel, scroll, moves, holds, held, on_setting, notice: &notice, trouble }));
    }

    pub(crate) fn gallery_key(&mut self, key: Key) {
        self.notice.clear();
        let before = self.recordings.shown.pressed_at.take();
        if self.sel == gallery::SETTING && !matches!(key, Key::Back) {
            if key == Key::Down {
                self.sel = 0;
            }
            let wishes = self.with_home(|h| gallery::setting_key(h, key));
            return self.grant_all(wishes);
        }
        if key == Key::Ok && !self.recordings.slot_trouble.is_empty() {
            (self.recordings.slot_trouble, self.recordings.slot_tried, self.dirty) = ("", false, true);
            return self.use_card();
        }
        if key == Key::Ok {
            // where it is not told that it is let go: a second press in place of a long one
            if before.is_some() && !self.lets_go[1].is_told() {
                return self.open_pressed(true);
            }
            self.recordings.shown.pressed_at = Some(self.now);
        }
        if key == Key::Back {
            return self.leave();
        }
        let g = self.gallery();
        let to = g.step(row(self.sel).min(self.recordings.clips.list.len().saturating_sub(1)), key);
        // from the first line up; held, it stops on the pictures (gallery_goes_on)
        let is_up = key == Key::Up && (g.is_empty() || to == row(self.sel));
        self.sel = if is_up { gallery::SETTING } else { to as i32 };
        let shown = &mut self.recordings.shown;
        let scroll = g.follow(to, shown.scroll);
        if scroll != shown.scroll {
            (shown.scroll, shown.moved_at) = (scroll, Some(self.now));
        }
    }

    pub(crate) fn gallery_goes_on(&self, key: Key) -> bool {
        let sel = row(self.sel);
        self.sel != gallery::SETTING && self.gallery().step(sel, key) != sel
    }

    fn open_pressed(&mut self, long: bool) {
        let wish = gallery::open(self.recordings.clips.list.len(), row(self.sel), long);
        self.grant_all(wish.into_iter().collect());
    }

    /// Let go it plays; held it opens its page. `held`: the joystick is still pressed
    pub(crate) fn press_tick(&mut self, held: bool) {
        self.crop_tick(held);
        let shown = &mut self.recordings.shown;
        if shown.moved_at.is_some_and(|at| self.now - at >= MONTH_MS) {
            (shown.moved_at, self.dirty) = (None, true);
        }
        let Some(at) = shown.pressed_at else { return };
        let told = self.lets_go[1].is_told();
        if self.place == Place::Clips && (held || !told) && self.now - at < HELD_MS {
            self.dirty |= filled(Some(at), self.now, told) > 0;
            return;
        }
        shown.pressed_at = None;
        if self.place == Place::Clips {
            self.dirty = true;
            self.open_pressed(held && told);
        }
    }

    pub(crate) fn slot_now(&mut self) -> slot::State {
        self.slot.is_awaited = self.place == Place::Clips;
        self.recordings.slot = self.slot.look(self.now);
        self.recordings.slot
    }

    /// Somebody wants the card: the recordings are open here or in a browser. Or it stays in the goggles by the User's choice, and nothing
    /// that flies or receives is on: with the cable in at the start, vold may lend it before anybody here can say so
    fn wants_card(&self) -> bool {
        let r = &self.recordings;
        let from_the_web = r.web_wants.is_some_and(|at| self.now - at < WEB_WANTS_MS);
        self.place == Place::Clips || self.is_on_the_ground() && (from_the_web || self.place == Place::Home && !r.lends)
    }

    /// The card is wanted, and nobody has it: its owner is asked for it, once each time that the computer has let go of it. Only its owner
    /// may open it, and only while it is still like that
    fn use_card(&mut self) {
        let r = &self.recordings;
        if !self.wants_card() || r.slot.is != slot::Is::LetGo || r.slot_tried || self.slot_now().is != slot::Is::LetGo {
            return;
        }
        self.recordings.slot_tried = true;
        match slot::ask() {
            Ok(()) => self.recordings.slot_asked = Some(self.now),
            Err(why) => {
                tg::log('E', &format!("vold cannot be asked for the card: {why}"));
                (self.recordings.slot_trouble, self.dirty) = (NO_CARD, true);
            }
        }
    }

    fn card_is_awaited(&mut self, is: slot::Is) {
        if matches!(is, slot::Is::Ready | slot::Is::AtTheComputer | slot::Is::Missing | slot::Is::Shut) {
            // the next time it is let go it is asked for again
            (self.recordings.slot_tried, self.recordings.slot_trouble) = (false, "");
        }
        let Some(asked) = self.recordings.slot_asked else { return };
        let late = self.now - asked >= TAKES_BACK_MS;
        match is {
            slot::Is::Ready if self.recordings.lends => self.say("SD card on goggles. Replug USB to hand to computer"),
            // it stays here anyway, and came by itself
            slot::Is::Ready if self.place != Place::Clips => {}
            slot::Is::Ready => self.say("SD card on goggles"),
            slot::Is::AtTheComputer => {}
            // it is being checked or opened, or has got stuck, which is told soon
            slot::Is::Looks => return,
            _ if late => (self.recordings.slot_trouble, self.dirty) = (NO_CARD, true),
            _ => return,
        }
        self.recordings.slot_asked = None;
    }

    /// Asked for, and it did not come: whether a computer has had it since is watched on every page, or its next eject would count as the old one.
    /// Not in the air: it can wait
    fn is_owed(&self) -> bool {
        self.recordings.slot_tried && self.is_on_the_ground()
    }

    /// While somebody looks at a page that tells of the card. One that is ready now fills a list that was empty
    fn slot_tick(&mut self) {
        let is_told = matches!(self.place, Place::Home | Place::Clips | Place::Bar);
        if !(is_told || self.wants_card() || self.recordings.slot_asked.is_some() || self.is_owed()) || self.now < self.next.slot {
            return;
        }
        self.look_at_room_again();
        let was = self.recordings.slot;
        let is = self.slot_now();
        self.card_is_awaited(is.is);
        self.use_card();
        // often while a computer is about: a cable pulled and put in again must not be missed
        let soon = matches!(is.is, slot::Is::Looks | slot::Is::AtTheComputer | slot::Is::LetGo);
        self.next.slot = self.now + if soon { SLOT_SOON_MS } else { SLOT_MS };
        if is == was {
            return;
        }
        (self.dirty, self.bar.card_at) = (true, 0);
        // the computer may change what is on it: what was read counts no longer, and is read again when the card is back
        let is_told = !self.recordings.clips.list.is_empty();
        if is.is != slot::Is::Looks && is_told != (is.is == slot::Is::Ready) {
            self.look_at_card();
        }
    }

    /// Every few seconds, however often it is asked for
    pub(crate) fn look_at_room_again(&mut self) {
        if self.now >= self.next.room {
            self.look_at_room();
        }
    }

    fn look_at_room(&mut self) {
        self.next.room = self.now + ROOM_MS;
        let own = self.places.root.join("data");
        // one that is being made is not taken away: the next look comes soon
        let is_making = self.recordings.album.as_ref().is_some_and(Album::is_making);
        if storage::own_is_full(&own) && !is_making {
            match previews::give_up(&self.places.previews()) {
                Ok(0) => {}
                Ok(n) => tg::log('W', &format!("the goggles' storage is full: {n} small pictures are removed")),
                Err(why) => tg::log('W', &format!("the goggles' storage is full, and the small pictures stay: {why}")),
            }
        }
        let room = Room { card: self.card_room().map(|r| r.left as i64).or_else(|| card_free(&self.places.card)), own_full: storage::own_is_full(&own) };
        let lends = cable_card::lends();
        self.dirty |= std::mem::replace(&mut self.recordings.room, room) != room;
        self.dirty |= std::mem::replace(&mut self.recordings.lends, lends) != lends;
    }

    /// The card as it is now. What was read of the files stays, and so does the recording in focus
    pub(crate) fn look_at_card(&mut self) {
        self.slot_now();
        self.look_at_room();
        #[cfg(test)]
        crate::card_look::sleeps();
        let (now, r) = (clips::load(&self.places.card), &mut self.recordings);
        let was = &r.clips.list;
        if now.list.iter().any(|c| was.contains(c)) {
            r.gone.extend(missing(was, &now.list));
        } else {
            // none, or another card
            r.gone.clear();
            r.positions.forget();
        }
        let movies = now.list.iter().map(|c| known(was, &r.movies.borrow(), c, &self.places.card).unwrap_or_default()).collect();
        self.take_with_home(now, movies);
        self.note_who(true);
        self.find_open();
    }

    /// The joystick stays on its recording. When that is gone nothing plays that was not pressed
    fn take_list(&mut self, now: Clips, movies: Vec<Movie>) {
        if self.place == Place::Clips {
            let focus = usize::try_from(self.sel).ok().and_then(|sel| self.recordings.clips.list.get(sel)).map(|c| &c.name);
            let at = focus.and_then(|was| now.list.iter().position(|c| c.name == *was));
            self.sel = at.map_or(self.sel, |at| at as i32);
            if usize::try_from(self.sel).ok().and_then(|sel| now.list.get(sel)).map(|c| &c.name) != focus {
                (self.recordings.shown.pressed_at, self.dirty) = (None, true);
            }
        }
        let r = &mut self.recordings;
        if let Some(open) = r.open.as_mut() {
            if let Some(grown) = now.list.iter().find(|c| r.clips.list.iter().zip(&*r.movies.borrow()).any(|(was, m)| was == open && is_grown(was, m, c))) {
                *open = grown.clone();
            }
        }
        r.movies.replace(movies);
        r.clips = now;
        r.nth = r.nth.wrapping_add(1);
    }

    /// `reads`: also those that nobody has read yet
    fn note_who(&mut self, reads: bool) {
        let r = &mut self.recordings;
        let mut by = take(&mut r.by);
        let noted = by.collect(&r.clips.list, |i| if reads { r.movie(&self.places.card, i) } else { r.movies.borrow()[i].clone() });
        r.by = by;
        say_when_not_noted(noted);
    }

    /// A page of the nth, or the question before it is deleted, is opened
    pub(crate) fn open_nth(&mut self, i: usize) {
        self.recordings.open = self.recordings.clips.list.get(i).cloned();
    }

    /// The pages count in the list, and it is another one now: they stay with their recording. One that is gone has no place in it, and
    /// its pages are left; but not while a computer has the card, as it may come back
    fn find_open(&mut self) {
        let r = &self.recordings;
        self.play.find_again(&r.clips.list);
        let Some(open) = &r.open else { return };
        let of_one = |place| matches!(place, Place::Clip | Place::ClipDelete);
        let found = r.clips.list.iter().position(|c| c == open);
        let at = found.unwrap_or(r.clips.list.len());
        let (is_shown, is_asked) = (of_one(self.place), matches!(self.place, Place::Play | Place::PlayAsk) && of_one(self.play.from().0));
        if is_shown || is_asked {
            self.at = at;
        }
        self.trail.iter_mut().filter(|step| of_one(step.place)).for_each(|step| step.at = at);
        let is_card_here = r.slot.is == slot::Is::Ready || !r.clips.list.is_empty();
        if is_shown && found.is_none() && is_card_here {
            self.recordings.open = None;
            while self.trail.last().is_some_and(|step| of_one(step.place)) {
                self.trail.pop();
            }
            self.leave();
            self.say(MISSING);
        }
    }

    /// Also while Home is hidden. A page may be open on a recording: what it shows stays as it is
    pub(crate) fn turn_tick(&mut self) {
        let Some(who) = self.who_records() else { return say_when_not_noted(self.recordings.by.nobody(wall())) };
        if !self.recordings.by.is_new(&who) {
            self.recordings.by.goes_on(wall());
            if self.now >= self.next.here {
                self.next.here = self.now + HERE_MS;
                say_when_not_noted(self.recordings.by.is_here(wall()));
            }
            return;
        }
        if self.now < self.next.turn || card_free(&self.places.card).is_none() {
            return;
        }
        (self.next.turn, self.next.here) = (self.now + CARD_MS, self.now + HERE_MS);
        let (card, by) = (&self.places.card, &mut self.recordings.by);
        let list = clips::load(card).list;
        // what was recorded before it: it may be long until the list is opened
        let noted = by.collect(&list, |i| list[i].movie(card));
        say_when_not_noted(noted.and_then(|()| by.begins(who, &list, wall())));
    }

    /// The recordings that are on the screen
    fn seen(&self) -> Range<usize> {
        let n = self.recordings.clips.list.len();
        match self.place {
            Place::Clips => self.recordings.shown.seen.start.min(n)..self.recordings.shown.seen.end.min(n),
            Place::Home => 0..first::CLIPS_SHOWN.min(n),
            _ => 0..0,
        }
    }

    /// Whether anything needs the goggles more than the small pictures do
    pub(crate) fn quiet(&mut self) -> Quiet {
        // switched on it mostly waits for a PC, all day long
        let cast = self.core.find("screencast").is_some_and(|s| s.is_on() && s.tone == Tone::Good);
        Quiet {
            receiver: self.has_radio(),
            aircraft: self.ground_now() != Ground::Free,
            playing: self.recordings.making.goes_on() || self.play.player.is != Is::Off,
            sharing: cast || lease::is_held(),
            heat: heat(),
            full: tg::room(&self.places.root.join("data")).is_none_or(|r| r.left < ROOM_BYTES),
            keys: false,
        }
    }

    /// Also while the list is closed: a picture that is being made ends then
    fn previews_tick(&mut self) {
        let (seen, now) = (self.seen(), wall());
        let open = matches!(self.place, Place::Clips | Place::Home);
        // on the first page nobody waits for them
        let calm = self.place == Place::Clips || self.now - self.key_at >= CALM_MS;
        let album = self.recordings.album.get_or_insert_with(|| Album::new(self.places.previews()));
        let wants = open && album.wants(&self.recordings.clips.list[seen.clone()], self.now, now);
        let quiet = if wants { self.quiet() } else { Quiet::default() };
        let quiet = Quiet { keys: !calm, ..quiet };
        let r = &mut self.recordings;
        let seen = &r.clips.list[seen];
        let around = previews::Around { program: &self.play.program, card: &self.places.card, clips: seen, open, quiet, ms: self.now, now };
        self.dirty |= r.album.get_or_insert_with(|| Album::new(self.places.previews())).step(&around);
    }

    /// The page is there at once, the lengths follow one by one, then the pictures. Only of what is seen
    pub(crate) fn card_tick(&mut self) {
        self.slot_tick();
        self.previews_tick();
        self.found_tick();
        self.look_tick();
    }

    /// Those of which the page says whether they play
    fn told(&self) -> Range<usize> {
        match self.place {
            Place::Clip | Place::ClipDelete if self.at < self.recordings.clips.list.len() => self.at..self.at + 1,
            _ => self.seen(),
        }
    }

    /// A recording that is being made gets its length when it ends, and what somebody else has put on the card or taken away is seen: the
    /// web page, the share, a cable. The card is listed only while nothing receives and it is known that no drone is on, or when somebody
    /// asks for the recordings on the web page
    pub(crate) fn look_tick(&mut self) {
        if self.recordings.looking.is_some() || self.now < self.next.look {
            return;
        }
        let is = |i: &usize, of: &[State]| self.recordings.movies.borrow().get(*i).is_some_and(|m| of.contains(&m.state));
        let is_due = self.now >= self.next.ended;
        let again: Vec<_> = self.told().filter(|i| is_due && is(i, &[State::Recording, State::Broken])).collect();
        let web = self.web.wants_look;
        let reads = web == Some(Reads::Files);
        let all = if reads { 0..self.recordings.clips.list.len() } else { self.seen() };
        let unknown: Vec<_> = all.filter(|i| is(i, &[State::Unknown])).take(if reads { READ_AT_ONCE } else { 1 }).collect();
        let lists = self.now >= self.next.watch && self.screen.is_some() && matches!(self.place, Place::Home | Place::Clips);
        if is_due {
            self.next.ended = self.now + CARD_MS;
        }
        if lists {
            self.next.watch = self.now + WATCH_MS;
        }
        let seeks = is_due && self.recordings.positions.lacks_some(&self.recordings.clips.list);
        let may_list =
            (lists || seeks || !again.is_empty()) && self.recordings.slot.is == slot::Is::Ready && !self.has_radio() && self.ground_now() == Ground::Free;
        // a page that is open on one of them keeps its place in the list
        let web_lists = web.is_some() && !self.holds_a_clip();
        let lists = lists && may_list || web_lists;
        let seeks = may_list && (seeks || lists);
        if again.is_empty() && unknown.is_empty() && !lists && !seeks && web.is_none() {
            return;
        }
        let r = &mut self.recordings;
        let look = Look {
            card: self.places.card.clone(),
            previews: self.places.previews(),
            was: r.clips.clone(),
            movies: r.movies.borrow().clone(),
            again,
            unknown,
            lists,
            reads: may_list || reads,
            may_list,
            gone: if lists { take(&mut r.gone) } else { Vec::new() },
            positions: seeks.then(|| (r.positions.clone(), r.by.received())),
        };
        match Looking::begin(look, r.nth, web.is_some()) {
            Ok(looking) => {
                r.looking = Some(looking);
                self.web.look_begins();
            }
            Err(why) => {
                tg::log('W', &format!("the card is not looked at: {why}"));
                self.next.look = self.now + CARD_MS;
            }
        }
    }

    /// What the last look has found; nothing when the list is another one since
    pub(crate) fn found_tick(&mut self) {
        let Some(looking) = self.recordings.looking.take_if(|l| l.has_ended()) else { return };
        let nth = looking.nth;
        self.web.looked += u64::from(looking.for_web);
        let found = looking.found();
        let r = &mut self.recordings;
        if nth != r.nth {
            return;
        }
        let (mut has_ended, mut is_read) = (false, false);
        for (i, now, movie) in found.ones {
            let (Some(clip), Some(was)) = (r.clips.list.get_mut(i), r.movies.get_mut().get_mut(i)) else { continue };
            has_ended |= was.state != State::Unknown && movie.state != State::Recording;
            is_read |= was.state == State::Unknown;
            self.dirty |= was.state != movie.state;
            if r.open.as_ref() == Some(&*clip) {
                r.open = Some(now.clone());
            }
            (*clip, *was) = (now, movie);
        }
        if let Some(now) = found.positions {
            let was = std::mem::replace(&mut r.positions, now);
            self.dirty |= was.none_in(&r.clips.list) != r.positions.none_in(&r.clips.list);
        }
        let is_new = found.list.is_some();
        if let Some((list, movies)) = found.list {
            self.take_new(list, movies);
        }
        if has_ended || is_new || is_read {
            self.note_who(false);
        }
        if has_ended || is_new {
            self.find_open();
            self.dirty = true;
        }
    }

    /// The recording that is open is the one in focus on Home
    pub(crate) fn is_open_on_home(&self) -> bool {
        let shown = self.recordings.clips.list.iter().take(first::CLIPS_SHOWN);
        let focus = self.focus.at.checked_sub(1).filter(|_| self.focus.line == first::Line::Clip);
        focus.and_then(|i| shown.skip(i).next()).is_some_and(|c| self.recordings.open.as_ref() == Some(c))
    }

    /// It is deleted: the joystick is on the next one, or on the one before when it was the last
    pub(crate) fn home_on_a_neighbour(&mut self) {
        let shown = self.recordings.clips.list.len().min(first::CLIPS_SHOWN);
        self.focus.at = self.focus.at.min(shown.max(1));
    }

    /// Files have come or gone while the list is on the screen
    fn take_new(&mut self, now: Clips, movies: Vec<Movie>) {
        self.take_with_home(now, movies);
        if self.place == Place::Clips {
            self.sel = self.sel.min((self.recordings.clips.list.len() as i32 - 1).max(0));
        }
    }

    /// Home's first page stays on its recording, too
    fn take_with_home(&mut self, now: Clips, movies: Vec<Movie>) {
        let focus = self.focus.at.checked_sub(1).filter(|_| self.focus.line == first::Line::Clip);
        let name = focus.and_then(|i| self.recordings.clips.list.iter().take(first::CLIPS_SHOWN).nth(i)).map(|c| c.name.clone());
        self.take_list(now, movies);
        let list = &self.recordings.clips.list;
        let to = list.len().min(first::CLIPS_SHOWN);
        if let Some(i) = focus {
            // on the same recording, or on the tile behind them
            let at = name.map_or(to, |name| list[..to].iter().position(|c| c.name == name).unwrap_or(i.min(to)));
            self.focus.at = at + 1;
        }
    }

    /// Without its own page there is nothing to connect with: the address and the code are there
    pub(crate) fn share(&mut self) {
        let off = self.core.find("airdrop").is_some_and(|s| !s.is_on());
        if !self.open_service("airdrop") {
            self.say("Web page not available");
        } else if off && self.core.ask("on", "airdrop", "", "").is_err() {
            self.say("Web page not started");
        }
    }

    /// The mark in the menu of a recording
    pub(crate) fn turn_favourite(&mut self, i: usize) {
        let Some(clip) = self.recordings.clips.list.get(i).cloned() else { return };
        match self.recordings.favourites.turn(&self.places.card, &clip, wall()) {
            Ok(true) => self.say("Favourite: never auto-deleted"),
            Ok(false) => self.say("Favourite removed"),
            Err(why) => self.say(why),
        }
    }

    // ---- playing one ----

    /// `asks`: an answer follows from it, so it is looked whether something is armed
    pub(crate) fn playing<T>(&mut self, asks: bool, then: impl FnOnce(&mut Play, &Around) -> T) -> T {
        let (stands, armed, off) = (self.stands_screen(), asks && !self.is_of_the_known() && self.says_armed(), self.phase() == Phase::Off);
        let Self { play, recordings, places, bar, receive, .. } = self;
        let around = Around {
            now: self.now,
            place: self.place,
            sel: self.sel,
            clips: &recordings.clips.list,
            folder: &places.card,
            movie: &|i| recordings.movie(&places.card, i),
            ground: &|| stands,
            taken: &lease::is_held,
            camera: self.room.has_screen(&places.root),
            records: &|| bar.recorder.somebody_records(),
            dji: receive.dji.aircraft.clone(),
            receives: receive.receives(),
            off,
            quiet: receive.is_quiet(),
            armed,
            drone_armed: receive.said_armed(self.now),
            craft: receive.running.clone(),
            making: recordings.making.goes_on(),
        };
        then(play, &around)
    }

    pub(crate) fn play(&mut self, i: usize, replay: bool) {
        let wishes = self.playing(true, |play, a| play.play(a, i, replay));
        self.grant_all(wishes);
    }

    pub(crate) fn play_tick(&mut self) {
        if matches!(self.place, Place::Play | Place::PlayAsk) {
            let (changed, wishes) = self.playing(false, |play, a| play.tick(a));
            self.grant_all(wishes);
            self.dirty |= changed;
        }
    }

    // ---- a normal video of a lossless one ----

    fn dji_is_on(&mut self) -> bool {
        matches!(self.ground_now(), Ground::Linked | Ground::Lost)
    }

    /// As with a recording that plays. It is not asked in the middle of something else: the video ends, and making it again asks
    fn nobody_knows(&mut self) -> bool {
        let (ground, now) = (self.ground_now(), self.now);
        let m = &mut self.recordings.making;
        m.vouched &= ground != Ground::Free;
        if ground != Ground::Unknown || m.vouched {
            m.unknown_since = None;
            return false;
        }
        now - *m.unknown_since.get_or_insert(now) >= UNKNOWN_MS
    }

    /// The user said that DJI's drone is off, or it is known
    pub(crate) fn make(&mut self) {
        self.dirty = true;
        let Some(clip) = self.recordings.clips.list.get(self.at).cloned() else { return self.say(MISSING) };
        let begun = if self.receive.receives() {
            Err("Stop the receiver first")
        } else if self.dji_is_on() {
            Err("Not available: DJI drone on")
        } else {
            let r = &mut self.recordings;
            r.making.begin(&self.play.lossless, &clip.file(&self.places.card, 1), &clip.name, r.bare, self.now)
        };
        match begun {
            Err(why) => self.say(why),
            // only after "Drone off" it comes to this
            Ok(()) => self.recordings.making.vouched = self.ground_now() == Ground::Unknown,
        }
    }

    pub(crate) fn make_or_end(&mut self, bare: bool) {
        self.recordings.bare = bare;
        let r = &mut self.recordings;
        if r.clips.list.get(self.at).is_some_and(|c| r.making.is_of(&c.name)) {
            r.making.end(Told::ByUser, self.now);
            self.dirty = true;
        } else if matches!(self.ground_now(), Ground::Unknown | Ground::Lost) {
            let at = self.at;
            let wishes = self.playing(false, |play, a| play.ask_make(a, at));
            self.grant_all(wishes);
        } else {
            self.make();
        }
    }

    pub(crate) fn making_tick(&mut self) {
        if !self.recordings.making.goes_on() {
            return;
        }
        if self.receive.receives() || self.dji_is_on() {
            self.recordings.making.end(Told::Needed, self.now); // they need the goggles for themselves
        } else if self.nobody_knows() {
            self.recordings.making.end(Told::Unknown, self.now);
        }
        let of = self.recordings.making.of.clone();
        let (changed, end) = self.recordings.making.step(self.now);
        self.dirty |= changed;
        let said = match end {
            None => return,
            Some(End::Done(file)) => {
                let file = self.name_made(&of, &file).unwrap_or(file);
                format!("Video ready: {}", cut(&file, 39))
            }
            Some(End::Stopped(Told::Needed)) => "Export cancelled: receiver or drone active".into(),
            Some(End::Stopped(Told::Unknown)) => "Export cancelled: DJI drone status unknown".into(),
            Some(End::Stopped(Told::ByUser)) => "Export cancelled. Recording kept".into(),
            Some(End::Failed(why)) => format!("Export failed: {}", cut(&why, 80)),
        };
        if self.place == Place::Clips {
            self.look_at_card();
        }
        self.say(said);
    }
}
