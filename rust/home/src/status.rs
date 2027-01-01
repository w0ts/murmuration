//! Status: what runs now, and what went wrong. How the goggles are is on the board above it.

use crate::channels::Source;
use crate::days::here;
use crate::field;
use crate::health::State;
use crate::home::{Home, Place, Wish};
use crate::kit::{ACCENT, BAD, DIM, GOOD, WARN};
use crate::logs::Level;
use crate::parts::{Part, Tone, CAMERA_VIEW, UPDATE_BLOCKER};
use crate::plugins::Missing;
use crate::readings;
use crate::rows::{Page, Row};
use crate::services::Phase;
use crate::system;
use home_ui::Key;

const PROBLEM: i32 = 1;
const RECEIVER: i32 = 10;
/// What is always included, one number for each
const INCLUDED: i32 = 11;
const SERVICE: i32 = 20;
const PART: i32 = 40;
const PEER: i32 = 100;

fn tone_color(tone: Tone) -> u32 {
    match tone {
        Tone::Grey => DIM,
        Tone::Green => GOOD,
        Tone::Amber => WARN,
        Tone::Red => BAD,
        Tone::Blue => ACCENT,
    }
}

/// How all of it is, in one colour
pub fn color(h: &Home) -> u32 {
    // of the receivers only what the page tells of
    let told = |p: &&Part| p.live && (!is_receiver(&p.id) || said_by(h).is_some_and(|r| r.id == p.id));
    let parts = h.parts.list.iter().filter(told).map(|p| match p.status.tone {
        Tone::Red => readings::Tone::Bad,
        Tone::Amber => readings::Tone::Warning,
        _ => readings::Tone::Fine,
    });
    let failed = h.plugins.missing().iter().any(|m| !m.comes)
        || h.services.list.iter().any(|s| s.phase == Phase::Failed)
        || h.health.state == State::Bad
        || h.health.crash.is_some();
    let worst = if failed { Some(readings::Tone::Bad) } else { h.readings.iter().map(|r| r.tone()).chain(parts).max() };
    match worst {
        Some(readings::Tone::Bad) => BAD,
        Some(readings::Tone::Warning) => WARN,
        _ => GOOD,
    }
}

/// The receiver's own word behind the row "Receiver": of the one that runs; else of one that failed, which may have left the radio as it is
fn said_by<'a>(h: &'a Home) -> Option<&'a Part> {
    let mut live = h.parts.list.iter().filter(|p| p.live && p.has_status && is_receiver(&p.id));
    match h.receives() {
        Some(c) => live.find(|p| Some(&*p.id) == h.engine(c.source)),
        None => live.find(|p| p.status.tone == Tone::Red),
    }
}

/// What it adds to the channel and to "No video"
fn detail<'a>(p: &'a Part, said: &str, channel: &str) -> &'a str {
    let text = &*p.status.detail;
    if text.eq_ignore_ascii_case(said) || text.split_whitespace().next() == Some(channel) {
        ""
    } else {
        text
    }
}

/// Which receiver it is about, by its name and part: the one that scans, runs or ends, else the one that failed
fn receiver(h: &Home) -> Option<Row<'static>> {
    let r = &h.receiver;
    // a scan is Analog's in any case
    let row = |source: Source| Row::new(RECEIVER, source.about().name);
    let of = |c: &crate::fleet::Craft| Row::new(RECEIVER, c.receiver());
    if r.scanning {
        return Some(row(r.running.as_ref().map_or(h.scan.receiver, |c| c.source)).value("Scanning").color(GOOD));
    }
    if let Some(c) = r.running.as_ref().filter(|c| r.stopping && c.source != Source::Dji) {
        return Some(of(c).value(format!("{}, Stopping", c.channel)).color(WARN));
    }
    let failed = said_by(h).filter(|p| p.status.tone == Tone::Red);
    let why = |p: &Part| [&*p.status.value, &*p.status.detail].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(". ");
    let Some(c) = h.receives() else {
        return failed.map(|p| Row::new(RECEIVER, p.name.clone()).state(why(p)).value("Failed").color(BAD));
    };
    if let Some(p) = failed {
        return Some(of(c).state(why(p)).value("Failed").color(BAD));
    }
    let (value, color) = match r.picture {
        None => ("Running", GOOD),
        Some(true) => ("Video", GOOD),
        Some(false) => ("No video", WARN),
    };
    let more = said_by(h).map_or("", |p| detail(p, value, &c.channel));
    let megahertz = format!("{} MHz", c.source.mhz(&c.channel).unwrap_or(0));
    let state = if more.is_empty() { megahertz } else { format!("{megahertz}, {more}") };
    Some(Row { bars: r.signal, ..of(c).state(state).value(format!("{}, {value}", c.channel)).color(color) })
}

