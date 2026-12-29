//! AirPlay on this computer: a screen that shows nothing, and no word to the network.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::Path;
use std::sync::Arc;

use plugin_airplay::{Display, Over, Picture, Place, Places, Ports, Size};

use crate::{test_folder, Here};

struct Dark;

impl Display for Dark {
    fn open(&self, _: Size, _: &dyn Fn() -> bool) -> Result<Box<dyn Picture>, Over> {
        Ok(Box::new(Dark))
    }
}

impl Picture for Dark {
    fn show(&mut self, _: &[u8], _: bool) -> Result<(), Over> {
        Ok(())
    }
    fn still(&mut self) -> Result<(), Over> {
        Ok(())
    }
}

impl Place for Here {
    fn find(own: &Path) -> Places {
        let test = test_folder(own);
        let control = std::fs::read_to_string(test.join("port")).unwrap();
        let group = std::fs::read_to_string(test.join("group")).unwrap();
        Places {
            root: test.into(),
            kept: test.join("kept"),
            display: Arc::new(Dark),
            ports: Ports {
                control: control.parse().unwrap(),
                ..Ports::default()
            },
            group: SocketAddrV4::new(Ipv4Addr::LOCALHOST, group.parse().unwrap()),
            trace: test.join("look"),
        }
    }
}
