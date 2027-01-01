//! For the page "Streaming": what is shared now, who watches it, and an end for one of them. Whether a picture is shared is Home's to
//! change, as in Settings.

use super::link::NEEDED;
use super::*;
use crate::public::Card;

const LIST: &[u8] = b"streams";
const END: &[u8] = b"end\n";
/// To a guest of a trusted network. Home says the same.
pub(super) const LOG_IN: &str = "Log in to change";
/// Why its page stops, and waits for a press.
pub(super) const ENDED: &str = "Ended";
/// A player or a page that begins again by itself does not come back at once.
const STAYS_AWAY: Duration = Duration::from_secs(10);

/// For Home's page "Streaming" (rust/home/src/streaming_page.rs): of a picture its state, or one who watches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub label: &'static str,
    pub state: String,
    pub value: String,
}

/// The row of a viewer: a press on it sends him away.
pub const VIEWER: &str = "viewer.";

/// Whom the user has sent away.
pub(super) struct Ended {
    peer: IpAddr,
    over_cable: bool,
    is_player: bool,
    picture: Picture,
    /// By a logout: only what comes with the login. A link behind the same address is somebody else's.
    is_logged_out: bool,
    until: Instant,
}

impl Serving {
    /// `None`: something else is asked. `who`: with the password that came with it. The list stays a guest's then.
    pub(super) fn streams(&mut self, asks: &[u8], client: &Client, who: home::Who) -> Option<Does> {
        if asks == LIST {
            return Some(Does::Take(answer::said(
                self.list(client.sees_all()).into(),
            )));
        }
        let number = asks.strip_prefix(END)?;
        let number = std::str::from_utf8(number)
            .ok()
            .and_then(|n| n.parse().ok());
        let Some(number) = number else {
            return Some(Does::Take(answer::bad(&Parsed::Bad)));
        };
        match who {
            home::Who::Known | home::Who::Proven => {}
            home::Who::Kept => return Some(Does::Take(answer::refused("Password required"))),
            home::Who::Guest => return Some(Does::Take(answer::refused(LOG_IN))),
        }
        self.send_off(number);
        Some(Does::Take(answer::said(
            self.list(client.sees_all()).into(),
        )))
    }

    /// Of the page for watching: every picture that is not off, and is there.
    pub(super) fn cards(&self, client: &Client) -> Vec<Card> {
        let may_link = client.sees_all();
        let card = |picture: Picture| {
            let right = self.around.rights.of(picture);
            if !right.is_there() || picture == Picture::View && !may_link {
                return None;
            }
            let is_private = match right.mode {
                Mode::Off => return None,
                Mode::Password => true,
                Mode::Open => false,
            };
            let link = right.path().filter(|_| is_private && may_link);
            Some(Card {
                picture,
                is_private: Some(is_private),
                file: link.unwrap_or_else(|| public::file_path(picture).into()),
            })
        };
        Picture::ALL.into_iter().filter_map(card).collect()
    }

    /// One that has gone by itself meanwhile is no mistake.
    pub(super) fn send_off(&mut self, number: u32) {
        let is_it = |c: &mut Client| c.number == number && matches!(c.does, Does::Watch(_));
        let Some(gone) = self.clients.iter_mut().find_map(|c| c.take_if(is_it)) else {
            return;
        };
        self.keep_away(&gone, false);
        self.tell(Event::Log(format!("viewer ended: {}", gone.peer)));
    }

    /// It was ended, and does not come back at once.
    pub(super) fn keep_away(&mut self, gone: &Client, is_logged_out: bool) {
        let Does::Watch(viewer) = &gone.does else {
            return;
        };
        let now = Instant::now();
        self.ended_ones.retain(|e| e.until > now);
        self.ended_ones.push(Ended {
            peer: gone.peer,
            over_cable: gone.over_cable,
            is_player: viewer.is_player(),
            picture: viewer.video.unwrap_or(Picture::View),
            is_logged_out,
            until: now + STAYS_AWAY,
        });
    }

    pub(super) fn was_ended(&self, client: &Client, is_player: bool, picture: Picture) -> bool {
        let now = Instant::now();
        self.ended_ones.iter().any(|e| {
            (e.peer, e.over_cable) == (client.peer, client.over_cable)
                && (e.is_player, e.picture) == (is_player, picture)
                && (!e.is_logged_out || client.comes == Comes::Login)
                && e.until > now
        })
    }

    /// To Home, when it is another one: when somebody comes or goes, else once a second at most.
    pub(super) fn tell_shared(&mut self) {
        let now = self.lines();
        if now != self.told {
            self.told.clone_from(&now);
            self.tell(Event::Shared(now));
        }
    }

    fn lines(&self) -> Vec<Line> {
        let states = Picture::ALL.into_iter().filter_map(|p| self.state_line(p));
        states
            .chain(self.clients.iter().flatten().filter_map(viewer_line))
            .collect()
    }

    fn state_line(&self, picture: Picture) -> Option<Line> {
        let right = self.around.rights.of(picture);
        if right.mode == Mode::Off {
            return None;
        }
        let state = match (state(&right.why), self.viewers_of(picture)) {
            ("", _) if !right.note.is_empty() => state(&right.note).into(),
            ("", 1) => "1 viewer".into(),
            ("", many) => format!("{many} viewers"),
            (why, _) => why.into(),
        };
        Some(Line {
            id: format!("state-{}", picture.name()),
            label: public::name(picture),
            state,
            value: String::new(),
        })
    }

    fn viewers_of(&self, picture: Picture) -> usize {
        let watches = |c: &&Client| matches!(&c.does, Does::Watch(v) if v.video == Some(picture));
        self.clients.iter().flatten().filter(watches).count()
    }