/// Its part, for its page in Settings
fn receivers_part(h: &Home) -> Option<usize> {
    let r = &h.receiver;
    let source = r.running.as_ref().map(|c| c.source).filter(|s| *s != Source::Dji).or(r.scanning.then_some(h.scan.receiver));
    match source {
        Some(source) => h.parts.place(h.engine(source)?),
        None => h.parts.place(&said_by(h)?.id),
    }
}

/// One that is off and well is no news: it has a row only where one was when the page opened
fn services<'a>(h: &'a Home) -> impl Iterator<Item = Row<'a>> {
    let gone = h.services.is_gone().then(|| Row::new(SERVICE - 1, "Services").value("Not available").color(BAD));
    let all = (SERVICE..).zip(&h.services.list).filter(|(id, s)| !s.is_off() || was_there(h, *id));
    let rows = all.map(|(id, s)| Row::new(id, &s.name).state(s.about()).value(s.word()).color(s.color()));
    gone.into_iter().chain(rows)
}

/// The newest first; not all, so that what runs is seen too: Logs has them
fn problems<'a>(h: &'a Home) -> Vec<Row<'a>> {
    let crash = h.health.crash.as_ref();
    let most = if crash.is_some() { 1 } else { 2 };
    let crashed = crash.map(|c| Row::new(PROBLEM, format!("Crash, {}", c.at)).state(&c.why).color(BAD));
    let errors = (PROBLEM + 1..).zip(&h.errors).take(most).map(|(id, e)| {
        let label = if e.time.is_empty() { "Error".into() } else { format!("Error, {}", here(&e.day, &e.time)[1]) };
        let state = if e.who.is_empty() { e.text.clone() } else { format!("{}: {}", e.who, e.text) };
        Row::new(id, label).state(state).color(BAD)
    });
    crashed.into_iter().chain(errors).collect()
}

/// Core, Home, the network: a part of Murmuration itself that does not run
fn included(h: &Home) -> Vec<Row<'static>> {
    let of = |m: Missing| {
        let row = Row::new(INCLUDED + m.nth as i32, m.name).value(m.word).color(if m.comes { WARN } else { BAD });
        if h.plugins.can_come(m.nth).is_some() {
            row.state("OK: switch on")
        } else {
            row
        }
    };
    h.plugins.missing().into_iter().map(of).collect()
}

fn is_receiver(id: &str) -> bool {
    Source::from_id(id).is_some_and(|s| s != Source::Dji)
}

fn running(id: i32, p: &Part) -> Row<'_> {
    let s = &p.status;
    let (value, state) = if s.value.is_empty() { (&s.detail, "") } else { (&s.value, &*s.detail) };
    let row = Row::new(id, &p.name).value(value).color(tone_color(s.tone));
    let row = match (&*s.tag, state) {
        ("", _) => row.state(state),
        (tag, "") => row.state(tag),
        (tag, _) => row.state(format!("{tag}, {state}")),
    };
    Row { bars: (s.level != 0).then_some(s.level), ..row }
}

/// A service has its own row, and so has the receiver that runs: the first one. What is off says nothing here
fn parts<'a>(h: &'a Home) -> impl Iterator<Item = Row<'a>> {
    let there = |p: &Part| p.has_status && p.id != CAMERA_VIEW && p.live && !h.services.has(&p.id) && !is_receiver(&p.id);
    // the Update Blocker says "Updates allowed" when it is off
    let is_off = |p: &Part| p.status.tone == Tone::Grey && (p.status.value == "Off" || p.id == UPDATE_BLOCKER);
    (PART..).zip(&h.parts.list).filter(move |(id, p)| there(p) && (!is_off(p) || was_there(h, *id))).map(|(id, p)| running(id, p))
}

/// One row for each address, however many parts name it
fn peers<'a>(h: &'a Home) -> Vec<Row<'a>> {
    let mut rows: Vec<Row<'a>> = Vec::new();
    for peer in h.parts.list.iter().filter(|p| p.live).flat_map(|p| &p.status.peers) {
        let or = |word: &'static str| if peer.name.is_empty() { word } else { &peer.name };
        let known = rows.iter_mut().find(|r| r.state == peer.address);
        match (known, peer.views) {
            (Some(row), true) => *row = Row::new(row.id, "Viewer").state(&peer.address).value(or("Viewing")).color(GOOD),
            (Some(_), false) => {}
            (None, views) => {
                let id = PEER + rows.len() as i32;
                let (label, value, color) = if views { ("Viewer", or("Viewing"), GOOD) } else { ("Device", or("Connected"), ACCENT) };
                rows.push(Row::new(id, label).state(&peer.address).value(value).color(color));
            }
        }
    }
    rows
}

