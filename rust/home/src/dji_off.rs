//! "Ignore" ends DJI's link, by switching DJI's radio off (rust/app/src/rest.rs). Off as delivered: only with `on` in the file
//! `data/home/dji_cut`, which nobody but a person writes, by hand. Without it "Ignore" hides the drone, and its link stays.
//!
//! What is known of a DJI drone is never "disarmed" (link.rs), so:
//!   armed, by any word    never. It is said that the link stays
//!   linked, not known     the user is asked, and told what the drone loses. Only the Yes ends it
//!   lost, or nothing said nothing is ended: there is no link, and the drone may be flying
//! The loss that follows from it is answered for with that Yes, as with the start of a receiver.

use std::process::ExitCode;

use crate::link::DjiLink;
use crate::notes::{field, of_boot};

pub const SWITCH: &str = "data/home/dji_cut";
pub const REQUEST: &str = "run/radio/rest";
pub const LOCK: &str = "run/radio/rest.lock";
pub const MARK: &str = "run/radio/rest.on";
pub const NOTE: &str = "run/radio/radio";
pub const WANT: &str = "run/radio/want";

/// How the program ends
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// DJI's radio was off, and is there again
    Back = 0,
    /// It could not be switched off, and is there
    Failed = 1,
    /// Nothing was touched
    Refused = 2,
    NotBack = 4,
}

impl From<End> for ExitCode {
    fn from(end: End) -> Self {
        Self::from(end as u8)
    }
}

impl End {
    /// None: it was killed, and nobody knows
    pub fn of(code: Option<i32>) -> Option<Self> {
        [Self::Back, Self::Failed, Self::Refused, Self::NotBack].into_iter().find(|end| Some(*end as i32) == code)
    }
}

/// `losses`: how many had been lost when the user was asked. One more, and it is another connection
pub fn request(boot: &str, losses: i32) -> String {
    format!("boot={boot}\nrest=off\nlosses={losses}\n")
}

pub fn is_wanted(request: &str, boot: &str) -> bool {
    request.ends_with('\n') && of_boot(request, boot).is_some_and(|text| field(text, "rest") == Some("off"))
}

/// Right before the cut. Anything unclear is a no: `linked` of this moment, no word "armed", and the same connection
pub fn may_end(request: &str, dji: &str, boot: &str, up: i64, lives: &dyn Fn(i32) -> bool) -> bool {
    let link = DjiLink::parse(dji, boot, Some(up));
    let asked = of_boot(request, boot).and_then(|text| field(text, "losses")?.parse::<i32>().ok());
    is_wanted(request, boot)
        && DjiLink::answers(dji, boot, up)
        && link.linked == Some(true)
        && link.armed != Some(true)
        && link.losses.is_some()
        && link.losses == asked
        && link.pid > 0
        && lives(link.pid)
}

/// Title, question, what the drone loses, Cancel and Yes. A remote of its own keeps the drone; RC Motion and FPV Remote reach it through the goggles
pub(crate) fn question(aircraft: &str) -> (String, String, &'static str, [&'static str; 2]) {
    let who = if aircraft.is_empty() { "DJI drone" } else { aircraft };
    (
        format!("End link to {who}?"),
        "Arm state unknown. On the ground and disarmed?".into(),
        "Video ends. RC Motion, FPV Remote: control lost",
        ["Keep link", "Disarmed: end"],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINKED: &str = "boot=b\npid=7\nlinked=1\narmed=-1\nlost=0\nlosses=2\nat=50000\n";

    #[test]
    fn only_when_all_of_it_is_so() {
        let may = |request: &str, dji: &str, up| may_end(request, dji, "b", up, &|pid| pid == 7);
        let asked = request("b", 2);
        assert!(may(&asked, LINKED, 50_100));
        for (from, to, why) in [
            ("armed=-1", "armed=1", "armed"),
            ("linked=1", "linked=0", "it has gone"),
            ("linked=1", "linked=-1", "nobody knows"),
            ("linked=1\n", "", "nothing is said"),
            ("losses=2", "losses=3", "another connection"),
            ("losses=2\n", "", "which connection is not known"),
            ("pid=7", "pid=8", "who said it has ended"),
            ("boot=b", "boot=a", "another start"),
            ("at=50000\n", "", "without its time"),
        ] {
            assert!(!may(&asked, &LINKED.replace(from, to), 50_100), "{why}");
        }
        // an old word may only warn
        assert!(!may(&asked, LINKED, 60_001) && !may(&asked, LINKED, 40_000));
        for cut in 0..LINKED.len() {
            assert!(!may(&asked, &LINKED[..cut], 50_100), "cut after {cut}");
        }
        for request in ["", "boot=a\nrest=off\nlosses=2\n", "boot=b\nrest=dji\nlosses=2\n", "boot=b\nrest=off\n", &request("b", 1)] {
            assert!(!may(request, LINKED, 50_100), "{request}");
        }
    }

    #[test]
    fn how_it_ended() {
        let of = [Some(0), Some(1), Some(2), Some(4), Some(3), None].map(End::of);
        assert_eq!(of, [Some(End::Back), Some(End::Failed), Some(End::Refused), Some(End::NotBack), None, None]);
    }
}
