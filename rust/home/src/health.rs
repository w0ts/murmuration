//! Is what the goggles started all there, and what went wrong last. From the files that tinkerglass's supervisor and loader
//! write, as `tgd status` reads them.

use std::io::Read;

use home_ui::contract::{FILE_HEALTH, FILE_HUB_LOCK, FILE_LAST_BOOT, FILE_LAST_CRASH, FILE_LINK_LOCK, FILE_SESSION, PATH_RUN, PATH_STATE};
use home_ui::tg;

use crate::scan::{after, cut, number, run};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Unknown,
    Starting,
    Good,
    Bad,
}

/// Why DJI's screen ended last, for people
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Crash {
    pub why: String,
    /// 13:43:40, in the goggles' time zone
    pub at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Health {
    pub state: State,
    pub loaded: i32,
    pub expected: i32,
    /// -1: it does not say
    pub frames: i64,
    /// Installed in RAM: gone after a restart
    pub in_memory: bool,
    /// The two core programs run; `None`: cannot tell
    pub hub: Option<bool>,
    pub link: Option<bool>,
    /// How the last start at power-on went; empty when there was none
    pub boot: String,
    pub crash: Option<Crash>,
}

/// "2026-12-27T13:43:40.462Z killed by signal 11; suspect=core.display; sig=11 pc=..."
fn crash(line: &str) -> Option<Crash> {
    let (day, rest) = run(line, 10, |c| c.is_ascii_digit() || c == '-')?;
    let (at, rest) = run(rest.strip_prefix('T')?, 8, |c| c.is_ascii_digit() || c == ':')?;
    let (_, rest) = run(rest, usize::MAX, |c| c.is_ascii_digit() || c == '.')?;
    let said = rest.strip_prefix('Z')?.trim_ascii_start();
    let why = cut(said.split([';', '\n']).next()?, 159);
    let [_, at] = crate::days::here(day, at);
    let who = said.split_once("suspect=").and_then(|(_, s)| run(s, 63, |c| !"; \n".contains(c))).map(|(who, _)| who);
    let by = who.filter(|w| *w != "unknown").map_or(String::new(), |w| format!(", probably by {w}"));
    Some(Crash { why: format!("DJI's screen: {why}{by}"), at })
}

/// "pid=%d loaded=%d expected=%d frames=%ld t=%d"
fn report(text: &str) -> Option<[i64; 5]> {
    let mut rest = text;
    let mut out = [0; 5];
    for (to, key) in out.iter_mut().zip(["pid=", "loaded=", "expected=", "frames=", "t="]) {
        (*to, rest) = number(rest.trim_ascii_start().strip_prefix(key)?)?;
    }
    Some(out)
}

/// The files' text, "" without one
pub fn parse(session: &str, health: &str, crashed: &str) -> Health {
    let healthy = after(session, "healthy=").unwrap_or(0) != 0;
    let ui = after(session, " ui=").unwrap_or(0);
    // what another run of DJI's screen reported does not count
    let told = report(health);
    let counts = told.filter(|[pid, ..]| ui == 0 || *pid == ui);
    let [_, loaded, expected, frames, _] = told.unwrap_or([0, 0, 0, -1, 0]);
    let state = match counts {
        _ if session.is_empty() => State::Unknown,
        Some([_, loaded, expected, ..]) if loaded < expected => State::Bad,
        Some([.., frames, _]) if frames > 0 => State::Good,
        _ if healthy => State::Good,
        _ => State::Starting,
    };
    Health { state, loaded: loaded as i32, expected: expected as i32, frames, crash: crash(crashed), ..Health::default() }
}

/// Its first line
fn line(folder: &str, name: &str, most: u64) -> String {
    let mut bytes = Vec::new();
    let file = tg::open(&tg::path(&format!("{folder}/{name}")));
    match file.and_then(|f| f.take(most).read_to_end(&mut bytes)) {
        Ok(_) => String::from_utf8_lossy(&bytes).split('\n').next().unwrap_or_default().into(),
        Err(_) => String::new(),
    }
}

pub fn load() -> Health {
    // one that is gone leaves its file behind
    let session = if tg::session_runs() { line(PATH_RUN, FILE_SESSION, 255) } else { String::new() };
    let boot = line(PATH_STATE, FILE_LAST_BOOT, 95);
    Health {
        boot: boot.split_once(' ').map_or(&*boot, |(_, said)| said).into(),
        hub: Some(tg::is_held(&format!("{PATH_RUN}/{FILE_HUB_LOCK}"))),
        link: Some(tg::is_held(&format!("{PATH_RUN}/{FILE_LINK_LOCK}"))),
        in_memory: tg::is_in_memory(),
        ..parse(&session, &line(PATH_RUN, FILE_HEALTH, 255), &line(PATH_STATE, FILE_LAST_CRASH, 699))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION: &str = "pid=1 ui=812 healthy=0";

    #[test]
    fn how_it_is() {
        let state = |session, report| parse(session, report, "").state;
        assert_eq!(state("", "pid=812 loaded=5 expected=5 frames=9 t=1"), State::Unknown);
        assert_eq!(state(SESSION, "pid=812 loaded=4 expected=5 frames=9 t=1"), State::Bad);
        assert_eq!(state(SESSION, "pid=812 loaded=5 expected=5 frames=9 t=1"), State::Good);
        assert_eq!(state(SESSION, "pid=812 loaded=5 expected=5 frames=0 t=1"), State::Starting);
        assert_eq!(state(SESSION, "pid=99 loaded=1 expected=5 frames=9 t=1"), State::Starting);
        assert_eq!(state("pid=1 ui=812 healthy=1", ""), State::Good);
        assert_eq!(state("pid=1 ui=812 healthy=1", "pid=812 loaded=4 expected=5 frames=9 t=1"), State::Bad);
    }

    #[test]
    fn a_crash() {
        let c = parse("", "", "2026-12-27T13:43:40.462Z killed by signal 11; suspect=core.display; sig=11").crash.unwrap();
        assert_eq!((&*c.at, &*c.why), (&*crate::days::here("2026-12-27", "13:43:40")[1], "DJI's screen: killed by signal 11, probably by core.display"));
        let c = parse("", "", "2026-12-27T13:43:40.462Z it left; suspect=unknown").crash.unwrap();
        assert_eq!(c.why, "DJI's screen: it left");
        assert_eq!((parse("", "", "").crash, parse("", "", "nonsense").crash), (None, None));
    }
}
