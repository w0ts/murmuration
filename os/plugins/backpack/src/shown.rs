//! What the user sees of it.

use std::time::Instant;

use tg_plugin::{Page, Row, Tone};

use crate::facts::{channel_of, Facts, Head};

pub const RESTART_NETWORK: &str = "restart_network";
/// Without head tracking.
pub const MUTE: &str = "Receive only";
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
    let best = || {
        let text = match (f.is_apart(), has_phrase && f.mute) {
            (true, _) => BEST,
            (_, true) => MUTE,
            _ => "",
        };
        text.to_string()
    };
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
    } else {
        // Which of the two it is cannot be told: the Wi-Fi chip keeps only what is sent to our own address or to everybody
        "Check bind phrase and radio setting Backpack > Telemetry > ESPNOW"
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
        // deaf while it is on: nothing of the drone is known
        let is_deaf = has_phrase && !matches!(&*f.said.tone, "" | "green");
        let deaf = || row("", "Radio Backpack", "Not listening", "");
        return is_deaf.then(deaf).into_iter().collect();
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
        if let Some(arm) = f.arm.filter(|a| a.is_now(now)) {
            let value = if arm.armed { "Armed" } else { "Disarmed" };
            rows.push(row("", "Arm state", value, ""));
        }
        let tracking = match f.head {
            _ if f.mute => "Not available",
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
        assert_eq!(says(&[waits, "sends 0"], true), is("No radio yet", MUTE));
        assert_eq!(says(&[waits, "sends 0"], false).1, "Module bay only");
        assert_eq!(says(&[waits, "sends 1"], true), is("No radio yet", ""));
        let fault = "status amber|Not listening|Wi-Fi fault";
        assert_eq!(says(&[fault], true), is("Not listening", "Wi-Fi fault"));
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
    fn deaf_is_said() {
        for why in ["Wi-Fi connecting", "Wi-Fi fault", "Wi-Fi fault, long pause"] {
            // the radio was heard before
            let status = format!("status amber|Not listening|{why}");
            let f = facts(&["heard 3", "link on", "listens 0", &status]);
            let s = shown(&f, true, "R1 is set", Instant::now());
            assert_eq!(
                (s.tone, &*s.text, &*s.detail),
                (Tone::Warning, "Not listening", why)
            );
            let rows: Vec<_> = s.page.rows.iter().map(|r| (&*r.label, &*r.value)).collect();
            assert_eq!(rows, [("Radio Backpack", "Not listening")]);
            assert!(!f.said.is_behind_network(), "no restart of Network for it");
        }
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
            &format!("arm 0 7 {}", crate::home::ms()),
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
                "Arm state: Disarmed",
                "Head tracking: Sending",
                "Recenter: ",
                "Radio module bay: No signal",
                "Wi-Fi channel: 6"
            ]
        );
        assert_eq!(s.page.rows.last().unwrap().state, BEST);
        let mute = shown(
            &facts(&["listens 1", "head waits", "sends 0"]),
            true,
            "",
            Instant::now(),
        );
        assert_eq!(mute.page.rows[1].value, "Not available");
        // a module bay's calls and other boards' words to everybody are no sign of another phrase
        for heard in ["others 0", "others 4"] {
            let f = facts(&["listens 1", "heard 0", heard]);
            let silent = shown(&f, true, "", Instant::now());
            assert_eq!(
                silent.page.note,
                "Check bind phrase and radio setting Backpack > Telemetry > ESPNOW"
            );
        }
        assert!(shown(&facts(&["listens 0"]), true, "", Instant::now())
            .page
            .rows
            .is_empty());
    }
}
