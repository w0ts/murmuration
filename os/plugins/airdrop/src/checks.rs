//! What is asked before somebody gets something: is there an aircraft or a receiver, who may see the screen, is the network the one that
//! the user trusts, is login data on the screen, is a recording written. Some of it goes through many files or waits for another
//! program, so none of it runs in the thread that sends: that one reads the last answers, and an old one opens nothing.

use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use plugin_share::client::{is_late, Rights, Serves, Share};
use plugin_share::kept::Kept;
use plugin_share::trust;
use tg_plugin::Trusted;

use crate::may::{May, Sources};

/// Home makes this file, below `/` of the goggles, before it shows a password or the user name (`rust/app/src/secret.rs`).
const SECRET: &str = "data/tinkerglass/run/home/secret";
/// To look at the open files of all programs takes the processor for a while: everybody else goes first.
const CARD_NICE: i32 = 10;

/// That can take seconds then. A recording that begins stops a download at the first look that ends after it.
const CARD_COUNTS: Duration = Duration::from_secs(10);

/// All but the card: it is asked for each request.
#[derive(Clone)]
pub struct Around {
    /// Without the card.
    pub may: May,
    pub rights: Rights,
    /// Whether the network is the one that the user trusts. `None`: the Wi-Fi's program was silent, and may only have been busy.
    pub trust: Option<bool>,
    /// The sharing service knows that we are there.
    pub is_there: bool,
}

impl Around {
    /// While nobody knows.
    pub fn closed() -> Self {
        Around {
            may: May::Not("Starting".into()),
            rights: Rights::none(),
            trust: Some(false),
            is_there: false,
        }
    }
}

pub struct Checks {
    pub around: Kept<Around>,
    /// Of the card alone.
    pub card: Kept<May>,
    /// Bytes a second that all browsers together get over the Wi-Fi, for the sharing service.
    pub uses: Arc<AtomicUsize>,
}

/// Where it looks.
pub struct Places {
    pub card: Sources,
    pub share: Share,
    /// Ours, for the sharing service.
    pub port: Arc<AtomicU16>,
    pub trusted: Arc<Mutex<Option<Trusted>>>,
}

impl Checks {
    /// `told`: after each answer.
    pub fn start(
        at: Places,
        look: Duration,
        told: impl Fn() + Clone + Send + 'static,
    ) -> std::io::Result<Self> {
        let sources = at.card.clone();
        let card = move || May::card(&sources);
        let uses = Arc::new(AtomicUsize::new(0));
        let mut asker = Asker {
            uses: uses.clone(),
            at,
            look,
            serves: None,
            served: 0,
            before: None,
            silent: None,
        };
        Ok(Checks {
            uses,
            around: Kept::start(look, 0, move || asker.around(), told.clone())?,
            card: Kept::start(look, CARD_NICE, card, told)?.slow(CARD_COUNTS),
        })
    }
}

pub fn is_secret(root: &std::path::Path) -> bool {
    // not known: it is
    root.join(SECRET).try_exists().unwrap_or(true)
}

struct Asker {
    at: Places,
    uses: Arc<AtomicUsize>,
    look: Duration,
    serves: Option<Serves>,
    /// The port that it knows.
    served: u16,
    /// The last rights. `None`: the sharing service did not answer the last time.
    before: Option<Rights>,
    /// Since when the Wi-Fi's program says nothing.
    silent: Option<Instant>,
}

impl Asker {
    fn around(&mut self) -> Around {
        // the sharing service begins after us, and may begin again
        let port = self.at.port.load(Ordering::Relaxed);
        if port != self.served || !self.serves.as_ref().is_some_and(Serves::holds) {
            self.serves = self.at.share.serves(port);
            self.served = port;
        }
        // the answer below counts it already
        let uses = self.uses.load(Ordering::Relaxed);
        self.serves = self.serves.take().filter(|serves| serves.uses(uses));
        Around {
            may: May::around(&self.at.card),
            rights: self.rights(),
            trust: self.trust(),
            is_there: self.serves.is_some(),
            // the last one: it changes the fastest
        }
    }

    /// One late answer sends nobody away.
    fn rights(&mut self) -> Rights {
        let (now, before) = match self.at.share.rights() {
            Ok(rights) => (Some(rights.clone()), Some(rights)),
            Err(e) if is_late(&e) => (self.before.take(), None),
            Err(_) => (None, None),
        };
        self.before = before;
        now.unwrap_or_else(Rights::none)
    }

    fn trust(&mut self) -> Option<bool> {
        let trusted = self.at.trusted.lock();
        let trusted = trusted.unwrap_or_else(PoisonError::into_inner).clone();
        let begun = Instant::now();
        let now = trust::now(trusted.as_ref());
        if now.is_some() {
            self.silent = None;
            return now;
        }
        let since = *self.silent.get_or_insert(begun);
        (since.elapsed() >= self.look && since != begun).then_some(false)
    }
}
