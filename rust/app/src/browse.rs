//! Settings in a browser: a change there is the press of the goggles, done by the same functions. The browser has a place of its own: the
//! page, the drone and the text that it is on are not those of who holds the goggles, and they stay where they are.

use std::mem::swap;

use home_pages::call::Secret;
use home_pages::channels::Source;
use home_pages::clips::Clip;
use home_pages::first::Focus;
use home_pages::fleet::Craft;
use home_pages::home::{Place, Typed, Wish};
use home_pages::keyboard::Typing;
use home_pages::link::Stands;
use home_pages::movie::State;
use home_pages::transmitter_pages::NewKey;
use home_pages::web;

use crate::remote::WEARER_MS;
use crate::{App, Pressed, Step};

const IN_USE: &str = "Goggles in use";
const ON_GOGGLES: &str = "Opened on goggles";
/// So many drones that are not saved yet are kept for browsers: the oldest one goes
const DRAFTS: usize = 8;

/// Where somebody is in Home, and what it is about
#[derive(Default)]
struct Stand {
    place: Place,
    sel: i32,
    at: usize,
    trail: Vec<Step>,
    base: usize,
    root: Option<(Place, usize)>,
    rail: bool,
    fresh: bool,
    held: Option<(Place, i32)>,
    craft: Option<usize>,
    receiver: Source,
    focus: Focus,
    pressed: Option<Pressed>,
    typing: Typing,
    typed: Option<(Typed, String)>,
    draft: Option<Craft>,
    asked: Stands,
    /// The recording that its pages are about
    open: Option<Clip>,
}

/// What a browser leaves here from one request to the next
#[derive(Default)]
pub(crate) struct Browser {
    /// It is the one that acts now
    pub(crate) acts: bool,
    /// The current drones, before they are saved. Each has a number, which is in its page's address: two browsers do not get each other's
    drafts: Vec<(usize, Craft)>,
    last_draft: usize,
}

impl Browser {
    fn draft(&self, number: usize) -> Option<Craft> {
        self.drafts.iter().find(|(n, _)| *n == number).map(|(_, craft)| craft.clone())
    }

    /// Its number: `number` when it is that one, changed
    fn keep_draft(&mut self, number: usize, craft: Craft, now: i64) -> usize {
        if let Some(known) = self.drafts.iter_mut().find(|(n, _)| *n == number) {
            known.1 = craft;
            return number;
        }
        // no number of before a restart of Home, which an address may still have
        self.last_draft = (self.last_draft + 1).max(usize::try_from(now).unwrap_or(1));
        let over = (self.drafts.len() + 1).saturating_sub(DRAFTS);
        self.drafts.drain(..over);
        self.drafts.push((self.last_draft, craft));
        self.last_draft
    }
}

type Done = Result<(Place, usize), String>;

impl App {
    fn swap_with(&mut self, s: &mut Stand) {
        swap(&mut self.place, &mut s.place);
        swap(&mut self.sel, &mut s.sel);
        swap(&mut self.at, &mut s.at);
        swap(&mut self.trail, &mut s.trail);
        swap(&mut self.base, &mut s.base);
        swap(&mut self.root, &mut s.root);
        swap(&mut self.rail, &mut s.rail);
        swap(&mut self.fresh, &mut s.fresh);
        swap(&mut self.held, &mut s.held);
        swap(&mut self.craft, &mut s.craft);
        swap(&mut self.receiver, &mut s.receiver);
        swap(&mut self.focus, &mut s.focus);
        swap(&mut self.pressed, &mut s.pressed);
        swap(&mut self.typing, &mut s.typing);
        swap(&mut self.typed, &mut s.typed);
        swap(&mut self.draft, &mut s.draft);
        swap(&mut self.asked, &mut s.asked);
        swap(&mut self.recordings.open, &mut s.open);
    }

    /// On this page of the browser's, which has nothing to do with the one on the goggles
    pub(crate) fn browse<T>(&mut self, place: Place, at: usize, then: impl FnOnce(&mut Self) -> T) -> T {
        let above = self.with_home(|h| web::above(h, place, at));
        // web::is_meant() has looked that it is the one which the browser saw
        let open = if matches!(place, Place::Clip | Place::ClipDelete) { self.recordings.clips.list.get(at).cloned() } else { None };
        // as it is now: with a drone about no press of a browser comes as far as the question's yes
        let asked = if place == Place::Sure { self.stands() } else { Stands::default() };
        let mut other = Stand {
            place,
            at,
            craft: web::is_of_a_drone(place).then_some(at),
            trail: above.into_iter().map(|(place, at)| Step { place, sel: 0, at }).collect(),
            draft: if place == Place::Current { self.web.browser.draft(at) } else { None },
            asked,
            open,
            ..Stand::default()
        };
        self.web.browser.acts = true;
        self.swap_with(&mut other);
        let done = then(self);
        self.swap_with(&mut other);
        self.web.browser.acts = false;
        done
    }

    /// All that a browser changes comes by here. Another region only as the answer to its warning: with the `word` that came with it. What
    /// the goggles' buttons do comes not into the wearer's own presses. Who is logged in, or on the cable, changes everything else, whatever
    /// flies. A guest nothing with a DJI drone about: one may have come since the web server looked. And beside a
    /// receiver only what is free there, for which it is enough that nothing says "armed"
    pub(crate) fn web_guard(&mut self, place: Place, at: usize, wishes: &[Wish], word: &str) -> Result<(), String> {
        let is_region = wishes.iter().any(|w| matches!(w, Wish::Region(Some(_))));
        if is_region && !(place == Place::RegionAsk && self.web.is_answered(at, word, self.now)) {
            return Err("Read the warning first".into());
        }
        let is_buttons = self.with_home(|h| web::is_as_the_buttons(h, place, at, wishes));
        if self.now - self.real_at < WEARER_MS && is_buttons {
            return Err(IN_USE.into());
        }
        if !self.web.is_guest {
            return Ok(());
        }
        let is_free = self.with_home(|h| web::is_free_beside(h, wishes));
        if self.is_busy() && !is_free {
            return Err(web::RECEIVES.into());
        }
        let why = if is_buttons || !is_free { self.why_not_now() } else { self.why_no_setting() };
        why.map_or(Ok(()), |why| Err(format!("Not now: {why}")))
    }

