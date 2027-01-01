//! Visitors: who has no login gets one page with a receiver's picture, when the user has switched that on. Nothing else is answered to
//! them, and what they get never comes from the whole screen: see [`crate::feed`].

use super::*;
use crate::feed::Feed;
use crate::page::VIDEO;

/// Each more is one more copy over the Wi-Fi beside the receiver's radio: the pictures are made only once. And one of the
/// [`WATCHERS`] is always left for who is in.
pub const VISITORS: usize = 2;
pub(super) const NONE: &str = "No video";
/// Ending it and beginning anew takes us a moment each time: not as often as somebody comes and goes.
const GUESTS_AGAIN: Duration = Duration::from_secs(1);

impl Serving {
    /// `None`: it is not for visitors.
    pub(super) fn visit(&mut self, request: &Request, client: &Client) -> Option<Does> {
        if request.path != VIDEO.as_bytes() {
            return answer::visitor(request).map(Does::Take);
        }
        // it costs work, so another site's page cannot begin it
        if !request.is_ours {
            return None;
        }
        let is_full = self.visitors() >= VISITORS || self.visitors() + self.watchers() >= WATCHERS;
        // why there is none is not for visitors
        let none = || Some(Does::Take(answer::busy(request.head, NONE)));
        if is_full || !self.has_feed() {
            return none();
        }
        if request.head {
            return Some(Does::Take(answer::live_head()));
        }
        if !self.has_guests() {
            return none();
        }
        self.is_live(client);
        let head = answer::live_head().bytes;
        let mut viewer = Viewer::new(head, false);
        // a receiver's picture alone, see [`Show::feed`]
        viewer.may_small = true;
        Some(Does::Visit(viewer))
    }

    /// A receiver runs, and nothing forbids it to anybody.
    fn has_feed(&self) -> bool {
        self.around.may == May::Slowly && Feed::find(&self.config.root()).is_some()
    }

    fn has_guests(&mut self) -> bool {
        self.mind_visitors();
        if self.guests.is_none() && Instant::now() >= self.next_guests {
            let root = self.config.root();
            // without it there is no video, and its page asks again
            self.guests = Feed::find(&root)
                .zip(self.bell.try_clone().ok())
                .and_then(|(feed, bell)| Show::feed(feed, root, bell).ok());
        }
        self.guests.is_some()
    }

    pub(super) fn feed_to(&mut self, client: &mut Client) -> io::Result<()> {
        // what still waits for it goes with it
        if self.guests.as_ref().is_none_or(Show::is_cut) {
            return Err(ErrorKind::NotConnected.into());
        }
        client.show(self.guests.as_ref(), None, None)
    }

    pub(super) fn visitors(&self) -> usize {
        let visits = |c: &&Client| matches!(c.does, Does::Visit(_));
        self.clients.iter().flatten().filter(visits).count()
    }

    /// Who is in goes before visitors.
    pub(super) fn make_room(&mut self) {
        if self.watchers() + self.visitors() >= WATCHERS {
            let visits =
                |c: &Option<Client>| c.as_ref().is_some_and(|c| matches!(c.does, Does::Visit(_)));
            if let Some(last) = self.clients.iter_mut().rfind(|c| visits(c)) {
                *last = None;
            }
        }
    }

    /// The receiver's picture has ended, or the last visitor is gone.
    pub(super) fn mind_visitors(&mut self) {
        if self.guests.as_ref().is_some_and(Show::is_cut) {
            self.send_away();
        } else if self.visitors() == 0 {
            self.no_guests();
        }
    }

    fn no_guests(&mut self) {
        if self.guests.take().is_some() {
            self.next_guests = Instant::now() + GUESTS_AGAIN;
        }
    }

    fn send_away(&mut self) {
        self.no_guests();
        for client in &mut self.clients {
            client.take_if(|c| matches!(c.does, Does::Visit(_)));
        }
    }

    pub(super) fn look_at_visitors(&mut self) {
        if self.visitors() == 0 {
            return;
        }
        if self.around.may != May::Slowly {
            return self.send_away();
        }
        if let Some(show) = &self.guests {
            show.slowly(self.watchers() > 0);
        }
        for client in self.clients.iter_mut().flatten() {
            if let Does::Visit(viewer) = &mut client.does {
                viewer.beat();
            }
        }
    }

    /// The first page is theirs.
    pub(super) fn has_visitors_page(&self) -> bool {
        self.config.video || self.is_open()
    }

    /// To who may not come in.
    pub(super) fn outside(&self, request: &Request, entry: &Entry) -> Answer {
        let is_login = request.path == LOGIN.as_bytes();
        match (request.out, entry) {
            (Out::Yes, Entry::Ask) if is_login => answer::log_in_again(request.head),
            (Out::Yes | Out::Asked, Entry::Ask) if !is_login => answer::stays_out(request.head),
            _ => answer::closed(request.head, entry, self.way_in()),
        }
    }

    /// The login of a browser that was logged out does not count, but for one that was typed after that.
    pub(super) fn mind_out(&self, asks: &Asks) -> Asks {
        let mut asks = asks.clone();
        let is_new = asks.request.out == Out::Asked && asks.request.path == LOGIN.as_bytes();
        if asks.request.out != Out::No && !is_new {
            asks.request.login.clear();
        }
        asks
    }

    /// Its pictures end, also in players on the same computer that were opened with the login: they come back by themselves, so they are
    /// kept away for a moment. Players with a link go on: that is no login.
    pub(super) fn log_out(&mut self, client: &Client) {
        let (peer, over_cable) = (client.peer, client.over_cable);
        if !over_cable {
            self.let_go(|from, is_cable| from == peer && !is_cable);
        }
        let is_its = |c: &mut Client| {
            matches!(c.does, Does::Watch(_))
                && (c.peer, c.over_cable, c.comes) == (peer, over_cable, Comes::Login)
        };
        let ended = self.clients.iter_mut().filter_map(|c| c.take_if(is_its));
        let ended: Vec<_> = ended.collect();
        let is_player = |c: &&Client| matches!(&c.does, Does::Watch(v) if v.is_player());
        for player in ended.iter().filter(is_player) {
            self.keep_away(player, true);
        }
    }

    /// Where the login page asks again: the first page would only show the video.
    pub(super) fn way_in(&self) -> &'static str {
        if self.has_visitors_page() {
            LOGIN
        } else {
            RECORDINGS
        }
    }
}
