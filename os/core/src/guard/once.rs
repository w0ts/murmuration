//! `tinkerglass_core guard-once [root]`: tgd starts it when a session ends for good. The core and its guard are gone by then, and
//! with them everybody who would give DJI's radio back for a receiver that died. It ends when no note is left.

use std::io;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use super::decide::Seen;
use super::keep::SWITCH;
use super::look::{held, Places};
use super::{alone, end_word, lock_file, Round, ROUND};

/// The core and its guard may still be ending.
const ENDS: u32 = 20;
/// Three tries, and the time between them.
const LONGEST: Duration = Duration::from_secs(150);

pub fn once(root: &Path) -> io::Result<()> {
    let end = end_word()?;
    let places = Places::new(root);
    let boot = places.boot()?;
    if !places.data.join(SWITCH).exists() || !places.any_note(&boot) {
        return Ok(());
    }
    let lock = lock_file(&places)?;
    alone(&lock, ENDS)?;
    let core = places.data.join("run/core/core.lock");
    for _ in 0..ENDS {
        if held(&core) == Seen::No {
            break;
        }
        thread::sleep(ROUND);
    }
    let mut round = Round::new(places, boot);
    let began = Instant::now();
    eprintln!("guard: once, after the last session");
    while !end.load(Ordering::Relaxed) && began.elapsed() < LONGEST {
        round.step();
        // a new session has a guard of its own
        if round.is_done() || held(&core) != Seen::No {
            return Ok(());
        }
        thread::sleep(ROUND);
    }
    Err(io::Error::other("a receiver's note is still there"))
}
