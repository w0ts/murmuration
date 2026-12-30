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
            return DjiLink::default();
        }
        // its radio is ours for a round, and nobody was linked when it was taken: so the user is not asked who is.
        // Only while DJI's user interface still says of this moment that none was lost: when it hangs nobody knows, also not after a search
        let ours = link.lost == Some(0) && self.listened.is_some_and(|at| t.a.now - at < LISTENED_MS);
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

    /// DJI's link lost one, and the user has not answered for it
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
        let (now, stops) = (self.stands(t), matches!(about, About::Stop(_)));
        if yes && !stops && now.is_new(asked) {
            self.asking.asked = now;
            t.go(Place::Ground, 0);
            return;
        }
        t.go(from, if from == Place::Channel { -1 } else { 0 });
        if yes && !stops {
            // free by itself meanwhile: nothing was answered
            self.disarmed(t, now);
            self.asking.good_for = now.good_for();
        }
        match about {
            About::Scan(source) if yes => self.scan_now(t, source, Because::UserSaid),
            About::Scan(_) => self.note = "No scan: DJI drone may be active".into(),
            About::Start if yes => {
                self.start_now(t, self.wanted.clone(), Because::UserSaid);
            }
            About::Stop(said) if yes => self.stop_anyway(t, said),
            About::Look if yes => t.wishes.push(Wish::Look),
            About::Start | About::Stop(_) | About::Look => {}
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
    }

    fn keep_answer(&mut self, t: &mut Turn, lost: i32) {
        if lost == self.asking.answered {
            return;
        }
        self.asking.answered = lost;
        if let Err(why) = store(&self.file(ANSWERED), &format!("boot={}\nlost={lost}\n", t.radio.boot())) {
            t.wishes.push(Wish::Warn(format!("the answer about the DJI drone was not kept: {why}")));
        }
    }

    /// The user said so of what they were asked about: not asked again about that loss
    pub fn disarmed(&mut self, t: &mut Turn, asked: Stands) {
        if let Some(lost) = asked.losses.filter(|_| asked.why == Ground::Lost) {
            self.keep_answer(t, lost);
        }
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