    /// What a press there wants, and the page that it leads to
    pub(crate) fn web_grant(&mut self, place: Place, at: usize, wishes: Vec<Wish>, word: &str) -> Done {
        self.web_guard(place, at, &wishes, word)?;
        if web::needs_screen(&wishes) {
            return self.on_the_goggles(place, at, wishes);
        }
        let was = self.fleet.crafts.clone();
        self.notice.clear();
        let landed = self.browse(place, at, |app| {
            app.grant_all(wishes);
            app.landed()
        });
        self.follow(&was);
        // a page that is open on one of them stays with it (find_open)
        if std::mem::take(&mut self.web.lists_again) {
            self.look_at_card();
        }
        self.dirty = true;
        Ok(landed)
    }

    /// A slider was moved. It counts at once and is written later, see web_slides.rs
    pub(crate) fn web_slid(&mut self, place: Place, at: usize, wishes: Vec<Wish>) -> Done {
        let [Wish::Set(part, all)] = &wishes[..] else { return self.web_grant(place, at, wishes, "") };
        self.web_guard(place, at, &wishes, "")?;
        self.notice.clear();
        all.iter().for_each(|(key, value)| self.web_moves(*part, key, value));
        Ok((place, at))
    }

    /// A text for a row that takes one. The keyboard on the goggles ends in the same way
    pub(crate) fn web_typed(&mut self, place: Place, at: usize, wish: Wish, text: &str) -> Done {
        self.web_guard(place, at, std::slice::from_ref(&wish), "")?;
        let was = self.fleet.crafts.clone();
        self.notice.clear();
        let landed = self.browse(place, at, |app| {
            if let Wish::MakeKey(radio) = wish {
                app.keep_typed_key(radio, text);
            } else {
                app.grant(wish);
                app.leave();
                app.keep_typed();
            }
            app.landed()
        });
        self.follow(&was);
        self.dirty = true;
        Ok(landed)
    }

    /// The one that is new on the goggles meanwhile stays there
    fn keep_typed_key(&mut self, radio: u8, text: &str) {
        let Some(secret) = Secret::parse(text) else { return };
        self.enter(Place::RadioKey, radio.into());
        let theirs = self.calls.new.replace(NewKey { radio, secret });
        self.keep_key();
        self.calls.new = theirs;
    }

    /// The page that it leads to
    pub(crate) fn landed(&mut self) -> (Place, usize) {
        if let Some(craft) = self.draft.clone().filter(|_| self.place == Place::Current) {
            let number = self.web.browser.keep_draft(self.at, craft, self.now);
            return (Place::Current, number);
        }
        let at = if web::is_of_a_drone(self.place) { self.craft.unwrap_or(0) } else { self.at };
        (self.place, at)
    }

    /// It has to be seen there: they go to the page of the press, and on from it
    fn on_the_goggles(&mut self, place: Place, at: usize, wishes: Vec<Wish>) -> Done {
        if let Some(why) = self.remote_look_for(!self.web.is_guest) {
            return Err(format!("Not now: {why}"));
        }
        self.go(Place::Home, 0);
        if !matches!(place, Place::Home | Place::Tile | Place::Clip) {
            self.open_settings();
            self.rail = false;
        }
        if place != Place::Home {
            self.enter(place, at);
        }
        self.notice.clear();
        self.grant_all(wishes);
        if self.notice.is_empty() {
            return Err(ON_GOGGLES.into());
        }
        Ok((place, at))
    }

    /// The browser has changed the list of drones: who holds the goggles is still on the same one, or on none
    fn follow(&mut self, was: &[Craft]) {
        let now = &self.fleet.crafts;
        let changed = was.iter().zip(now).filter(|(a, b)| a != b).count();
        if was.len() == now.len() && changed < 2 {
            return;
        }
        let to = |i: usize| was.get(i).and_then(|c| now.iter().position(|n| n == c));
        let is_on_one = |p: Place| web::is_of_a_drone(p) || p == Place::Name;
        let craft = self.craft.and_then(to);
        let is_gone =
            (self.craft.is_some() && craft.is_none() && is_on_one(self.place)) || (self.place == Place::Tile && self.at < was.len() && to(self.at).is_none());
        let tile = |place: Place, at: usize| if place == Place::Tile { to(at).unwrap_or(at) } else { at };
        let at = tile(self.place, self.at);
        self.trail.iter_mut().for_each(|s| s.at = tile(s.place, s.at));
        (self.craft, self.at) = (craft, at);
        if is_gone {
            self.go(Place::Home, 0);
        }
    }

    /// What the page of a recording needs, which only the gallery reads else
    pub(crate) fn web_look_at_clip(&mut self, at: usize) {
        if self.recordings.clips.list.is_empty() && !self.holds_a_clip() {
            self.look_at_card();
        }
        let r = &self.recordings;
        let is_unknown = r.movies.borrow().get(at).is_some_and(|m| m.state == State::Unknown);
        if is_unknown {
            drop(r.movie(&self.places.card, at));
        }
    }
}
