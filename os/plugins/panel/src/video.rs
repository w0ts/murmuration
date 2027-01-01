//! The video's layer alone, for who copies it itself and often. The list of the layers is short and is read each time; the controller's
//! registers only when the layer has another shape.

use std::io;
use std::path::Path;

use crate::display::{planes, shape, video_facts, Kind, Registers, BT709, VIDEO};
use crate::text::whole;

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
    Ok(shown_in(&whole(&root.join("proc/display/plane"))?))
}

/// The same for who asks again and again. What does not fit to the last answer is asked once more: the list may have been half-written.
pub fn shown_after(root: &Path, last: Option<&Shown>) -> io::Result<Option<Shown>> {
    let file = root.join("proc/display/plane");
    steady(last, &mut || Ok(shown_in(&whole(&file)?)))
}

/// Who looks does so four times a second or more, and the panel has at most 100 pictures in one.
const MOST_BETWEEN: u64 = 1000;

fn steady(
    last: Option<&Shown>,
    read: &mut dyn FnMut() -> io::Result<Option<Shown>>,
) -> io::Result<Option<Shown>> {
    let now = read()?;
    let fits = match (last, &now) {
        (None, Some(_)) => true,
        (Some(last), Some(now)) => follows(last, now),
        (_, None) => false,
    };
    if fits {
        Ok(now)
    } else {
        read()
    }
}

/// Between two looks a picture has the same shape, and the counts went on a little.
fn follows(last: &Shown, now: &Shown) -> bool {
    let on = |last: Option<u64>, now: Option<u64>| match (last, now) {
        (Some(last), Some(now)) => (last..=last + MOST_BETWEEN).contains(&now),
        (last, now) => last == now,
    };
    last.shape == now.shape
        && on(last.count, now.count)
        && on(last.dropped, now.dropped)
        && on(last.repeats, now.repeats)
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
    let text = |name: &str| whole(&root.join("proc/display").join(name));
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
    fn a_list_that_does_not_fit_is_asked_once_more() {
        let good = Shown {
            at: 0x2355_4000,
            size: (1920, 1080),
            shape: "as it was".into(),
            count: Some(4000),
            dropped: Some(3),
            repeats: Some(70),
        };
        let next = Shown {
            count: Some(4002),
            repeats: Some(75),
            at: 0x2400_0000,
            ..good.clone()
        };
        let ask = |last: Option<&Shown>, all: [Option<Shown>; 2]| {
            let mut n = 0;
            let got = steady(last, &mut || {
                n += 1;
                Ok(all[n - 1].clone())
            });
            (got.unwrap(), n)
        };
        let fits = Some(next.clone());
        assert_eq!(ask(Some(&good), [fits.clone(), None]), (fits.clone(), 1));
        assert_eq!(ask(None, [fits.clone(), None]), (fits.clone(), 1));
        assert_eq!(ask(None, [None, fits.clone()]), (fits.clone(), 2));
        for torn in [
            None,
            Some(Shown {
                count: Some(400),
                ..next.clone()
            }),
            Some(Shown {
                count: Some(40_026),
                ..next.clone()
            }),
            Some(Shown {
                count: None,
                ..next.clone()
            }),
            Some(Shown {
                repeats: Some(7),
                ..next.clone()
            }),
            Some(Shown {
                shape: "offlin".into(),
                ..next.clone()
            }),
        ] {
            assert_eq!(
                ask(Some(&good), [torn.clone(), fits.clone()]),
                (fits.clone(), 2)
            );
            // the display says it twice: so it is
            assert_eq!(ask(Some(&good), [torn.clone(), torn.clone()]), (torn, 2));
        }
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
