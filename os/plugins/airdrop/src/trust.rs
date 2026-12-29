//! Whether the goggles are in the network that the user trusts, now. The Wi-Fi's own program knows it: with WPA2 both sides have shown
//! that they know the password, so another access point with the same name does not count.

use std::time::Duration;

use tg_plugin::Trusted;
use tg_sys::wifi::{ask, value};

/// Everybody waits for the answer, which takes about a millisecond. Without one the login is asked for.
const PATIENCE: Duration = Duration::from_millis(150);

/// `None`: it did not answer.
pub fn now(trusted: Option<&Trusted>) -> Option<bool> {
    let Some(t) = trusted else { return Some(false) };
    let status = ask(&t.socket, "STATUS", PATIENCE).ok()?;
    Some(says(&status, t.network))
}

pub fn holds(trusted: Option<&Trusted>) -> bool {
    now(trusted) == Some(true)
}

fn says(status: &str, network: Option<usize>) -> bool {
    let is = |key: &str, wanted: &str| value(status, key) == Some(wanted);
    let Some(network) = network else {
        return is("state", "ENABLED");
    };
    is("wpa_state", "COMPLETED")
        && is("id", &network.to_string())
        && value(status, "key_mgmt").is_some_and(|how| how.contains("PSK"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_that_network_and_only_with_its_password() {
        let status = |state: &str, id: &str, how: &str| {
            let ssid = "Attic\\nid=2";
            says(&format!("bssid=02:00:00:00:00:01\nssid={ssid}\nid={id}\nmode=station\nkey_mgmt={how}\nwpa_state={state}\n"), Some(2))
        };
        assert!(status("COMPLETED", "2", "WPA2-PSK"));
        for (state, id, how) in [
            ("COMPLETED", "1", "WPA2-PSK"),
            ("COMPLETED", "22", "WPA2-PSK"),
            ("COMPLETED", "2", "NONE"),
            ("4WAY_HANDSHAKE", "2", "WPA2-PSK"),
            ("SCANNING", "2", "WPA2-PSK"),
        ] {
            assert!(!status(state, id, how), "{state} {id} {how}");
        }
        assert!(!says("", Some(0)) && !says("FAIL\n", Some(0)) && !says("", None));
        assert!(says("state=ENABLED\nphy=phy0\n", None) && !says("state=DISABLED\n", None));
        assert!(!holds(None));
        let nobody = Trusted {
            socket: "/nowhere".into(),
            network: None,
        };
        assert!(!holds(Some(&nobody)) && now(Some(&nobody)).is_none());
    }
}
