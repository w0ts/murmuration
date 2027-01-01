//! "Start on", a setting of each receiver without pairing: a start goes to its last channel, or opens its channels with a scan. Kept in
//! the fleet's file. It counts for a press on the receiver's tile. Auto-start goes to the last channel, always: the goggles may have been
//! restarted in flight, and no receiver tells a drone too weak for a picture from none (signal=0 for both). So do a drone's tile, a search,
//! the radio's channel and what comes back after a crash: each to its own channel.

use crate::channels::Source;
use crate::fleet::{Craft, Fleet};
use crate::home::{Home, Wish};
use crate::rows::Row;

/// In the file
const SCAN: &str = "scan";

/// Those whose channels tell who flies: nothing is paired
pub fn is_for(source: Source) -> bool {
    matches!(source, Source::Analog)
}

/// It can listen on all channels
fn can(installed: &dyn Fn(&str) -> bool, source: Source) -> bool {
    is_for(source) && installed(source.about().id)
}

/// Whether a start of this one is a scan. What cannot scan goes to its last channel, whatever was chosen
pub fn is_scan(fleet: &Fleet, installed: &dyn Fn(&str) -> bool, source: Source) -> bool {
    fleet.scans[source as usize] && can(installed, source)
}

/// The lines of the fleet's file
pub fn text(scans: [bool; 4]) -> String {
    Source::ALL.into_iter().filter(|s| scans[*s as usize]).map(|s| format!("start.{}={SCAN}\n", s.about().id)).collect()
}

/// With that line of it. A word that makes no sense: the last channel
pub fn read(scans: [bool; 4], key: &str, value: &str) -> [bool; 4] {
    let Some(source) = key.strip_prefix("start.").and_then(Source::from_id).filter(|s| is_for(*s)) else { return scans };
    let mut out = scans;
    out[source as usize] = value == SCAN;
    out
}

// ---- on the receiver's page ----

pub fn row<'a>(h: &Home, id: i32, source: Source) -> Option<Row<'a>> {
    let (help, value) = if h.fleet.scans[source as usize] { ("Auto-start: last channel", "Scan") } else { ("", "Last channel") };
    can(&|engine| h.parts.installed(engine), source).then(|| Row::new(id, "Start on").help(help).value(value).turns(true))
}

pub fn turned(fleet: &Fleet, source: Source) -> Fleet {
    let mut scans = fleet.scans;
    scans[source as usize] = !scans[source as usize];
    Fleet { scans, ..fleet.clone() }
}

// ---- on its tile ----

/// A press scans. Not while another receiver runs: its picture is not taken away for a scan. Not while a drone may still fly on the last
/// channel (Receive::goes_on). Before the first time its channels open anyway
pub fn tile_scans(h: &Home, source: Source) -> bool {
    let runs = h.receives().is_some() || h.receiver.quiet;
    !runs && !h.receiver.goes_on && h.fleet.used[source as usize] && is_scan(&h.fleet, &|engine| h.parts.installed(engine), source)
}

/// What a press on the tile of one that has been used does
pub fn press(h: &Home, source: Source) -> Wish {
    let last = Craft { source, channel: h.fleet.receivers[source as usize].clone(), ..Craft::default() };
    if tile_scans(h, source) {
        Wish::ScanFirst(last)
    } else {
        Wish::Start(last)
    }
}

#[cfg(test)]
mod tests {
    use home_ui::Key;

    use super::*;
    use crate::fleet::parse;
    use crate::parts::tests::{part, parts};
    use crate::receiver_pages::{one, press_one};

    /// With these parts, and Analog was on E2
    fn home(ids: &[&str], text: &str) -> Home<'static> {
        let list = ids.iter().map(|id| part(id, vec![])).collect();
        Home { parts: parts(list), fleet: parse(&format!("receiver=analog|E2|used\n{text}")), ..Home::default() }
    }

    fn row_of(h: &Home, at: usize, source: Source) -> Option<(i32, String)> {
        let page = one(h, &h.parts.list[at], source);
        page.rows.iter().find(|r| r.label.as_deref() == Some("Start on")).map(|r| (r.id, r.value.to_string()))
    }

    #[test]
    fn what_is_saved() {
        let analog = |text: &str| parse(text).scans[Source::Analog as usize];
        assert!(analog("start.analog=scan\n") && !analog("") && !Fleet::default().text().contains("start."));
        for broken in ["start.analog=\n", "start.analog=Scan\n", "start.analog=1\n", "start.analog=scan\nstart.analog=scam\n", "start.=scan\n", "start=scan\n"]
        {
            assert!(!analog(broken), "{broken}");
        }
        for not in ["fpvos", "none", "x"] {
            assert_eq!(parse(&format!("start.{not}=scan\n")).scans, [false; 4], "{not}");
        }
        let fleet = turned(&Fleet::default(), Source::Analog);
        assert!(fleet.text().contains("start.analog=scan\n"));
        assert_eq!((parse(&fleet.text()), turned(&fleet, Source::Analog)), (fleet, Fleet::default()));
    }

    #[test]
    fn a_row_for_those_that_scan() {
        let h = home(&["analog", "fpvos"], "");
        let (id, value) = row_of(&h, 0, Source::Analog).expect("no row");
        assert_eq!((value.as_str(), row_of(&h, 1, Source::Fpvos)), ("Last channel", None));
        for key in [Key::Left, Key::Right, Key::Ok] {
            let wishes = press_one(&h, 0, Source::Analog, id, key);
            assert!(matches!(&wishes[..], [Wish::Keep(f)] if **f == turned(&h.fleet, Source::Analog)), "{key:?}: {wishes:?}");
        }
        assert_eq!(row_of(&home(&["analog"], "start.analog=scan\n"), 0, Source::Analog).unwrap().1, "Scan");
    }

    #[test]
    fn what_a_press_on_the_tile_does() {
        let e2 = || Craft { source: Source::Analog, channel: "E2".into(), ..Craft::default() };
        assert_eq!(press(&home(&["analog"], ""), Source::Analog), Wish::Start(e2()));
        let mut h = home(&["analog", "fpvos"], "start.analog=scan\n");
        assert_eq!(press(&h, Source::Analog), Wish::ScanFirst(e2()));
        assert!(matches!(press(&h, Source::Fpvos), Wish::Start(_)));
        h.receiver.running = Some(Craft { source: Source::Fpvos, ..Craft::default() });
        assert_eq!(press(&h, Source::Analog), Wish::Start(e2()), "the picture of another one");
        h.receiver.running = Some(Craft::default());
        assert_eq!(press(&h, Source::Analog), Wish::ScanFirst(e2()), "DJI's own link");
        assert!(crate::web::needs_screen(&[Wish::ScanFirst(e2())]), "as a start");
        h.receiver.quiet = true;
        assert_eq!(press(&h, Source::Analog), Wish::Start(e2()), "one comes back");
        h.receiver = crate::home::Receiver { goes_on: true, ..Default::default() };
        assert_eq!((press(&h, Source::Analog), tile_scans(&h, Source::Analog)), (Wish::Start(e2()), false), "a drone may still fly there");
        h.receiver.goes_on = false;
        assert_eq!(press(&h, Source::Analog), Wish::ScanFirst(e2()));
    }
}