    /// `is_known`: a guest of the network would keep a link when it goes, ends nobody, and is not told from where somebody watches.
    fn list(&self, is_known: bool) -> String {
        let streams = Picture::ALL.map(|p| self.stream(p, is_known)).join(",");
        let viewers: Vec<_> = self
            .clients
            .iter()
            .flatten()
            .filter_map(|c| viewer(c, is_known))
            .collect();
        format!(
            "{{\"streams\":[{streams}],\"may_end\":{is_known},\"password\":{},\"viewers\":[{}]}}",
            self.config.login.is_some(),
            viewers.join(",")
        )
    }

    fn stream(&self, picture: Picture, may_link: bool) -> String {
        let right = self.around.rights.of(picture);
        let viewers = self.viewers_of(picture);
        let film = self.films[picture as usize].as_ref();
        let now = film.map(Film::numbers).unwrap_or_default();
        let link = right.path().filter(|_| may_link).unwrap_or_default();
        let why = match right.mode {
            Mode::Off => "",
            _ if picture == Picture::View && !may_link => NEEDED,
            _ => &right.why,
        };
        let note = if why.is_empty() { &right.note } else { "" };
        format!(
            "{{\"id\":\"{}\",\"mode\":\"{}\",\"name\":\"{}\",\"why\":\"{}\",\"note\":\"{}\",\"state\":\"{}\",\"watch\":\"{}\",\"file\":\"{}\",\"link\":\"{link}\",\
             \"viewers\":{viewers},\"wide\":{},\"high\":{},\"pictures\":{:.1},\"bytes\":{}}}",
            picture.name(),
            right.mode.name(),
            public::name(picture),
            plain(why),
            plain(note),
            state(why),
            public::watch_path(picture),
            public::file_path(picture),
            now.size[0],
            now.size[1],
            now.pictures,
            now.bytes,
        )
    }
}

fn kind(viewer: &Viewer) -> &'static str {
    if viewer.is_player() {
        "Player"
    } else {
        "Browser"
    }
}

/// In minutes: with seconds the goggles would draw it all the time.
fn viewer_line(client: &Client) -> Option<Line> {
    let Does::Watch(viewer) = &client.does else {
        return None;
    };
    let picture = viewer.video.map_or("Small pictures", public::name);
    let from = if client.over_cable {
        "USB".into()
    } else {
        client.peer.to_string()
    };
    Some(Line {
        id: format!("{VIEWER}{}", client.number),
        label: kind(viewer),
        state: format!("{picture}, {from}"),
        value: match client.since.elapsed().as_secs() / 60 {
            0 => "< 1 min".into(),
            minutes => format!("{minutes} min"),
        },
    })
}

fn viewer(client: &Client, is_known: bool) -> Option<String> {
    let Does::Watch(viewer) = &client.does else {
        return None;
    };
    let kind = kind(viewer);
    let from = match (is_known, client.over_cable) {
        (false, _) => String::new(),
        (true, true) => "\"from\":\"USB\",".into(),
        (true, false) => format!("\"from\":\"{}\",", client.peer),
    };
    let picture = viewer.video.map_or("Small pictures", public::name);
    Some(format!(
        "{{\"n\":{},\"kind\":\"{kind}\",{from}\"picture\":\"{picture}\",\"seconds\":{}}}",
        client.number,
        client.since.elapsed().as_secs()
    ))
}

/// The same in a word or two.
pub(super) fn state(why: &str) -> &'static str {
    const ARMED: &str = "Drone armed";
    const ALL: [(&str, &str); 15] = [
        (NEEDED, NEEDED),
        ("Starting", "Starting"),
        ("Paused", "Paused"),
        ("Locked", "Locked"),
        ("Drone is armed", ARMED),
        (ARMED, ARMED),
        ("Video was closed", ARMED),
        ("Memory was low", "Memory low"),
        ("No receiver", "No receiver"),
        ("Receiver stopped", "Receiver stopped"),
        ("Encoder stopped", "Encoder stopped"),
        ("DJI drone", "DJI drone"),
        ("In use", "In use"),
        ("No front camera video", "No front camera"),
        ("", "Not available"),
    ];
    let is_it = |(begins, _): &&(&str, &str)| why.starts_with(begins);
    let found = ALL.iter().find(is_it).filter(|_| !why.is_empty());
    found.map_or("", |(_, state)| state)
}

/// Our own words, which have nothing that JSON would read in another way; a receiver's own name may be in them.
fn plain(text: &str) -> String {
    let safe = text.chars().filter(|c| !c.is_control() && *c != '\\');
    let safe: String = safe.map(|c| if c == '"' { '\'' } else { c }).collect();
    safe
}

#[cfg(test)]
mod tests {
    use super::state;

    #[test]
    fn a_state_is_a_word_or_two() {
        for (why, wanted) in [
            ("", ""),
            ("Starting: measures the receiver first", "Starting"),
            ("Paused: memory is low", "Paused"),
            ("Drone is armed: start video before arming", "Drone armed"),
            ("Video was closed: again after disarming", "Drone armed"),
            ("Memory was low: video again after disarming", "Memory low"),
            ("Locked beside Analog", "Locked"),
            ("No receiver running", "No receiver"),
            ("DJI drone lost while armed", "DJI drone"),
            ("DJI drone connected", "DJI drone"),
            ("Encoder stopped: restart the goggles", "Encoder stopped"),
            ("The service \"mdc\" has no such channel", "Not available"),
        ] {
            assert_eq!(state(why), wanted, "{why}");
        }
    }
}
