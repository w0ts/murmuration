//! DJI's link: the radio is only taken from an aircraft on it when the user says that it is disarmed.

use std::path::PathBuf;

use home_radio::{Because, Link, Phase, Sure};

use super::{About, Asking, Receive, Turn};
use crate::home::{Ground, Place, Wish};
use crate::link::{DjiLink, Stands};
use crate::notes::{field, of_boot, read, store};

const ANSWERED: &str = "answered";
/// Until DJI's radio says again who is linked
const LISTENED_MS: i64 = 10_000;
/// Home says it in every round while tg-listen runs
const LISTENS_MS: i64 = 500;

impl Receive {
    pub(crate) fn file(&self, name: &str) -> PathBuf {
        self.root.join("run/radio").join(name)
    }

    /// tg-listen still has the radio. It has fpvOS' lock, but it is not fpvOS
    pub(crate) fn is_listening(&self, t: &Turn) -> bool {
        self.listened.is_some_and(|at| t.a.now - at < LISTENS_MS)
    }

    /// To be read before the clock is: DjiLink::parse()
    fn dji_said(&self) -> String {
        read(&self.file("dji"), 255).unwrap_or_default()
    }

    pub(crate) fn dji_now(&self, t: &Turn) -> DjiLink {
        let link = DjiLink::parse(&self.dji_said(), t.radio.boot(), (t.a.up)());
        // when DJI's user interface is gone nobody knows
        if link.pid == 0 || !(t.a.lives)(link.pid) {
            return link.of_a_dead_one();
        }
        // its radio is ours for a round, and nobody was linked when it was taken: so the user is not asked who is.
        // Only while DJI's user interface still says of this moment that none was lost: when it hangs nobody knows, also not after a search
        let none_lost = link.lost == Some(0) || (self.link_end.is_off && link.lost == Some(self.asking.answered));
        let ours = none_lost && self.listened.is_some_and(|at| t.a.now - at < LISTENED_MS);
        DjiLink { linked: link.linked.or(ours.then_some(false)), ..link }
    }

    /// Read this moment. While a receiver has the radio, or gets it, DJI does not have it
    pub fn stands(&self, t: &Turn) -> Stands {
        let dji = self.dji_now(t);
        let why = if t.is_djis() { dji.ground(self.asking.answered) } else { Ground::Free };
        Stands { why, losses: dji.losses }
    }

    pub fn ground(&self, t: &Turn) -> Ground {
        self.stands(t).why
    }

    /// For what takes the radio by itself: DJI's radio has said that nobody is there. "Not linked" alone is also the first word of DJI's
    /// user interface, and an old one when its radio does not answer
    pub fn surely_nobody(&self, t: &Turn) -> bool {
        self.ground(t) == Ground::Free && self.dji_now(t).heard
    }

    /// The same for what lies over DJI's picture and leaves the radio alone
    pub fn stands_screen(&self, t: &Turn) -> Stands {
        let dji = self.dji_now(t);
        let why = if t.is_djis() { dji.screen(self.asking.answered, self.asking.unsure) } else { Ground::Free };
        Stands { why, losses: dji.losses }
    }

    /// One was armed when it was lost, and the user has not answered for it: nothing covers DJI's picture, and nothing else is locked
    pub fn lost_armed(&self) -> bool {
        self.dji.lost_armed(self.asking.answered)
    }

    /// What stands against covering DJI's picture, as it was last looked at
    pub fn over_dji(&self) -> Ground {
        self.dji.screen(self.asking.answered, self.asking.unsure)
    }

    /// The loss that the user has answered for, for who looks at the link by himself; 0: none
    pub fn answered(&self) -> i32 {
        self.asking.answered
    }

    /// What the user has answered to a link that nobody tells of, for who looks at the link by himself
    pub fn unsure(&self) -> Option<i64> {
        self.asking.unsure
    }

    /// The question about that one, or about a link that nobody tells of any more, where the front camera is wanted. Its Yes takes no radio. Whether it is open now
    pub fn asks_for_camera(&mut self, t: &mut Turn) -> bool {
        let stands = self.stands_screen(t);
        let asks = matches!(stands.why, Ground::Lost | Ground::Unknown) && !self.in_flight(t);
        if asks {
            self.ask_user(t, stands, About::Camera);
        }
        asks
    }

    /// The question before Settings, or this section, covers DJI's picture: only where nobody knows of the link. Whether it is open now
    pub fn asks_for_settings(&mut self, t: &mut Turn, section: Option<(Place, usize)>) -> bool {
        let stands = self.stands_screen(t);
        let asks = !self.receives() && stands.why == Ground::Unknown && !self.in_flight(t);
        if asks {
            self.ask_user(t, stands, About::Settings(section));
        }
        asks
    }

    /// DJI's link lost one, and the user has not answered for it: who takes the radio asks first
    pub fn lost_one(&self) -> bool {
        self.dji.lost.is_some_and(|n| n > self.asking.answered)
    }

    pub(crate) fn link(&self, t: &Turn) -> Link {
        let dji = self.dji_now(t);
        let connected = match dji.linked {
            Some(true) => Sure::Yes,
            Some(false) => Sure::No,
            None => Sure::Unknown,
        };
        Link { connected, losses: dji.lost.and_then(|n| u32::try_from(n).ok()) }
    }

