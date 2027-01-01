//! The pictures for who has not logged in, when the user allows it: by the link for players, or for everybody. The goggles view has all
//! menus in it: only the login and the cable open it, by any way. And as a file, which players such as VLC and OBS open. The sharing service has the settings (`plugins/share`), and is asked each time.

use plugin_share::bench::is_lock;
use plugin_share::rules::Mode;
use plugin_share::{LINKS, LIVE as LIVE_FILE, LIVE_FEED, PLAYS};

use super::*;
use crate::page::VIDEO;
use crate::public;
use crate::rates;

/// Who watches the video at once, in browsers and players together.
pub const VIEWERS: usize = 10;
/// So many looks it may be more, or no video may come.
pub(super) const PATIENT: u32 = 5;
/// Of the goggles view, to a guest of a trusted network.
pub const NEEDED: &str = "Password needed";

/// How somebody got what it gets.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Comes {
    #[default]
    Unknown,
    Login,
    /// Whoever has the cable may do everything already.
    Cable,
    /// A guest: in a trusted network, without a login.
    Trust,
    /// Everybody may see what is open to everybody, and only that.
    Open,
    /// By the link of this picture, with this number.
    Link(Picture, u32),
}

impl Comes {
    /// Everything is open to it.
    pub(super) fn is_in(self) -> bool {
        matches!(self, Comes::Login | Comes::Cable | Comes::Trust)
    }

    /// The goggles view, small or as video, is open to it.
    pub(super) fn has_view(self) -> bool {
        matches!(self, Comes::Login | Comes::Cable)
    }

    /// Why there is no video. Which receiver runs, whose drone is there and what is on the screen is only for who is in.
    pub(super) fn told(self, why: &str) -> String {
        if self.is_in() { why } else { NONE }.into()
    }
}

impl Serving {
    pub(super) fn is_open(&self) -> bool {
        !self.open().is_empty()
    }

    /// The pictures that everybody may see. The view is never one of them, whatever a setting says.
    fn open(&self) -> Vec<Picture> {
        let is_open =
            |p: &Picture| *p != Picture::View && self.around.rights.of(*p).mode == Mode::Open;
        Picture::ALL.into_iter().filter(is_open).collect()
    }

    /// The word of a player's link. `None`: another path.
    pub(super) fn word(request: &Request) -> Option<&[u8]> {
        let path = request.path.strip_prefix(LINKS.as_bytes())?;
        path.strip_suffix(PLAYS.as_bytes())
    }

    /// Which video a player asks for by name.
    pub(super) fn file(request: &Request) -> Option<Picture> {
        [(LIVE_FILE, Picture::View), (LIVE_FEED, Picture::Feed)]
            .into_iter()
            .find(|(path, _)| request.path == path.as_bytes())
            .map(|(_, picture)| picture)
    }

    /// It opens nothing but the video. The feed's needs no login. The view's does, but over the cable: a player asks its user for it.
    pub(super) fn by_link(&mut self, request: &Request, client: &mut Client) -> Does {
        let Some(word) = Self::word(request) else {
            return Does::Take(answer::bad(&Parsed::Bad));
        };
        // also with nothing switched on: the answer tells nobody that
        let opens = self.around.rights.opens(word);
        let entry = self.door.by_link(
            request,
            client.way,
            client.peer,
            Instant::now(),
            opens.is_some(),
        );
        match (entry, opens) {
            (Entry::In, Some(Picture::View)) if !client.over_cable => {
                let entry = self.door.ask(request, client.peer, false, Instant::now());
                self.log_wrong(&entry, client);
                if entry != Entry::In {
                    return Does::Take(self.outside(request, &entry));
                }
                client.comes = Comes::Login;
                self.play(request, client, Picture::View)
            }
            (Entry::In, Some(picture)) => {
                client.comes = Comes::Link(picture, self.around.rights.of(picture).link);
                self.play(request, client, picture)
            }
            (entry @ Entry::Foreign, _) => {
                Does::Take(answer::closed(request.head, &entry, RECORDINGS))
            }
            (Entry::Wait(seconds), _) => Does::Take(answer::wait(request.head, seconds)),
            (entry, _) => {
                if entry == (Entry::Wrong { is_told: true }) {
                    self.tell(Event::Log(format!("a wrong link from {}", client.peer)));
                }
                Does::Take(answer::wrong_link(request.head))
            }
        }
    }

    /// Somebody without a login, while everybody may see a picture. `None`: it is nothing of that.
    pub(super) fn openly(&mut self, request: &Request, client: &mut Client) -> Option<Does> {
        let open = self.open();
        // that one has a setting of its own
        if open.is_empty() || request.path == VIDEO.as_bytes() {
            return None;
        }
        if let Some(picture) = Self::file(request) {
            if !open.contains(&picture) {
                return None;
            }
            client.comes = Comes::Open;
            return Some(self.play(request, client, picture));
        }
        if let Some((picture, true)) = public::watched(&request.path) {
            if !open.contains(&picture) || !request.is_ours {
                return None;
            }
            client.comes = Comes::Open;
            return Some(self.live(request, client, true, Some(picture)));
        }
        let is_there = |p: &Picture| self.around.rights.of(*p).is_there();
        let offered: Vec<_> = open.iter().copied().filter(is_there).collect();
        answer::everybody(request, &open, &offered, self.config.video).map(Does::Take)
    }

