//! Status: what runs now, and what went wrong. How the goggles are is on the board above it.

use crate::channels::{part_of, Source};
use crate::days::here;
use crate::field;
use crate::health::State;
use crate::home::{Home, Place, Wish};
use crate::kit::{ACCENT, BAD, DIM, GOOD, WARN};
use crate::logs::Level;
use crate::parts::{Part, Tone, CAMERA_VIEW};
use crate::readings;
use crate::rows::{Page, Row};
use crate::services::Phase;
use crate::system;
use home_ui::Key;

const PROBLEM: i32 = 1;
const RECEIVER: i32 = 10;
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
    let failed = h.services.list.iter().any(|s| s.phase == Phase::Failed) || h.health.state == State::Bad || h.health.crash.is_some();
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
        Some(c) => live.find(|p| Some(&*p.id) == h.engine(c.source).map(part_of)),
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

fn receiver(h: &Home) -> Row<'static> {
    let row = Row::new(RECEIVER, "Receiver");
    let r = &h.receiver;
    if r.scanning {
        return row.value("Scanning");
    }
    if let Some(c) = r.running.as_ref().filter(|_| r.stopping) {
        return row.state(c.said().to_owned()).value("Stopping").color(WARN);
    }
    let failed = said_by(h).filter(|p| p.status.tone == Tone::Red);
    let why = |p: &Part| [&*p.status.value, &*p.status.detail].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(". ");
    let Some(c) = h.receives() else {
        return match failed {
            Some(p) => row.state(format!("{}: {}", p.name, why(p))).value("Failed").color(BAD),
            None => row.value("DJI").color(DIM),
        };
    };
    let (value, color) = match r.picture {
        None => ("Running", GOOD),
        Some(true) => ("Video", GOOD),
        Some(false) => ("No video", WARN),
    };
    let mut state = format!("{}, {}, {} MHz", c.source.about().name, c.channel, c.source.mhz(&c.channel).unwrap_or(0));
    if let Some(p) = failed {
        return row.state(format!("{state}. {}", why(p))).value("Failed").color(BAD);
    }
    match said_by(h).map_or("", |p| detail(p, value, &c.channel)) {
        "" => {}
        more => state = format!("{state}, {more}"),
    }
    Row { bars: r.signal, ..row.state(state).value(value).color(color) }
}

fn services<'a>(h: &'a Home) -> impl Iterator<Item = Row<'a>> {
    let gone = h.services.is_gone().then(|| Row::new(SERVICE - 1, "Services").value("Not available").color(BAD));
    let all = (SERVICE..).zip(&h.services.list).map(|(id, s)| Row::new(id, &s.name).state(s.about()).value(s.word()).color(s.color()));
    gone.into_iter().chain(all)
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
    let rows: Vec<_> = crashed.into_iter().chain(errors).collect();
    if rows.is_empty() {
        return vec![Row::new(PROBLEM, "Errors").value("None").color(GOOD)];
    }
    rows
}

fn is_receiver(id: &str) -> bool {
    id == "twotoz_analog" || Source::from_id(id).is_some_and(|s| s != Source::Dji)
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

/// A service has its own row, and so has the receiver that runs: the first one
fn parts<'a>(h: &'a Home, live: bool) -> impl Iterator<Item = Row<'a>> {
    let there = move |p: &Part| p.has_status && p.id != CAMERA_VIEW && p.live == live && !h.services.has(&p.id) && !is_receiver(&p.id);
    (PART..).zip(&h.parts.list).filter(move |(_, p)| there(p)).map(move |(id, p)| {
        if live {
            return running(id, p);
        }
        Row::new(id, &p.name).value(if p.idle.is_empty() { "Off" } else { &p.idle }).color(DIM)
    })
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

pub fn page<'a>(h: &'a Home) -> Page<'a> {
    let mut page = Page::new("Status", "");
    page.rows.push(receiver(h));
    page.rows.extend(services(h));
    page.rows.extend(problems(h));
    page.rows.extend(parts(h, true));
    page.rows.extend(peers(h));
    page.rows.extend(system::rows(h));
    page
}

pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    let nth = |from: i32| usize::try_from(id - from).unwrap_or(usize::MAX);
    match id {
        _ if key == Key::Left => vec![],
        PROBLEM..RECEIVER => vec![Wish::OpenLog { part: String::new(), level: Level::Error }],
        RECEIVER if h.receives().is_some() => vec![Wish::Go(Place::Live, 0)],
        SERVICE..PART if nth(SERVICE) < h.services.list.len() => vec![Wish::Enter(Place::Service, nth(SERVICE))],
        PART..PEER => vec![Wish::OpenPart(nth(PART))],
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

    /// The first row; and no other one is a receiver's, on the goggles and on the web page
    fn first(h: &Home) -> (String, String, u32) {
        let page = page(h);
        for name in ["Analog", "fpvOS", "HDZero"] {
            assert!(page.rows.iter().all(|r| r.label.as_deref() != Some(name)), "{name}");
            assert!(!crate::web::show(h, Place::Status, 0, "").contains(&format!("\"label\":\"{name}\"")), "{name}");
        }
        assert!(page.rows.iter().any(|r| r.label.as_deref() == Some("Made up")), "what is no receiver stays");
        let row = &page.rows[0];
        (row.state.to_string(), row.value.to_string(), row.color.unwrap_or(0))
    }

    #[test]
    fn a_receiver_that_is_off_has_no_row() {
        let h = home(status(Tone::Grey, "Off", "E2  ·  5685 MHz"));
        assert_eq!((first(&h), color(&h)), ((String::new(), "DJI".into(), DIM), GOOD));
    }

    #[test]
    fn the_one_that_runs_is_the_first_row() {
        let h = runs(home(status(Tone::Green, "R5  ·  5806 MHz", "PAL  ·  31 dB")), Some(true));
        assert_eq!(first(&h), ("Analog, R5, 5806 MHz, PAL  ·  31 dB".into(), "Video".into(), GOOD));
        let h = runs(home(status(Tone::Amber, "R5  ·  5806 MHz", "No video")), Some(false));
        assert_eq!((first(&h), color(&h)), (("Analog, R5, 5806 MHz".into(), "No video".into(), WARN), WARN));
        let h = runs(home(status(Tone::Blue, "Radio parked", "R5  ·  5806 MHz")), None);
        assert_eq!(first(&h), ("Analog, R5, 5806 MHz".into(), "Running".into(), GOOD));
    }

    /// The dot beside Status is red then: the page has to say why
    #[test]
    fn what_failed_is_said_there() {
        let red = || status(Tone::Red, "Radio not restored", "Restart the goggles");
        let h = home(red());
        assert_eq!((first(&h), color(&h)), (("Analog: Radio not restored. Restart the goggles".into(), "Failed".into(), BAD), BAD));
        let h = runs(home(red()), None);
        assert_eq!((first(&h).0, color(&h)), ("Analog, R5, 5806 MHz. Radio not restored. Restart the goggles".into(), BAD));
        // another one's word from before is no news while this one runs
        let mut h = runs(home(status(Tone::Green, "", "")), Some(true));
        h.parts.list[1].status = red();
        assert_eq!((first(&h), color(&h)), (("Analog, R5, 5806 MHz".into(), "Video".into(), GOOD), GOOD));
    }
}