    /// Whether the user is asked first. With an armed one the switch refuses
    pub(crate) fn asks_first(&mut self, t: &mut Turn, about: About) -> bool {
        let stands = self.stands(t);
        if stands.why == Ground::Free || t.radio.says_armed() {
            return false;
        }
        self.ask_user(t, stands, about);
        true
    }

    pub(super) fn ask_user(&mut self, t: &mut Turn, asked: Stands, about: About) {
        let from = if matches!(t.a.place, Place::Starting | Place::Failed) { Place::Home } else { t.a.place };
        self.asking = Asking { asked, about, from, ..self.asking };
        t.go(Place::Ground, 0);
    }

    pub fn answer(&mut self, t: &mut Turn, yes: bool) {
        let Asking { asked, about, from, .. } = self.asking;
        if about == About::EndLink && !self.may_go_on_ending(t, yes) {
            t.go(from, 0);
            return;
        }
        let covers = matches!(about, About::Camera | About::Settings(_));
        let (now, stops) = (if covers { self.stands_screen(t) } else { self.stands(t) }, matches!(about, About::Stop(_)));
        // linked again meanwhile: there is nothing to be said about it any more
        let still = match about {
            About::Camera => matches!(now.why, Ground::Lost | Ground::Unknown),
            About::Settings(_) => !self.no_settings(t),
            _ => true,
        };
        let yes = yes && still;
        if yes && !stops && now.is_new(asked) {
            self.asking.asked = now;
            t.go(Place::Ground, 0);
            return;
        }
        t.go(from, if from == Place::Channel { -1 } else { 0 });
        if yes && !stops {
            // free by itself meanwhile: nothing was answered
            self.disarmed(t, now);
            if covers && now.why == Ground::Unknown {
                self.is_off(t);
            }
            self.asking.good_for = if covers { 0 } else { now.good_for() };
        }
        match about {
            About::Scan(source) if yes => self.scan_now(t, source, Because::UserSaid),
            About::Scan(_) => self.note = "No scan: DJI drone may be active".into(),
            About::Start if yes => {
                self.start_now(t, self.wanted.clone(), Because::UserSaid);
            }
            About::Stop(said) if yes => self.stop_anyway(t, said),
            About::Look if yes => t.wishes.push(Wish::Look),
            About::EndLink if yes => self.end_link(t, now),
            About::Settings(section) if yes => {
                t.wishes.push(Wish::Settings);
                t.wishes.extend(section.map(|(place, at)| Wish::Section(place, at)));
            }
            About::Settings(_) => t.wishes.push(Wish::Leave),
            About::Start | About::Stop(_) | About::Look | About::Camera | About::EndLink => {}
        }
        if t.is_djis() {
            self.asking.good_for = 0; // nothing came of it
        }
    }

    // ---- what was answered ----

    /// For Home when it starts again, and for who takes the radio by itself
    pub fn load_answer(&mut self, t: &Turn) {
        let text = read(&self.file(ANSWERED), 127).unwrap_or_default();
        let lost = of_boot(&text, t.radio.boot()).and_then(|text| field(text, "lost")?.parse().ok());
        self.asking.answered = lost.filter(|n| *n >= 0).unwrap_or(0);
        self.asking.unsure = of_boot(&text, t.radio.boot()).and_then(|text| field(text, "unsure")?.parse().ok());
    }

    pub(super) fn keep_answer(&mut self, t: &mut Turn, lost: i32) {
        if lost == self.asking.answered {
            return;
        }
        self.asking.answered = lost;
        self.save_answers(t);
    }

    /// Nobody tells of the link any more, and the user said that the drone is off: the loss that came with it has a number, an old word its time, none at all 0
    fn is_off(&mut self, t: &mut Turn) {
        let link = self.dji_now(t);
        match link.lost.filter(|n| *n > 0) {
            Some(lost) => self.keep_answer(t, lost),
            None => {
                self.asking.unsure = Some(link.at.unwrap_or(0));
                self.save_answers(t);
            }
        }
    }

    fn save_answers(&mut self, t: &mut Turn) {
        let (boot, lost) = (t.radio.boot(), self.asking.answered);
        let unsure = self.asking.unsure.map(|at| format!("unsure={at}\n")).unwrap_or_default();
        if let Err(why) = store(&self.file(ANSWERED), &format!("boot={boot}\nlost={lost}\n{unsure}")) {
            t.wishes.push(Wish::Warn(format!("the answer about the DJI drone was not kept: {why}")));
        }
    }

    /// The user said so of what they were asked about: not asked again about that loss
    pub fn disarmed(&mut self, t: &mut Turn, asked: Stands) {
        if let Some(lost) = asked.losses.filter(|_| asked.why == Ground::Lost) {
            self.keep_answer(t, lost);
        }
    }

    /// The same, asked before something that covers DJI's picture: also where nobody tells of the link
    pub fn vouched(&mut self, t: &mut Turn, asked: Stands) {
        if asked.why == Ground::Unknown && self.stands_screen(t).why == Ground::Unknown {
            self.is_off(t);
        }
        self.disarmed(t, asked);
    }

    /// DJI has the radio again. The answer holds until then, and for the loss that came with it
    pub(super) fn ground_tick(&mut self, t: &mut Turn, was: Phase) {
        if t.phase() == was || !t.is_djis() {
            return;
        }
        let good_for = std::mem::take(&mut self.asking.good_for);
        if let Some(lost) = self.dji_now(t).lost.filter(|n| *n > 0 && *n <= good_for) {
            self.keep_answer(t, lost);
        }
    }
}