    /// Whether this one may see it now. The sharing service has looked whether there is a receiver or a drone.
    fn may_see(&self, comes: Comes, picture: Picture) -> bool {
        let right = self.around.rights.of(picture);
        right.is_there()
            && match comes {
                Comes::Login | Comes::Cable => true,
                Comes::Trust => picture != Picture::View,
                Comes::Open => right.mode == Mode::Open,
                Comes::Link(of, number) => of == picture && number == right.link,
                Comes::Unknown => false,
            }
    }

    /// The best video that a page may have now. `wants`: only this one.
    pub(super) fn pick(&self, comes: Comes, wants: Option<Picture>) -> Option<Picture> {
        let all = Picture::ALL.into_iter();
        let mut all = all.filter(|p| wants.is_none_or(|wants| wants == *p));
        all.find(|p| self.may_see(comes, *p))
    }

    /// Small pictures of the panel: the view, too. As before there was a video, also beside a receiver and with a drone about: who has
    /// logged in, or is on the cable, sees where he presses.
    pub(super) fn may_small(&self, comes: Comes, wants: Option<Picture>) -> bool {
        let is_shown = self.around.rights.view.mode != Mode::Off;
        wants != Some(Picture::Feed) && comes.has_view() && is_shown
    }

    /// The video as a file without an end, or why not.
    pub(super) fn play(&mut self, request: &Request, client: &Client, picture: Picture) -> Does {
        let head = request.head;
        if picture == Picture::View && client.comes == Comes::Trust {
            return Does::Take(self.outside(request, &Entry::Ask));
        }
        if !self.around.rights.of(picture).is_there() {
            return Does::Take(answer::busy(
                head,
                &client.comes.told(&self.why_none(picture)),
            ));
        }
        if self.was_ended(client, true, picture) {
            return Does::Take(answer::busy(head, ENDED));
        }
        if let Some(why) = self.is_full(client, head, Some(picture)) {
            return Does::Take(answer::busy(head, &why));
        }
        if head {
            return Does::Take(answer::file_head());
        }
        self.film_for(picture);
        if self.films[picture as usize].is_none() {
            return Does::Take(answer::busy(
                head,
                &client.comes.told(self.film_why(picture)),
            ));
        }
        self.is_live(client);
        let mut viewer = Viewer::player(answer::file_head().bytes);
        viewer.sees_all = client.sees_all();
        viewer.sees(Some(picture));
        Does::Watch(viewer)
    }

    /// Why there is none of it, for the user.
    pub(super) fn why_none(&self, picture: Picture) -> String {
        let right = self.around.rights.of(picture);
        if !right.why.is_empty() {
            right.why.clone()
        } else if right.mode == Mode::Off {
            picture.off().into()
        } else {
            "Not available".into()
        }
    }

    /// The same for a page that takes any.
    pub(super) fn why_no_video(&self, comes: Comes, wants: Option<Picture>) -> String {
        let is_on = |p: &Picture| match self.around.rights.of(*p).mode {
            Mode::Off => false,
            _ if *p == Picture::View && !comes.has_view() => false,
            Mode::Password => comes != Comes::Open,
            Mode::Open => true,
        };
        // the feed's own program knows more: that it only begins, or that the receiver has to begin anew
        let first = wants.or_else(|| Picture::ALL.into_iter().rfind(is_on));
        let first = first.unwrap_or(Picture::View);
        let is_shown = self.around.rights.view.mode != Mode::Off;
        let is_view = first == Picture::View;
        // a browser that plays no video could only have small pictures, of the view
        let is_small = wants.is_none() && self.around.rights.of(first).is_there();
        if is_shown && !comes.has_view() && (is_view || is_small) {
            return NEEDED.into();
        }
        self.why_none(first)
    }

    /// Who is in takes the place of somebody who is not. `only_asks`: that one stays for now.
    pub(super) fn is_full(
        &mut self,
        client: &Client,
        only_asks: bool,
        picture: Option<Picture>,
    ) -> Option<String> {
        let is_much = self
            .shares(picture.filter(|_| !client.over_cable))
            .is_none();
        if self.watchers() < VIEWERS && !is_much {
            return None;
        }
        // the cable's and small pictures are not too much for the Wi-Fi
        let takes = |c: &Client| {
            if is_much {
                is_far(c)
            } else {
                matches!(c.does, Does::Watch(_))
            }
        };
        let goes = |c: &Client| takes(c) && !c.comes.is_in();
        let last = self
            .clients
            .iter_mut()
            .rfind(|c| c.as_ref().is_some_and(goes));
        match last.filter(|_| client.comes.is_in()) {
            Some(last) => {
                if !only_asks {
                    *last = None;
                }
                None
            }
            None if is_much => Some("Too much for the Wi-Fi".into()),
            None => Some(format!("Viewer limit reached ({VIEWERS})")),
        }
    }

