//! The feed is asked to be ready before somebody watches: its encoder takes a moment, and is never opened while a drone is armed. In a
//! thread of its own, for the answer may take its time.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::client::Feed;
use crate::kept::Kept;

/// After a yes it is asked again only after so many looks: another receiver may run by then.
const RESTS: u32 = 5;

/// So the feed's answer begins when its encoder is closed and the drone is armed, and when memory was the reason.
const ARMED: &str = "Drone is armed";
const LOW: &str = "Paused: memory is low";

/// What happened to the encoder since this receiver began: "start video before arming" is no help to who did just that.
#[derive(Default)]
struct Past {
    was_ready: bool,
    was_low: bool,
}

impl Past {
    fn ready(&mut self) {
        (self.was_ready, self.was_low) = (true, false);
    }

    /// The same for the user.
    fn told(&mut self, why: String) -> String {
        if ["No receiver", "Starting"]
            .iter()
            .any(|new| why.starts_with(new))
        {
            *self = Past::default();
        }
        self.was_low |= why == LOW;
        match (why.starts_with(ARMED), self.was_ready, self.was_low) {
            (true, true, true) => "Memory was low: video again after disarming".into(),
            (true, true, false) => "Video was closed: again after disarming".into(),
            _ => why,
        }
    }
}

pub struct Ahead {
    wants: Arc<AtomicBool>,
    comes: Arc<AtomicBool>,
    is_low: Arc<AtomicBool>,
    said: Kept<Option<String>>,
}

impl Ahead {
    pub fn start(feed: Feed, every: Duration, nice: i32) -> io::Result<Self> {
        let wants = Arc::new(AtomicBool::new(false));
        let (comes, is_low) = (Arc::<AtomicBool>::default(), Arc::<AtomicBool>::default());
        let (is_wanted, pictures, low) = (wants.clone(), comes.clone(), is_low.clone());
        let (mut rests, mut past) = (0, Past::default());
        let ask = move || {
            if pictures.load(Ordering::Relaxed) {
                past.ready();
            }
            past.was_low |= low.load(Ordering::Relaxed);
            if !is_wanted.load(Ordering::Relaxed) {
                rests = 0;
                return None;
            }
            if rests > 0 {
                rests -= 1;
                return None;
            }
            let said = feed.ahead();
            if said.is_ok() {
                rests = RESTS;
                past.ready();
            }
            said.err().map(|why| past.told(why))
        };
        let said = Kept::start(every, nice, ask, || ())?;
        Ok(Ahead {
            wants,
            comes,
            is_low,
            said,
        })
    }

    /// `wants`: the feed may be shown, and nobody watches it. `comes`: its pictures do. `why_not`: ours.
    pub fn mind(&self, wants: bool, comes: bool, why_not: Option<&str>) {
        self.comes.store(comes, Ordering::Relaxed);
        self.is_low.store(why_not == Some(LOW), Ordering::Relaxed);
        self.wants.store(wants, Ordering::Relaxed);
    }

    /// Why there would be no pictures now, for the user. `None`: there would be, or nobody knows.
    pub fn why(&self) -> Option<String> {
        let is_wanted = self.wants.load(Ordering::Relaxed);
        self.said.now().flatten().filter(|_| is_wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_was_ready_before_arming_is_not_told_to_be() {
        const LATE: &str = "Drone is armed: start video before arming";
        let mut past = Past::default();
        assert_eq!(past.told(LATE.into()), LATE);
        past.ready();
        assert_eq!(past.told(LOW.into()), LOW);
        assert_eq!(
            past.told(LATE.into()),
            "Memory was low: video again after disarming"
        );
        past.ready();
        assert_eq!(
            past.told(LATE.into()),
            "Video was closed: again after disarming"
        );
        // another receiver
        past.told("Starting: measures the receiver first".into());
        assert_eq!(past.told(LATE.into()), LATE);
    }
}
