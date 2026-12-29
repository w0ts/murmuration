//! What the user sees of it.

use std::time::Instant;

use tg_plugin::{Page, Row, Tone};

use crate::facts::{channel_of, Facts, Head};

pub const RESTART_NETWORK: &str = "restart_network";
pub const BEST: &str = "Best on Wi-Fi channel 1";

#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub tone: Tone,
    pub text: String,
    pub detail: String,
    pub page: Page,
}

fn row(id: &str, label: &str, value: &str, help: &str) -> Row {
    Row {
        id: id.into(),
        label: label.into(),
        value: value.into(),
        help: help.into(),
        state: String::new(),
    }
}

/// `answer`: what became of the radio's last wish.
pub fn shown(facts: &Facts, has_phrase: bool, answer: &str, now: Instant) -> Shown {
    let (tone, text, detail) = status(facts, has_phrase, answer, now);
    Shown {
        tone,
        text: text.into(),
        detail,
        page: Page {
            note: note(facts, has_phrase, now),
            rows: rows(facts, has_phrase, now),
        },
    }
}

fn status(f: &Facts, has_phrase: bool, answer: &str, now: Instant) -> (Tone, &'static str, String) {
    let best = || if f.is_apart() { BEST } else { "" }.to_string();
    let last = || match answer {
        "" => best(),
        said => said.into(),
    };
    match &*f.said.value {
        "" => (Tone::Quiet, "Starting", String::new()),
        "Wi-Fi in use" => {
            let detail = if f.said.is_behind_network() {
                "Network restart required"
            } else {
                "DJI Wi-Fi active"
            };
            (Tone::Warning, "Wi-Fi in use", detail.into())
        }
        "Wi-Fi failed" => (Tone::Bad, "Wi-Fi failed", "Goggles restart required".into()),
        "Not listening" => (Tone::Warning, "Not listening", f.said.detail.clone()),
        "Head tracking" => (Tone::Good, "Head tracking", last()),
        "No head tracking" => (
            Tone::Warning,
            "No head tracking",
            "No motion sensor data".into(),
        ),
        _ if f.radio.ever() || f.bay.is_now(now) => (Tone::Good, "Ready", last()),
        _ if !has_phrase => (Tone::Quiet, "No bind phrase", "Module bay only".into()),
        _ => (Tone::Quiet, "No radio yet", best()),
    }
}

fn note(f: &Facts, has_phrase: bool, now: Instant) -> String {
    let text = if !f.listens || f.radio.ever() || f.bay.is_now(now) {
        ""
    } else if !has_phrase {
        "Bind phrase required for head tracking, channel and recording"
    } else if f.others > 0 {
        "Bind phrase mismatch"
    } else {
        "Radio setting: Backpack > Telemetry > ESPNOW"
    };
    text.into()
}

fn rows(f: &Facts, has_phrase: bool, now: Instant) -> Vec<Row> {
    if f.said.is_behind_network() {
        return vec![row(
            RESTART_NETWORK,
            "Restart Network",
            "",
            "Wi-Fi off for a moment",
        )];
    }
    if !f.listens {
        return vec![];
    }
    let heard = |h: crate::facts::Heard| match (h.is_now(now), h.ever()) {
        (true, _) => "Receiving",
        (_, true) => "Received before",
        _ => "No signal",
    };
    let mut rows = vec![];
    if has_phrase {
        rows.push(row("", "Radio Backpack", heard(f.radio), ""));
        if let Some(on) = f.drone {
            let value = if on { "Linked" } else { "Not linked" };
            rows.push(row("", "Drone", value, ""));
        }
        let tracking = match f.head {
            Head::Off => "Off",
            Head::Waits => "Off on radio",
            Head::Sends => "Sending",
            Head::Silent => "No motion sensor data",
        };
        rows.push(row("", "Head tracking", tracking, ""));
        if f.head == Head::Sends {
            rows.push(row("recenter", "Recenter", "", "Current view as center"));
        }
    }
    rows.push(row("", "Radio module bay", heard(f.bay), ""));
    let wifi = match (f.wifi_mhz, channel_of(f.wifi_mhz)) {
        (0, _) => "Off".into(),
        (_, Some(channel)) => channel.to_string(),
        (mhz, None) => format!("{mhz} MHz"),
    };
    let state = if f.is_apart() { BEST } else { "" };
    rows.push(Row {
        state: state.into(),
        ..row("", "Wi-Fi channel", &wifi, "")
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(lines: &[&str]) -> Facts {
        let mut f = Facts::default();
        for line in lines {
            f.take(line, Instant::now());
        }
        f
    }

    fn says(lines: &[&str], has_phrase: bool) -> (String, String) {
        let s = shown(&facts(lines), has_phrase, "", Instant::now());
        (s.text, s.detail)
    }

    #[test]
    fn how_it_goes() {
        let is = |a: &str, b: &str| (a.to_string(), b.to_string());
        let waits = "status green|Waiting|No radio yet";
        assert_eq!(says(&[], true), is("Starting", ""));
        assert_eq!(says(&[waits], true), is("No radio yet", ""));
        assert_eq!(says(&[waits, "wifi 2437"], true), is("No radio yet", BEST));
        assert_eq!(
            says(&[waits], false),
            is("No bind phrase", "Module bay only")
        );
        assert_eq!(says(&[waits, "calls 2"], false), is("Ready", ""));
        assert_eq!(says(&[waits, "heard 2"], true), is("Ready", ""));
        let busy = "status amber|Wi-Fi in use|Restart Network once";
        assert_eq!(
            says(&[busy], true),
            is("Wi-Fi in use", "Network restart required")
        );
        let djis = "status amber|Wi-Fi in use|Goggles' Wi-Fi is on";
        assert_eq!(says(&[djis], true), is("Wi-Fi in use", "DJI Wi-Fi active"));
        let air = "status amber|Not listening|DJI drone armed";
        assert_eq!(says(&[air], true), is("Not listening", "DJI drone armed"));
    }

    #[test]
    fn the_page() {
        let f = facts(&[
            "status green|Head tracking|Sending",
            "listens 1",
            "heard 1",
            "head sends",
            "wifi 2437",
            "link on",
        ]);
        let s = shown(&f, true, "R1 is set", Instant::now());
        assert_eq!(
            (&*s.text, &*s.detail, &*s.page.note),
            ("Head tracking", "R1 is set", "")
        );
        let rows: Vec<_> = s
            .page
            .rows
            .iter()
            .map(|r| format!("{}: {}", r.label, r.value))
            .collect();
        assert_eq!(
            rows,
            [
                "Radio Backpack: Receiving",
                "Drone: Linked",
                "Head tracking: Sending",
                "Recenter: ",
                "Radio module bay: No signal",
                "Wi-Fi channel: 6"
            ]
        );
        assert_eq!(s.page.rows.last().unwrap().state, BEST);
        let silent = shown(&facts(&["listens 1", "others 4"]), true, "", Instant::now());
        assert_eq!(silent.page.note, "Bind phrase mismatch");
        assert!(shown(&facts(&["listens 0"]), true, "", Instant::now())
            .page
            .rows
            .is_empty());
    }
}
