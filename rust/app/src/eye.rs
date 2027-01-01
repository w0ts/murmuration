//! The front camera's picture, read from the display while DJI's camera view is open (room.rs).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use home_pages::photo;
use home_pages::previews::Picture;
use home_ui::tg;
use tg_panel::{video_at, Panel};

/// Where it comes from
#[derive(Clone, Debug)]
pub enum Camera {
    /// `/` on the goggles
    Panel(PathBuf),
    /// The simulator's: a photo as wide as the screen
    File(PathBuf),
}

/// A picture that does not change for so long is none of the cameras
const STANDS_MS: i64 = 500;

#[derive(Default)]
pub(crate) struct Eye {
    /// Where its last picture was, and until when it counts
    at: Option<u64>,
    moved: Option<i64>,
}

impl Eye {
    /// Every round. Whether the cameras' picture is there and goes on
    pub(crate) fn look(&mut self, from: &Camera, now: i64) -> bool {
        match from {
            Camera::File(file) => file.is_file(),
            Camera::Panel(root) => {
                let at = video_at(root);
                let is_new = at.is_some() && self.at.is_some() && at != self.at;
                self.at = at;
                self.moved = if is_new { Some(now) } else { self.moved.filter(|_| at.is_some()) };
                self.moved.is_some_and(|moved| now - moved < STANDS_MS)
            }
        }
    }

    /// `None` in it: there is a picture, and nothing to be seen on it
    pub(crate) fn take(from: &Camera) -> io::Result<Option<Picture>> {
        match from {
            Camera::File(file) => shot(file),
            Camera::Panel(root) => {
                let still = Panel::open(root)?.still()?;
                let (w, h, took, all) = (still.w, still.h, still.took.as_millis(), still.all.as_millis());
                tg::log(
                    'I',
                    &format!("photo of a drone: {w}x{h} read in {took} ms, all tries {all} ms, try {}, newer pictures meanwhile: {}", still.tries, still.newer),
                );
                Ok(photo::taken(still.w, still.h, &still.pixels))
            }
        }
    }
}

/// Of the simulator
pub(crate) fn shot(file: &Path) -> io::Result<Option<Picture>> {
    Ok(photo::shot(&fs::read(file)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_that_goes_on_is_the_cameras() {
        let root = std::env::temp_dir().join(format!("home-eye-{}", std::process::id()));
        fs::create_dir_all(root.join("proc/display")).unwrap();
        let says = |at: &str| {
            let text = format!("VOP 0 - vop_lcdc0:\n\tplane 4 - video:\n\t\tstatus   : user enabled, actually enabled, src: offline\n\t\tframe    : res: 1280x720, fmt: yuv420sp-8, idx: 1, phy: {at}\n");
            fs::write(root.join("proc/display/plane"), text).unwrap();
        };
        let (from, mut eye) = (Camera::Panel(root.clone()), Eye::default());
        assert!(!eye.look(&from, 0), "no display");
        says("0x23554000");
        assert!(!eye.look(&from, 100) && !eye.look(&from, 200), "it may be an old one");
        says("0x23800000");
        assert!(eye.look(&from, 300) && eye.look(&from, 400));
        assert!(!eye.look(&from, 300 + STANDS_MS), "it stands still");
        says("0x23554000");
        assert!(eye.look(&from, 1000));
        says("0x0");
        assert!(!eye.look(&from, 1100));
        assert!(Eye::take(&from).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
