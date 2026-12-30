//! Sizes from the video itself. The sets are made with x264 and x265.

use home_player::source::Codec::{self, H264, H265};
use home_player::sps::{is_set, read};

/// Codec, width, height and the height with what is cut off. Width 0: 10 bit, refused
type Set = (Codec, i32, i32, i32, &'static str);

const SETS: [Set; 9] = [
    (H264, 1920, 1080, 1088, "67640028acd940780227e5c044000003000400000300f03c60c658"),
    (H264, 640, 360, 368, "6742c01eda0280bfe5c044000003000400000300f03c58ba80"),
    (H264, 1920, 1080, 1088, "67640028acd94078044fde0220000003002000000783e2c5b2c0"),
    (H264, 1280, 720, 720, "6764001facd9405005bb0110000003001000000303c0f1831960"),
    (H264, 0, 0, 0, "676e001ea6cb405017fcb80880000003008000001e078b1750"),
    (H265, 1920, 1080, 1080, "420101016000000300900000030000030078a003c08010e596566924caf0168080000003008000000f04"),
    (H265, 1280, 720, 720, "42010401600000030090000003000003005d0000a00280802d1659594aca565924caf0168080000003008000000f04"),
    (H265, 1916, 1076, 1080, "420101016000000300900000030000030078a003c08010e77796566924caf0168080000003008000000f04"),
    (H265, 0, 0, 0, "42010102200000030090000003000003003fa005020169365959a4932bc05a020000030002000003003c10"),
];
/// The first byte of a set
const HEADS: [(Codec, u8); 2] = [(H264, 0x67), (H265, 0x42)];

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect()
}

#[test]
fn sizes() {
    for (codec, w, h, coded_h, hex) in SETS {
        let set = bytes(hex);
        let size = read(codec, &set).map(|s| (s.w, s.h, s.coded_h));
        assert!(is_set(codec, &set));
        assert_eq!(size, (w > 0).then_some((w, h, coded_h)), "{hex}");
        assert!(read(codec, &set[..6]).is_none(), "cut off: {hex}");
    }
    assert!(!is_set(H264, &[0x68]) && !is_set(H265, &[0x44]) && !is_set(H264, &[]));
}

/// Never past the end, which would end the test, and never a size that is none
#[test]
fn broken_ones() {
    let mut last = 1u64;
    let mut random = || {
        last = last.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (last >> 33) as usize
    };
    for i in 0..200_000 {
        let (codec, head) = HEADS[i % 2];
        let from = bytes(SETS[random() % SETS.len()].4);
        let mut set: Vec<u8> = (0..1 + random() % 60).map(|j| if j < from.len() && random() % 8 != 0 { from[j] } else { random() as u8 }).collect();
        set[0] = head;
        let Some(s) = read(codec, &set) else { continue };
        let fits = |shown: i32, coded: i32| 0 < shown && shown <= coded && coded <= 16_384;
        assert!(fits(s.w, s.coded_w) && fits(s.h, s.coded_h), "{set:02x?}");
    }
}
