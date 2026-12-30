//! The video's layer alone, for who copies it itself and often. The list of the layers is short and is read each time; the controller's
//! registers only when the layer has another shape.

use std::fs;
use std::io;
use std::path::Path;

use crate::display::{planes, shape, video_facts, Kind, Registers, BT709, VIDEO};

/// What the list says of the layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub at: u64,
    pub size: (usize, usize),
    /// Changes with whatever else changes but the place in memory and the counts.
    pub shape: String,
    /// Pictures handed over by the layer's user, those that the display left out, and refreshes without a new one. `None`: not said.
    pub count: Option<u64>,
    pub dropped: Option<u64>,
    pub repeats: Option<u64>,
}

/// How its picture lies in memory, and where on the panel. NV12: the brightness, then both colours in pairs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lines {
    pub stride: usize,
    /// From the start of the brightness to that of the colours.
    pub colour: u64,
    /// The part of it that is shown.
    pub crop: (usize, usize),
    pub size: (usize, usize),
    pub place: (usize, usize),
    /// Bytes from its start to its end.
    pub bytes: usize,
    /// The panel shows it as BT.709 in the limited range, which is what a player takes a video for.
    pub is_usual: bool,
}

/// `None`: no video there that can be read.
pub fn shown(root: &Path) -> io::Result<Option<Shown>> {
    let text = fs::read_to_string(root.join("proc/display/plane"))?;
    Ok(shown_in(&text))
}

fn shown_in(text: &str) -> Option<Shown> {
    let plane = planes(text).into_iter().find(|p| p.id == VIDEO)?;
    let (dropped, repeats) = video_facts(text);
    (plane.at != 0 && plane.w > 0).then(|| Shown {
        at: plane.at,
        size: (plane.w, plane.h),
        shape: format!("{:?}", shape(std::slice::from_ref(&plane))),
        count: plane.count,
        dropped,
        repeats,
    })
}

/// `None`: it is not a picture as the receivers make them, so nobody may read it.
pub fn lines(root: &Path) -> io::Result<Option<Lines>> {
    let text = |name: &str| fs::read_to_string(root.join("proc/display").join(name));
    let (list, registers) = (text("plane")?, text("regcfg")?);
    Ok(lines_in(
        &list,
        &registers,
        &text("status").unwrap_or_default(),
    ))
}

fn lines_in(list: &str, registers: &str, status: &str) -> Option<Lines> {
    let mut planes = planes(list);
    planes.retain(|p| p.id == VIDEO);
    let screen = Registers::read(registers).screen(&planes, status)?;
    let ([layer], [plane]) = (&screen.layers[..], &planes[..]) else {
        return None;
    };
    // the receivers' rows begin at each 256 bytes, and the colours right behind the brightness: anything else is another program's
    let is_ours = layer.kind == Kind::Video
        && layer.stride == plane.w.next_multiple_of(256)
        && layer.colour == (layer.stride * plane.h) as u64;
    is_ours.then_some(Lines {
        stride: layer.stride,
        colour: layer.colour,
        crop: layer.crop,
        size: layer.size,
        place: layer.place,
        bytes: layer.stride * plane.h * 3 / 2,
        is_usual: screen.matrix == BT709,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::tests::{PLANES, REGISTERS};

    /// As the display says it for a layer of a receiver's.
    fn text(w: usize, h: usize, stride: usize, colour: usize) -> (String, String) {
        let list = PLANES.replacen("res: 1280x720", &format!("res: {w}x{h}"), 1);
        let at = 36_807_168;
        let registers = REGISTERS
            .replace("\"video_crop_en\" : 1", "\"video_crop_en\" : 0")
            .replace(
                "\"video_y_stride_stride\" : 1792",
                &format!("\"video_y_stride_stride\" : {stride}"),
            )
            .replace("36887808", &(at + colour / 16).to_string());
        (list, registers)
    }

    #[test]
    fn every_receivers_lines_are_known_and_no_others() {
        // Analog: 4:3, 16:9, twice, small. HDZero: the first two. fpvOS: the same, and 720 lines without the 2D engine
        for (w, h, stride) in [
            (1440, 1080, 1536),
            (1920, 1080, 2048),
            (1280, 960, 1280),
            (1024, 768, 1024),
            (1280, 720, 1280),
            (960, 720, 1024),
        ] {
            let (list, registers) = text(w, h, stride, stride * h);
            let lines = lines_in(&list, &registers, "").unwrap_or_else(|| panic!("{w}x{h}"));
            assert_eq!(
                (lines.stride, lines.colour, lines.size),
                (stride, (stride * h) as u64, (w, h))
            );
            assert_eq!((lines.bytes, lines.is_usual), (stride * h * 3 / 2, true));
            let (list, registers) = text(w, h, stride + 256, (stride + 256) * h);
            assert_eq!(lines_in(&list, &registers, ""), None);
            let (list, registers) = text(w, h, stride, stride * (h + 8));
            assert_eq!(lines_in(&list, &registers, ""), None);
        }
        assert_eq!(
            lines_in(&PLANES.replace("yuv420sp-8", "yuv420sp-10"), REGISTERS, ""),
            None
        );
        assert_eq!(lines_in("", "", ""), None);
    }

    #[test]
    fn its_counts_are_its_own() {
        let counts = "phy: 0x23554000\n\t\t           frame cnt: 40, in queue: 0\n\t\t           frame total drop: 3, repeat: 9, total repeat: 99";
        let text = PLANES.replacen("phy: 0x23554000", counts, 1);
        let seen = shown_in(&text).unwrap();
        assert_eq!((seen.at, seen.size), (0x2355_4000, (1280, 720)));
        assert_eq!(
            (seen.count, seen.dropped, seen.repeats),
            (Some(40), Some(3), Some(99))
        );
        let plain = shown_in(PLANES).unwrap();
        assert_eq!(
            (plain.count, plain.dropped, plain.repeats),
            (None, None, None)
        );
        assert_eq!(plain.shape, seen.shape);
        let above = PLANES.replacen(
            "phy: 0x30965000",
            &counts.replace("0x23554000", "0x30965000"),
            1,
        );
        assert_eq!(shown_in(&above).unwrap().repeats, None);
        assert_eq!(shown_in(&PLANES.replacen("0x23554000", "0x0", 1)), None);
    }
}
