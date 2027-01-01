//! As the goggles said it on 28 December, 16:21 with the front cameras on the panel and 16:19 without.

use std::fs;

use super::*;

const OPEN: &str = include_str!("../testdata/camera-open.txt");
const SHUT: &str = include_str!("../testdata/camera-shut.txt");
const REGISTERS: &str = include_str!("../testdata/regcfg.txt");

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let of = std::env::temp_dir().join(format!("tg-whole-{name}-{}", std::process::id()));
        fs::create_dir_all(of.join("proc/display")).unwrap();
        let whole = REGISTERS
            .replace(
                "\"frame_fmt0_vactive\" : 720",
                "\"frame_fmt0_vactive\" : 1080",
            )
            .replace(
                "\"frame_fmt0_hactive\" : 1280",
                "\"frame_fmt0_hactive\" : 1920",
            )
            .replace("\"video_crop_en\" : 1", "\"video_crop_en\" : 0")
            .replace(
                "\"video_y_stride_stride\" : 1792",
                "\"video_y_stride_stride\" : 2048",
            )
            .replace("\"gfx_crop_en\" : [ 1,0]", "\"gfx_crop_en\" : [ 0,0]")
            .replace("[ 5120,7680]", "[ 7680,7680]")
            .replace("36887808", &(36_807_168 + 2048 * 1080 / 16).to_string());
        fs::write(of.join("proc/display/regcfg"), whole).unwrap();
        Folder(of)
    }
    fn plane(&self, text: &str) {
        fs::write(self.0.join("proc/display/plane"), text).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_cameras_are_there_and_djis_video_is_not() {
    let f = Folder::new("camera");
    assert_eq!(is_camera_alone(&f.0), None, "no list");
    f.plane(OPEN);
    assert_eq!(is_camera_alone(&f.0), Some(true));
    f.plane(SHUT);
    assert_eq!(is_camera_alone(&f.0), Some(false));
    // both: DJI's service still makes its video, as beside a receiver
    let wrb = "plane 7 - wrb:\n\t\tstatus   : user ";
    let both = OPEN.replacen(&format!("{wrb}disabled"), &format!("{wrb}enabled"), 1);
    assert_ne!(both, OPEN);
    f.plane(&both);
    assert_eq!(is_camera_alone(&f.0), Some(false));
}

#[test]
fn where_the_camera_and_the_pages_lie() {
    let f = Folder::new("where");
    f.plane(OPEN);
    let mut look = Look::new(&f.0);
    let whole = look.look().unwrap().unwrap();
    assert_eq!((whole.size, whole.is_taken), ((1920, 1080), false));
    let (at, lines) = whole.video.unwrap();
    assert_eq!(
        (at, lines.stride, lines.size),
        (0x3164_0000, 2048, (1920, 1080))
    );
    assert_eq!(lines.colour, 2048 * 1080);
    assert_eq!(lines.bytes, 2048 * 1080 * 3 / 2);
    assert_eq!(whole.count, Some(2552));
    let [page] = &whole.over[..] else {
        panic!("{:?}", whole.over)
    };
    assert_eq!(
        (page.at, page.stride, page.alpha),
        (0x3636_4000, 7680, None)
    );
    // another picture of the camera draws no page, another page does
    f.plane(&OPEN.replacen("frame cnt: 2552", "frame cnt: 2553", 1));
    let next = look.look().unwrap().unwrap();
    assert_eq!((next.count, &next.drawn), (Some(2553), &whole.drawn));
    f.plane(&OPEN.replacen("frame cnt: 3,", "frame cnt: 4,", 1));
    assert_ne!(look.look().unwrap().unwrap().drawn, whole.drawn);
    f.plane(SHUT);
    let shut = look.look().unwrap().unwrap();
    assert!(shut.is_taken && shut.video.is_none());
}
