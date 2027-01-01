//! The card in the goggles, as the services see it, too: `tg_sys::card`. And how Home asks its owner for it.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::thread::Builder;
use std::time::Duration;

use home_ui::tg;
use tg_sys::card::VOLD;
pub use tg_sys::card::{Is, Slot, State, Writes, CARD};

/// To DJI's vold: a number, a command and a zero go in, "200 <number> ..." comes back
const TAKE_BACK: &[u8] = b"7333 volume detach_pc\0";
/// The number in it
const OURS: &str = "7333";
/// Checking a big card takes time
const ANSWERS: Duration = Duration::from_secs(60);
const ANSWER_MAX: u64 = 65536;

/// Its owner was asked for it, and it did not come. The services say the same
pub const STAYS_AWAY: &str = "SD card not available. Unplug USB";

/// While a computer has it. The services say the same
pub const EJECT: &str = "Eject on computer";

/// On these goggles
pub fn open() -> Slot {
    Slot::new(tg::path)
}

/// Asks the owner for a card that the computer has let go of, and waits for nothing. The card is there when `look` says so.
///
/// Only in `Is::LetGo`: vold empties the name of what is lent, checks the card and mounts it, as when the cable is pulled. From any other state of its own
/// it does nothing, and says "succeeded" all the same. Never its "volume mount": with the cable in that lends the card again
pub fn ask() -> io::Result<()> {
    if !cfg!(target_os = "android") {
        return fs::write(tg::path("/run/card_asked"), "1\n"); // the simulator has no vold
    }
    let vold = UnixStream::connect(VOLD)?;
    vold.set_write_timeout(Some(Duration::from_secs(1)))?;
    vold.set_read_timeout(Some(ANSWERS))?;
    (&vold).write_all(TAKE_BACK)?;
    // beside: the answer comes when the card was checked. Without a thread nobody hears it, and it is done all the same
    let hears = Builder::new().spawn(move || match answer(&vold) {
        Ok(said) => tg::log('I', &format!("vold, asked for the card: {said}")),
        Err(why) => tg::log('E', &format!("vold does not answer about the card: {why}")),
    });
    if let Err(why) = hears {
        tg::log('E', &format!("nobody listens to vold: {why}"));
    }
    Ok(())
}

/// vold tells everybody everything: only what carries our number is the answer. Texts end with a zero
fn answer(vold: impl Read) -> io::Result<String> {
    for text in BufReader::new(vold.take(ANSWER_MAX)).split(0) {
        let text = String::from_utf8_lossy(&text?).into_owned();
        let mut words = text.splitn(3, ' ');
        if let (Some(code), Some(OURS), Some(said)) = (words.next(), words.next(), words.next()) {
            return Ok(format!("{code} {said}"));
        }
    }
    Err(io::ErrorKind::UnexpectedEof.into())
}

/// Whether a computer has it, for one who wants to know only that
pub fn is_at_the_computer() -> bool {
    tg_sys::card::is_lent(tg::path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_services_say_the_same() {
        let (said, to_do) = tg_sys::card::STAYS_AWAY;
        assert_eq!(STAYS_AWAY, format!("{said}. {to_do}"));
        let mut lent = State::default();
        lent.is = Is::AtTheComputer;
        assert_eq!(EJECT, lent.to_do());
    }

    #[test]
    fn only_our_answer_counts() {
        let said = |b: &[u8]| answer(b).ok();
        assert_eq!(said(b"651 sdcard0 0\x00651 sdcard0 2\x00200 7333 Command succeeded\0"), Some("200 Command succeeded".into()));
        assert_eq!(said(b"200 0 Command succeeded\0"), None);
        assert_eq!(said(b""), None);
    }
}
