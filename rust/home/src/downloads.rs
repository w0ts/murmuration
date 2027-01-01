//! The recordings on the web page, for everybody on a Wi-Fi where the wearer wants no login: they may be downloaded,
//! and it is said where they are shared: at the switch of the web page, and at "Share in a browser". Whether positions go with them
//! says what is on the card (positions.rs), not the setting for new ones.

use crate::home::Home;
use crate::kit::WARN;
use crate::rows::Page;
use crate::services::{Service, BROWSER};

/// The web page has this row while it is so (os/plugins/airdrop/src/lib.rs). Its state says it
pub const OPEN: &str = "no-password";

/// `None`: a password is needed, or nobody gets there
fn warning(h: &Home) -> Option<String> {
    let web = h.services.list.iter().find(|s| s.id == BROWSER && s.is_on())?;
    let said = &web.rows.iter().find(|r| r.id == OPEN)?.state;
    Some(format!("{said}{}", if h.card.no_positions { "" } else { ", GPS included" }))
}

/// In the row that shares them
pub fn warn(h: &Home, page: &mut Page, row: i32) {
    let Some(said) = warning(h) else { return };
    if let Some(row) = page.rows.iter_mut().find(|r| r.id == row) {
        (row.state, row.color) = (said.into(), Some(WARN));
    }
}

pub fn is_web(s: Option<&Service>) -> bool {
    s.is_some_and(|s| s.id == BROWSER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::{Field, Kind};
    use crate::group::GPS;
    use crate::home::{Nav, Place};
    use crate::parts::{Part, Parts, HOME};
    use crate::recordings::Card;
    use crate::services::{Phase, ServiceRow, Services};

    fn home(phase: Phase, is_open: bool, gps: &str) -> Home<'static> {
        let row = |id: &str, state: &str| ServiceRow { id: id.into(), label: id.into(), state: state.into(), ..ServiceRow::default() };
        let said = is_open.then(|| row(OPEN, "No password: open to this Wi-Fi"));
        let rows = [Some(row("address0", "")), said].into_iter().flatten().collect();
        let web = Service { id: BROWSER.into(), name: "Web page".into(), phase, rows, ..Service::default() };
        let gps = Field { kind: Kind::Switch, key: GPS.into(), value: gps.into(), ..Field::default() };
        let own = Part { id: HOME.into(), fields: vec![gps], ..Part::default() };
        Home {
            services: Services { list: vec![web], seen: true, there: true, ..Services::default() },
            parts: Parts { list: vec![own], known: true, ..Parts::default() },
            ..Home::default()
        }
    }

    /// The states of its page, the switch first
    fn states(h: &Home) -> Vec<String> {
        crate::list::page(h, &Nav { place: Place::Service, ..Nav::default() }).rows.iter().map(|r| r.state.to_string()).collect()
    }

    #[test]
    fn it_is_said_at_the_switch_while_everybody_may_download() {
        const ALL: &str = "No password: open to this Wi-Fi";
        let with = |gps: &str, no_positions: bool| Home { card: Card { no_positions, ..Card::default() }, ..home(Phase::On, true, gps) };
        assert_eq!(states(&with("off", true)), [ALL, ""], "once, and no row of its own");
        // an older recording still has one
        assert_eq!(states(&with("off", false)), [&format!("{ALL}, GPS included"), ""]);
        assert_eq!(states(&with("on", true)), [ALL, ""], "none of them has one yet");
        assert_eq!(states(&home(Phase::On, false, "on")), ["", ""]);
        assert_eq!(states(&home(Phase::Off, true, "on")), ["", ""]);
    }

    #[test]
    fn and_where_one_is_shared() {
        use crate::clips::Clip;
        use crate::movie::Movie;
        use crate::recordings::SHARE;
        let clips = [Clip { name: "DJI_1.MP4".into(), when: 1, bytes: 1, parts: 0 }];
        let movies = [Movie::default()];
        let mut h = home(Phase::On, true, "on");
        h.card = Card { clips: &clips, movies: &movies, total: 1, ..Card::default() };
        let state =
            |h: &Home| crate::list::page(h, &Nav { place: Place::Clip, ..Nav::default() }).rows.iter().find(|r| r.id == SHARE).unwrap().state.to_string();
        assert!(state(&h).ends_with("GPS included"));
        h.services.list.clear();
        assert_eq!(state(&h), "");
    }
}