fn was_there(h: &Home, id: i32) -> bool {
    h.on_status.iter().any(|(was, _)| *was == id)
}

/// While the page is open no row moves: those that it had when it opened stay in their places, and what comes later stands below them
pub fn page<'a>(h: &'a Home) -> Page<'a> {
    let mut page = Page::new("Status", "");
    let mut now: Vec<_> =
        receiver(h).into_iter().chain(included(h)).chain(services(h)).chain(problems(h)).chain(parts(h)).chain(peers(h)).chain(system::rows(h)).collect();
    page.rows = h
        .on_status
        .iter()
        .map(|(id, label)| match now.iter().position(|r| r.id == *id) {
            Some(i) => now.remove(i),
            None => Row::new(*id, &**label).value(if *id == RECEIVER { "Off" } else { "–" }).color(DIM),
        })
        .collect();
    page.rows.extend(now);
    page
}

/// The rows that it has now, for as long as it stays open: `Home::on_status`
pub fn shown(h: &Home) -> Vec<(i32, String)> {
    page(h).rows.into_iter().map(|r| (r.id, r.label.unwrap_or_default().into_owned())).collect()
}

pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    let nth = |from: i32| usize::try_from(id - from).unwrap_or(usize::MAX);
    match id {
        _ if key == Key::Left => vec![],
        PROBLEM..RECEIVER => vec![Wish::OpenLog { part: String::new(), level: Level::Error }],
        // its page, as with every other row. Without one, the picture of the one that runs
        RECEIVER => {
            let picture = || h.receives().map(|_| Wish::Go(Place::Live, 0));
            receivers_part(h).map(Wish::OpenPart).or_else(picture).into_iter().collect()
        }
        _ if (INCLUDED..SERVICE - 1).contains(&id) => match h.plugins.can_come(nth(INCLUDED)) {
            Some(name) => vec![Wish::Plugin(name.into(), true)],
            None => vec![Wish::OpenLog { part: String::new(), level: Level::Error }],
        },
        SERVICE..PART if nth(SERVICE) < h.services.list.len() => vec![Wish::Enter(Place::Service, nth(SERVICE))],
        PART..PEER if nth(PART) < h.parts.list.len() => vec![Wish::OpenPart(nth(PART))],
        _ => vec![],
    }
}

/// A crash, or a line of a log
pub(crate) fn is_problem(id: i32) -> bool {
    (PROBLEM..RECEIVER).contains(&id)
}