    /// Who may not watch any more goes: another setting, another link, a drone. Beside a receiver a page goes on with what is left.
    pub(super) fn mind_rights(&mut self) {
        for i in 0..ALL_PLACES {
            let Some(Client {
                does: Does::Watch(viewer),
                comes,
                ..
            }) = &self.clients[i]
            else {
                continue;
            };
            let comes = *comes;
            if viewer.is_player() {
                if !viewer.video.is_some_and(|p| self.may_see(comes, p)) {
                    self.clients[i] = None;
                }
                continue;
            }
            let (plays, wants) = (viewer.plays, viewer.wants);
            let video = self.pick(comes, wants).filter(|_| plays);
            let may_small = self.may_small(comes, wants);
            if video.is_none() && !may_small {
                // its page asks again, and gets the reason
                self.clients[i] = None;
                continue;
            }
            let mut note = String::new();
            if plays && video.is_none() && comes.is_in() {
                note = self.why_no_video(comes, wants);
            }
            // the page just shows the small ones: the log and the settings on the goggles say why
            if is_lock(&note) {
                self.log_no_film(std::mem::take(&mut note));
            }
            if let Some(Does::Watch(viewer)) = self.clients[i].as_mut().map(|c| &mut c.does) {
                viewer.sees(video);
                (viewer.may_small, viewer.note) = (may_small, note);
            }
        }
    }

    /// When one more or a richer picture is too much for the Wi-Fi the last ones get less, see [`rates`]. When not even that is there for
    /// all, one goes after a while.
    pub(super) fn mind_rate(&mut self) {
        let shares = self.shares(None);
        if let Some(shares) = &shares {
            self.too_much = None;
            for (at, fits) in shares {
                if let Some(Does::Watch(viewer)) = self.clients[*at].as_mut().map(|c| &mut c.does) {
                    viewer.fits = *fits;
                }
            }
            return;
        }
        let since = *self.too_much.get_or_insert_with(Instant::now);
        if since.elapsed() < self.config.look * PATIENT {
            return;
        }
        self.too_much = None;
        for is_in in [false, true] {
            let goes = |c: &Client| is_far(c) && c.comes.is_in() == is_in;
            let is_it = |c: &&mut Option<Client>| c.as_ref().is_some_and(goes);
            if let Some(last) = self.clients.iter_mut().rfind(is_it) {
                *last = None;
                return self.tell(Event::Log("one viewer less: too much for the Wi-Fi".into()));
            }
        }
    }

    /// Bytes a second that all who watch over the network need at least: so much less than now it can become for a TV.
    pub(super) fn uses(&self) -> usize {
        let far = self.clients.iter().flatten().filter(|c| is_far(c));
        far.map(|c| self.rate(video(c)).1).sum()
    }

    /// Of the picture, and of its key pictures alone.
    fn rate(&self, picture: Option<Picture>) -> (usize, usize) {
        let film = picture.and_then(|p| self.films[p as usize].as_ref());
        film.map_or((0, 0), |film| (film.rate(), film.least()))
    }

    /// How many pictures of each group each viewer over the network gets, by its place. Who is in comes first, then who came first; one
    /// `more` of this picture comes last. `None`: too much. The sharing service says what is left beside a TV, and beside a receiver.
    fn shares(&self, more: Option<Picture>) -> Option<Vec<(usize, Option<usize>)>> {
        let clients = self.clients.iter().enumerate();
        let far = clients.filter_map(|(at, c)| Some((at, c.as_ref().filter(|c| is_far(c))?)));
        let mut far: Vec<_> = far.collect();
        far.sort_by_key(|(_, c)| (!c.comes.is_in(), c.number));
        let room = self.around.rights.room;
        // for one alone nothing is too much, with nothing beside it
        if far.len() + usize::from(more.is_some()) < 2 && room >= self.config.most {
            return Some(far.iter().map(|(at, _)| (*at, None)).collect());
        }
        let wants = far.iter().map(|(_, c)| video(c)).chain(more.map(Some));
        let wants: Vec<_> = wants.map(|picture| self.rate(picture)).collect();
        let all = rates::split(room.min(self.config.most), &wants)?;
        let fits = |(at, c): &(usize, &Client), may: &usize| {
            let film = video(c).and_then(|p| self.films[p as usize].as_ref());
            (*at, film.and_then(|film| film.fits(*may)))
        };
        Some(far.iter().zip(&all).map(|(c, may)| fits(c, may)).collect())
    }
}

fn video(client: &Client) -> Option<Picture> {
    match &client.does {
        Does::Watch(viewer) => viewer.video,
        _ => None,
    }
}

/// It gets the video, and not over the cable.
fn is_far(client: &Client) -> bool {
    let is_film = matches!(&client.does, Does::Watch(viewer) if viewer.is_far());
    is_film && !client.over_cable
}
