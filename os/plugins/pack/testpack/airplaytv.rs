//! AirPlay to a TV on this computer: the network is one address that the test sends to.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::Path;
use std::sync::Arc;

use plugin_airplay::tv::{Near, Own, Place, Places};

use crate::{test_folder, video, Here};

impl Place for Here {
    fn find(own: &Path) -> Places {
        let test = test_folder(own).to_owned();
        let group = std::fs::read_to_string(test.join("group")).unwrap();
        Places {
            kept: test.join("kept"),
            media: [Arc::new(video::Video), Arc::new(video::Video)],
            group: SocketAddrV4::new(Ipv4Addr::LOCALHOST, group.parse().unwrap()),
            trace: test.join("look"),
            own: Own {
                kept: test.join("airplay"),
                // this computer is a TV here, but once the test says otherwise
                has: Arc::new(move |_| {
                    std::fs::rename(test.join("ours"), test.join("refused")).is_ok()
                }),
                near: Near {
                    known: Arc::new(Vec::new),
                    is_watched: Arc::new(|| false),
                    shown: own.join("shown"),
                },
            },
        }
    }
}