/// A setting of Home's own, by its key: which part Home is, and the setting
pub fn own<'a>(h: &'a Home, key: &str) -> Option<(usize, &'a field::Field)> {
    let place = h.parts.place(crate::parts::HOME)?;
    Some((place, h.parts.list[place].field(key)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::Craft;
    use crate::logs::Line;
    use crate::parts::tests::{part, parts};
    use crate::parts::Status;

    /// As the goggles have them: Analog, fpvOS and HDZero are loaded, and each says something as long as DJI's UI runs
    fn home(analog: Status) -> Home<'static> {
        let own = |id: &str, name: &str, status| Part { name: name.into(), has_status: true, live: true, status, ..part(id, vec![]) };
        let off = |detail: &str| Status { value: "Off".into(), detail: detail.into(), ..Status::default() };
        let hdzero = Part { live: false, ..own("open_ofdm", "HDZero", Status::default()) };
        let other = own("made_up", "Made up", Status { value: "Works".into(), ..Status::default() });
        Home { parts: parts(vec![own("analog", "Analog", analog), own("fpvos", "fpvOS", off("")), hdzero, other]), ..Home::default() }
    }

    fn status(tone: Tone, value: &str, detail: &str) -> Status {
        Status { tone, value: value.into(), detail: detail.into(), ..Status::default() }
    }

    fn runs(h: Home<'static>, picture: Option<bool>) -> Home<'static> {
        let mut h = h;
        h.receiver.running = Some(Craft { source: Source::Analog, channel: "R5".into(), ..Craft::default() });
        h.receiver.picture = picture;
        h
    }

    /// The label, state, value and colour of the receiver's row. No other one is a receiver's
    fn receivers_row(h: &Home) -> Option<(String, String, String, u32)> {
        let page = page(h);
        let is_ones = |r: &&Row| ["Analog", "fpvOS", "HDZero", "Receiver", "DJI"].contains(&r.label.as_deref().unwrap_or_default());
        assert!(page.rows.iter().filter(is_ones).all(|r| r.id == RECEIVER) && page.rows.iter().filter(is_ones).count() < 2);
        assert!(page.rows.iter().any(|r| r.label.as_deref() == Some("Made up")), "what is no receiver stays");
        let row = page.rows.iter().find(|r| r.id == RECEIVER)?;
        assert!(crate::web::show(h, crate::web::May::Change, Place::Status, 0, "").contains(&format!("\"label\":\"{}\"", row.label.as_deref()?)));
        Some((row.label.as_deref()?.into(), row.state.to_string(), row.value.to_string(), row.color?))
    }

    fn says(label: &str, state: &str, value: &str, color: u32) -> Option<(String, String, String, u32)> {
        Some((label.into(), state.into(), value.into(), color))
    }

    /// No row "Receiver   DJI": it says nothing
    #[test]
    fn a_receiver_that_is_off_has_no_row() {
        let h = home(status(Tone::Grey, "Off", "E2  ·  5685 MHz"));
        assert_eq!((receivers_row(&h), color(&h)), (None, GOOD));
    }

    #[test]
    fn the_one_that_runs() {
        let h = runs(home(status(Tone::Green, "R5  ·  5806 MHz", "PAL  ·  31 dB")), Some(true));
        assert_eq!(receivers_row(&h), says("Analog", "5806 MHz, PAL  ·  31 dB", "R5, Video", GOOD));
        assert_eq!(press(&h, RECEIVER, Key::Ok), [Wish::OpenPart(0)], "its page, and not its picture: Back leads there");
        let bare = runs(Home::default(), Some(true));
        assert_eq!(press(&bare, RECEIVER, Key::Ok), [Wish::Go(Place::Live, 0)], "one without a page");
        let h = runs(home(status(Tone::Amber, "R5  ·  5806 MHz", "No video")), Some(false));
        assert_eq!((receivers_row(&h), color(&h)), (says("Analog", "5806 MHz", "R5, No video", WARN), WARN));
        let h = runs(home(status(Tone::Blue, "Radio parked", "R5  ·  5806 MHz")), None);
        assert_eq!(receivers_row(&h), says("Analog", "5806 MHz", "R5, Running", GOOD));
        let mut h = h;
        h.receiver.stopping = true;
        assert_eq!(receivers_row(&h), says("Analog", "", "R5, Stopping", WARN));
        (h.receiver, h.scan.receiver) = (crate::home::Receiver { scanning: true, ..Default::default() }, Source::Fpvos);
        assert_eq!((receivers_row(&h), press(&h, RECEIVER, Key::Ok)), (says("fpvOS", "", "Scanning", GOOD), vec![Wish::OpenPart(1)]));
    }

    /// The dot beside Status is red then: the page has to say why
    #[test]
    fn what_failed_is_said_there() {
        let red = || status(Tone::Red, "Radio not restored", "Restart the goggles");
        let failed = || says("Analog", "Radio not restored. Restart the goggles", "Failed", BAD);
        let h = home(red());
        assert_eq!((receivers_row(&h), color(&h), press(&h, RECEIVER, Key::Ok)), (failed(), BAD, vec![Wish::OpenPart(0)]));
        let h = runs(home(red()), None);
        assert_eq!((receivers_row(&h), color(&h)), (failed(), BAD));
        // another one's word from before is no news while this one runs
        let mut h = runs(home(status(Tone::Green, "", "")), Some(true));
        h.parts.list[1].status = red();
        assert_eq!((receivers_row(&h), color(&h)), (says("Analog", "5806 MHz", "R5, Video", GOOD), GOOD));
    }

    fn labels(h: &Home) -> Vec<String> {
        page(h).rows.iter().map(|r| r.label.clone().unwrap_or_default().into_owned()).collect()
    }

    fn with_services(phases: &[(&str, Phase)]) -> Home<'static> {
        let service =
            |(name, phase): &(&str, Phase)| crate::services::Service { id: name.to_lowercase(), name: (*name).into(), phase: *phase, ..Default::default() };
        let services = crate::services::Services { list: phases.iter().map(service).collect(), seen: true, there: true, login: None };
        Home { services, ..Home::default() }
    }

    #[test]
    fn what_is_off_and_well_says_nothing() {
        let mut h =
            with_services(&[("Wi-Fi", Phase::On), ("Backpack", Phase::Off), ("Share", Phase::Waiting), ("Web", Phase::Failed), ("Cast", Phase::Starting)]);
        assert_eq!(labels(&h), ["Wi-Fi", "Share", "Web", "Cast"]);
        h.health.boot = "ok".into();
        assert_eq!(labels(&h).len(), 4);
        h.health.boot = "failed: no space".into();
        assert_eq!(labels(&h).last().unwrap(), "Last boot");
        assert!(labels(&with_services(&[("Backpack", Phase::Off)])).is_empty());
        let mut h = home(status(Tone::Grey, "Off", ""));
        h.parts.list[3].status = Status { value: "Off".into(), ..Status::default() };
        assert!(labels(&h).is_empty());
    }

    /// It has a word of its own for off
    #[test]
    fn an_update_blocker_that_is_off_has_no_row() {
        let of = |tone, value: &str| Home {
            parts: parts(vec![Part {
                name: "Update Blocker".into(),
                has_status: true,
                live: true,
                status: status(tone, value, ""),
                ..part(UPDATE_BLOCKER, vec![])
            }]),
            ..Home::default()
        };
        assert!(labels(&of(Tone::Grey, "Updates allowed")).is_empty());
        for (tone, value) in [(Tone::Green, "Updates blocked"), (Tone::Blue, "Waiting"), (Tone::Amber, "Not blocked"), (Tone::Red, "Switch failed")] {
            assert_eq!(labels(&of(tone, value)), ["Update Blocker"], "{value}");
        }
    }

    /// Status shows only what is on, running or failed. How the goggles are is on the tiles
    #[test]
    fn a_reading_has_a_row_only_when_it_is_bad() {
        use crate::readings::{Reading, What};
        let with = |percent: i32| {
            let mut readings = vec![Reading { value: "1".into(), detail: "2".into(), ..Reading::default() }; What::Uptime as usize + 1];
            readings[What::Battery as usize].detail = "25 °C".into();
            readings[What::Vendor as usize] = Reading { percent: Some(percent), fills: true, ..readings[0].clone() };
            Home { readings, ..Home::default() }
        };
        assert!(labels(&with(79)).is_empty(), "{:?}", labels(&with(79)));
        assert_eq!((labels(&with(80)), labels(&with(95))), (vec!["System storage".to_string()], vec!["System storage".to_string()]));
        assert!(crate::board::texts(&with(1))[0].ends_with(" 25 °C"));
    }

    #[test]
    fn one_that_waits_for_the_wifi_is_not_left_out() {
        let mut h = with_services(&[("Files", Phase::Off), ("Web", Phase::Off)]);
        h.services.list[0].text = "Wi-Fi off".into();
        assert_eq!(labels(&h), ["Files"]);
        assert_eq!((page(&h).rows[0].value.as_ref(), page(&h).rows[0].color), ("Wi-Fi off", Some(crate::kit::WARN)));
        let dot = |at| crate::sections::dot(&h, Place::Service, at);
        assert_eq!((dot(0), dot(1)), (Some(crate::kit::WARN), None));
    }

    /// While it is open nothing moves: what ends stays and says so, what begins comes below
    #[test]
    fn no_row_moves_while_the_page_is_open() {
        let mut h = with_services(&[("Wi-Fi", Phase::On), ("Backpack", Phase::Off), ("Web", Phase::On)]);
        h.on_status = shown(&h);
        assert_eq!(labels(&h), ["Wi-Fi", "Web"]);
        (h.services.list[0].phase, h.services.list[1].phase) = (Phase::Off, Phase::On);
        h.errors = vec![Line { text: "x".into(), ..Line::default() }];
        assert_eq!(labels(&h), ["Wi-Fi", "Web", "Backpack", "Error"]);
        assert_eq!(page(&h).rows[0].value, "Off");
        h.on_status = shown(&h);
        // the core goes with all of them: the rows stay
        h.services.list.clear();
        assert_eq!(labels(&h), ["Wi-Fi", "Web", "Backpack", "Error"]);
        assert_eq!((page(&h).rows[1].value.as_ref(), press(&h, SERVICE + 2, Key::Ok)), ("–", vec![]));
        // opened again
        h.on_status.clear();
        assert_eq!(labels(&h), ["Error"]);
    }
}
