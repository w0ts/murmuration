//! Asks hostapd and wpa_supplicant over their control sockets, once every second, and hears what they say by themselves.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use tg_sys::wifi::{self, Own};

use crate::run::Stop;

const PATIENCE: Duration = Duration::from_secs(1);
const EVENT_MAX: usize = 4096;

pub struct Control {
    pub socket: PathBuf,
    /// Then nothing is asked any more: several questions without an answer would take longer than a stop may.
    pub stop: Stop,
}

impl Control {
    /// `None`: no answer.
    pub fn ask(&self, what: &str) -> Option<String> {
        self.stop.check().ok()?;
        wifi::ask(&self.socket, what, PATIENCE).ok()
    }
}

/// What wpa_supplicant tells by itself, such as that a password is wrong.
pub struct Events(Own);

impl Events {
    /// `None`: it does not listen yet.
    pub fn open(control: &Control) -> Option<Self> {
        control.stop.check().ok()?;
        let open = || -> io::Result<Self> {
            let own = Own::new()?;
            own.socket.connect(&control.socket)?;
            own.socket.set_nonblocking(true)?;
            own.socket.send(b"ATTACH")?;
            Ok(Events(own))
        };
        open().ok()
    }

    /// All that came since the last time, without waiting.
    pub fn heard(&self) -> Vec<String> {
        let mut heard = vec![];
        let mut one = vec![0; EVENT_MAX];
        while let Ok(n) = self.0.socket.recv(&mut one) {
            heard.push(String::from_utf8_lossy(&one[..n]).into_owned());
        }
        heard
    }
}

/// The number of the network whose password an event calls wrong.
pub fn wrong_password(event: &str) -> Option<usize> {
    // its level is in front: <3>
    let (_, event) = event.split_once('>')?;
    let rest = event.strip_prefix("CTRL-EVENT-SSID-TEMP-DISABLED id=")?;
    // the network's name is in between, and may hold any text
    let (id, rest) = rest.split_once(' ')?;
    (rest.trim_end().rsplit(' ').next() == Some("reason=WRONG_KEY"))
        .then(|| id.parse().ok())
        .flatten()
}

/// wpa_supplicant waits before it tries a network again.
pub fn leaves_out(event: &str) -> bool {
    event.contains(">CTRL-EVENT-SSID-TEMP-DISABLED ")
}

/// For the log, without names and addresses: a try that failed, as an event tells it.
pub fn refused(event: &str) -> Option<String> {
    let (_, event) = event.split_once('>')?;
    // the last one: a network's name may hold any text
    let last = |key: &str| {
        event
            .trim_end()
            .rsplit(' ')
            .find_map(|w| w.strip_prefix(key))
    };
    let status = || last("status_code=")?.parse::<u16>().ok();
    if event.starts_with("CTRL-EVENT-ASSOC-REJECT ") {
        Some(format!("association refused: status {}", status()?))
    } else if event.starts_with("CTRL-EVENT-AUTH-REJECT ") {
        Some(format!("authentication refused: status {}", status()?))
    } else if event.starts_with("CTRL-EVENT-SSID-TEMP-DISABLED ") {
        let seconds: u32 = last("duration=")?.parse().ok()?;
        let is_password = wrong_password(&format!("<3>{event}")).is_some();
        let why = if is_password {
            "password"
        } else {
            "no connection"
        };
        Some(format!("wpa_supplicant waits {seconds} s: {why}"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixDatagram;
    use std::time::Instant;

    #[test]
    fn an_event_about_a_password() {
        let event =
            |rest: &str| wrong_password(&format!("<3>CTRL-EVENT-SSID-TEMP-DISABLED {rest}"));
        let wrong = "id=2 ssid=\"A b\" auth_failures=1 duration=10 reason=WRONG_KEY";
        assert_eq!(event(wrong), Some(2));
        assert_eq!(
            event("id=2 ssid=\"id=1 reason=WRONG_KEY\" auth_failures=1 duration=10 reason=CONN_FAILED"),
            None
        );
        assert_eq!(wrong_password("<3>CTRL-EVENT-SCAN-RESULTS "), None);
        assert_eq!(event(""), None);
    }

    #[test]
    fn a_failed_try_for_the_log() {
        let said = |event: &str| refused(&format!("<3>CTRL-EVENT-{event}"));
        let of = |text: &str| Some(text.to_string());
        assert_eq!(
            said("ASSOC-REJECT bssid=aa:bb status_code=17"),
            of("association refused: status 17")
        );
        assert_eq!(
            said("AUTH-REJECT aa:bb auth_type=0 auth_transaction=2 status_code=1"),
            of("authentication refused: status 1")
        );
        let waits =
            "SSID-TEMP-DISABLED id=0 ssid=\"A duration=7\" auth_failures=1 duration=10 reason=";
        assert_eq!(
            said(&format!("{waits}CONN_FAILED")),
            of("wpa_supplicant waits 10 s: no connection")
        );
        assert_eq!(
            said(&format!("{waits}WRONG_KEY")),
            of("wpa_supplicant waits 10 s: password")
        );
        assert_eq!(said("SCAN-RESULTS "), None);
        assert_eq!(said("ASSOC-REJECT bssid=aa:bb"), None);
    }

    #[test]
    fn a_question_gets_its_answer_or_none() {
        let socket = std::env::temp_dir().join(format!("network-control-{}", std::process::id()));
        let control = Control {
            socket: socket.clone(),
            stop: Stop::default(),
        };
        assert_eq!(control.ask("STATUS"), None, "nobody there");
        let there = UnixDatagram::bind(&socket).unwrap();
        let answers = std::thread::spawn(move || {
            let mut question = [0; 64];
            let (n, from) = there.recv_from(&mut question).unwrap();
            there.send_to_addr(&question[..n], &from).unwrap();
            there
        });
        assert_eq!(control.ask("STATUS").as_deref(), Some("STATUS"));
        let silent = answers.join().unwrap();
        let begin = Instant::now();
        // its queue fills up, and then even the question does not get through
        for _ in 0..3 {
            assert_eq!(control.ask("STATUS"), None);
        }
        assert!(begin.elapsed() < PATIENCE * 6);
        control.stop.set();
        let begin = Instant::now();
        assert_eq!(control.ask("STATUS"), None);
        assert!(begin.elapsed() < PATIENCE / 2, "not asked after the stop");
        drop(silent);
        std::fs::remove_file(socket).unwrap();
    }
}
