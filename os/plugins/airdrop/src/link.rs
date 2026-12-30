//! The whole view for who has not logged in, when the user allows it: by the link for players, or for everybody. And as a file, which
//! players such as VLC and OBS open. The sharing service has the settings (`plugins/share`), and is asked each time.

use plugin_share::rules::Mode;
use plugin_share::{LINKS, LIVE as LIVE_FILE, LIVE_FEED, PLAYS};

use super::*;
use crate::page::{OPEN_FILM, VIDEO};

/// Who watches the video at once, in browsers and players together.
pub const VIEWERS: usize = 10;
/// So many looks it may be more, or no video may come.
pub(super) const PATIENT: u32 = 5;

/// How somebody got what it gets.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Comes {
    #[default]
    Unknown,
    Login,
    /// Over the cable or in a trusted network. It never sees a login.
    Trust,
    /// Everybody may see what is open to everybody, and only that.
    Open,
    /// By the link of this picture, with this number.
    Link(Picture, u32),
}

impl Comes {
    /// Everything is open to it.
    pub(super) fn is_in(self) -> bool {
        matches!(self, Comes::Login | Comes::Trust)
    }
}

impl Serving {
    pub(super) fn is_open(&self) -> bool {
        let rights = &self.around.rights;
        Picture::ALL
            .iter()
            .any(|p| rights.of(*p).mode == Mode::Open)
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

    /// It needs no login, and opens nothing but the video.
    pub(super) fn by_link(&mut self, request: &Request, client: &mut Client) -> Does {
        let Some(word) = Self::word(request) else {
            return Does::Take(answer::bad(&Parsed::Bad));
        };
        let rights = &self.around.rights;
        if Picture::ALL.iter().all(|p| rights.of(*p).mode == Mode::Off) {
            return Does::Take(answer::busy(request.head, &self.why_none(Picture::View)));
        }
        let opens = rights.opens(word);
        let entry = self.door.by_link(
            request,
            client.over_cable,
            client.peer,
            Instant::now(),
            opens.is_some(),
        );
        match (entry, opens) {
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
        if !self.is_open() {
            return None;
        }
        let path = &request.path[..];
        if path == VIDEO.as_bytes() && self.config.video {
            return None;
        }
        if let Some(picture) = Self::file(request) {
            if self.around.rights.of(picture).mode != Mode::Open {
                return None;
            }
            client.comes = Comes::Open;
            return Some(self.play(request, client, picture));
        }
        if path == OPEN_FILM.as_bytes() && request.is_ours {
            client.comes = Comes::Open;
            return Some(self.live(request, client, true, None));
        }
        answer::open_visitor(request).map(Does::Take)
    }

    /// Whether this one may see it now. The sharing service has looked whether there is a receiver or a drone.
    fn may_see(&self, comes: Comes, picture: Picture) -> bool {
        let right = self.around.rights.of(picture);
        right.is_there()
            && match comes {
                Comes::Login | Comes::Trust => true,
                Comes::Open => right.mode == Mode::Open,
                Comes::Link(of, number) => of == picture && number == right.link,
                Comes::Unknown => false,
            }
    }

    /// The best video that a page may have now. `wants`: only this one. While login data is on the screen the feed goes on, which has none.
    pub(super) fn pick(&self, comes: Comes, wants: Option<Picture>) -> Option<Picture> {
        let all = Picture::ALL.into_iter();
        let mut all = all.filter(|p| wants.is_none_or(|wants| wants == *p));
        let is_hidden = self.around.is_secret && comes != Comes::Login;
        all.find(|p| self.may_see(comes, *p) && !(is_hidden && *p == Picture::View))
    }

    /// Small pictures of the panel: for who is in as before there was a video, also beside a receiver.
    pub(super) fn may_small(&self, comes: Comes, wants: Option<Picture>) -> bool {
        let is_shown = self.around.rights.view.mode != Mode::Off;
        match self.around.may {
            _ if wants == Some(Picture::Feed) => false,
            May::Not(_) => false,
            _ if comes.is_in() => is_shown,
            _ => comes == Comes::Open && self.may_see(comes, Picture::View),
        }
    }

    /// The video as a file without an end, or why not.
    pub(super) fn play(&mut self, request: &Request, client: &Client, picture: Picture) -> Does {
        let head = request.head;
        if !self.around.rights.of(picture).is_there() {
            return Does::Take(answer::busy(head, &self.why_none(picture)));
        }
        if let Some(why) = self.is_full(client, head, Some(picture)) {
            return Does::Take(answer::busy(head, &why));
        }
        if head {
            return Does::Take(answer::file_head());
        }
        self.film_for(picture);
        if self.films[picture as usize].is_none() {
            return Does::Take(answer::busy(head, self.film_why(picture)));
        }
        self.is_live(client);
        let mut viewer = Viewer::player(answer::file_head().bytes);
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
            Mode::Password => comes != Comes::Open,
            Mode::Open => true,
        };
        // the feed's own program knows more: that it only begins, or that the receiver has to begin anew
        let first = wants.or_else(|| Picture::ALL.into_iter().rfind(is_on));
        self.why_none(first.unwrap_or(Picture::View))
    }

    /// Who is in takes the place of somebody who is not. `only_asks`: that one stays for now.
    pub(super) fn is_full(
        &mut self,
        client: &Client,
        only_asks: bool,
        picture: Option<Picture>,
    ) -> Option<String> {
        let is_much = self.is_much(picture.filter(|_| !client.over_cable));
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
        let is_secret = self.around.is_secret;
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
                // login data is on the screen: a page says so, a player gets nothing meanwhile
                if !viewer.video.is_some_and(|p| self.may_see(comes, p)) {
                    self.clients[i] = None;
                }
                continue;
            }
            let (plays, wants) = (viewer.plays, viewer.wants);
            let video = self.pick(comes, wants).filter(|_| plays);
            let may_small = self.may_small(comes, wants);
            let is_hidden = is_secret && comes != Comes::Login && video != Some(Picture::Feed);
            if is_hidden || video.is_none() && !may_small {
                // its page asks again, and gets the reason
                self.clients[i] = None;
                continue;
            }
            let note = if plays && video.is_none() && comes.is_in() {
                self.why_no_video(comes, wants)
            } else {
                String::new()
            };
            if let Some(Does::Watch(viewer)) = self.clients[i].as_mut().map(|c| &mut c.does) {
                viewer.sees(video);
                (viewer.may_small, viewer.note) =
                    (may_small && (!is_secret || comes == Comes::Login), note);
            }
        }
    }

    /// When one more or a richer picture is too much for the Wi-Fi all would stand still now and then: after a while one goes.
    pub(super) fn mind_rate(&mut self) {
        if !self.is_much(None) {
            self.too_much = None;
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

    /// Bytes a second for all who watch over the network.
    pub(super) fn uses(&self) -> usize {
        let far = self.clients.iter().flatten().filter(|c| is_far(c));
        far.map(|c| self.rate(video(c))).sum()
    }

    fn rate(&self, picture: Option<Picture>) -> usize {
        let film = picture.and_then(|p| self.films[p as usize].as_ref());
        film.map_or(0, Film::rate)
    }

    /// Whether that, and one `more` of this picture, is too much. The sharing service says what is left beside a TV, and beside a
    /// receiver.
    fn is_much(&self, more: Option<Picture>) -> bool {
        let room = self.around.rights.room;
        let far = self.clients.iter().flatten().filter(|c| is_far(c)).count();
        // for one alone nothing is too much, with nothing beside it
        let is_alone = far + usize::from(more.is_some()) < 2 && room >= self.config.most;
        !is_alone && self.uses() + self.rate(more) > room.min(self.config.most)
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
