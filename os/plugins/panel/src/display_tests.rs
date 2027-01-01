use super::*;

pub const PLANES: &str = include_str!("../testdata/plane.txt");
pub const REGISTERS: &str = include_str!("../testdata/regcfg.txt");

#[test]
fn the_layers_are_read_as_the_controller_says_them() {
    let screen = Registers::read(REGISTERS)
        .screen(&planes(PLANES), "")
        .unwrap();
    assert_eq!((screen.w, screen.h, screen.layers.len()), (1280, 720, 2));
    let video = &screen.layers[0];
    assert_eq!((video.kind, video.at), (Kind::Video, 0x2355_4000));
    assert_eq!((video.stride, video.colour), (1792, 1792 * 720));
    assert_eq!((video.size, video.alpha), ((1132, 720), Some(255)));
    let above = &screen.layers[1];
    assert_eq!((above.kind, above.stride), (Kind::Clear, 5120));
    assert_eq!((above.at, above.alpha), (0x3096_5000, None));
    assert_eq!(screen.matrix, BT709);
}

#[test]
fn a_plane_without_a_place_is_not_on_the_panel() {
    let status = "VOP 0 - vop_lcdc0:\n\tplane 4 - video: order  0, used by pid 1\n\tplane 5 -  gfx0: order -1, used by pid 2\n\
                  VOP 1 - vop_lcdc1:\n\tplane 4 - video: order -1, used by pid 1\n";
    let screen = Registers::read(REGISTERS).screen(&planes(PLANES), status);
    let kinds: Vec<_> = screen.unwrap().layers.iter().map(|l| l.kind).collect();
    assert_eq!(kinds, [Kind::Video]);
}

#[test]
fn the_finished_picture_counts_when_somebody_wants_it() {
    assert_eq!(copy(&planes(PLANES)), None);
    let on = PLANES.replace(
        "\tplane 7 - wrb:\n\t\tstatus   : user disabled, actually disabled, src: offline\n\t\tframe    : no input frame",
        "\tplane 7 - wrb:\n\t\tstatus   : user enabled, actually enabled, src: offline\n\t\tframe    : res: 1920x1080, fmt: rgb888-i32, idx: 1, phy: 0x31640000\n\t\t           frame cnt: 2552, in queue: 1",
    );
    let all = planes(&on);
    let plane = copy(&all).unwrap();
    assert_eq!((plane.count, plane.at), (Some(2552), 0x3164_0000));
    let screen = plane.screen().unwrap();
    assert_eq!(
        (screen.w, screen.h, screen.layers[0].stride),
        (1920, 1080, 7680)
    );
}

#[test]
fn nothing_but_pictures_in_memory_is_read() {
    let registers = Registers::read(REGISTERS);
    for at in ["0x0", "0xf8046000", "0x7ffff000"] {
        let text = PLANES.replace("0x23554000", at);
        let screen = registers.screen(&planes(&text), "").unwrap();
        assert_eq!(screen.layers.len(), 1, "{at}");
    }
    let narrow = REGISTERS.replace(
        "\"video_y_stride_stride\" : 1792",
        "\"video_y_stride_stride\" : 8",
    );
    let screen = Registers::read(&narrow).screen(&planes(PLANES), "");
    assert_eq!(screen.unwrap().layers.len(), 1);
}

#[test]
fn half_a_text_does_no_harm() {
    for end in (0..PLANES.len()).filter(|i| PLANES.is_char_boundary(*i)) {
        let _ = Registers::read(REGISTERS).screen(&planes(&PLANES[..end]), &PLANES[..end]);
    }
    for end in 0..REGISTERS.len() {
        let _ = Registers::read(&REGISTERS[..end]).screen(&planes(PLANES), "");
    }
}

#[test]
fn only_a_new_picture_of_a_layer_counts_as_drawn() {
    let counts = "phy: 0x23554000\n\t\t           frame cnt: 40, in queue: 0\n\t\t           frame total drop: 0, repeat: 9, total repeat: 99";
    let text = PLANES.replacen("phy: 0x23554000", counts, 1);
    let same = |a: &str, b: &str| {
        let new = text.replacen(a, b, 1);
        assert_ne!(new, text, "{a} is not in the text");
        drawn(&new) == drawn(&text)
    };
    assert!(!drawn(PLANES).is_empty());
    assert!(!same("0x23554000", "0x23555000"));
    assert!(!same("frame cnt: 40", "frame cnt: 41"));
    assert!(same("total repeat: 99", "total repeat: 100"));
    // the other controller, and the copy
    let copy = PLANES.find("plane 7 - wrb").unwrap();
    let new = PLANES[copy..].replacen("disabled", "enabled", 1);
    assert_eq!(drawn(&[&PLANES[..copy], &new].concat()), drawn(PLANES));
}

#[test]
fn the_video_and_what_lies_over_it() {
    let all = |text: &str| Registers::read(REGISTERS).screen(&planes(text), "");
    let apart = |text: &str| all(text).unwrap().apart();
    let kinds = |s: &Screen| s.layers.iter().map(|l| l.kind).collect::<Vec<_>>();
    let (under, over) = apart(PLANES).unwrap();
    assert_eq!(kinds(&under), [Kind::Video]);
    assert_eq!(kinds(&over), [Kind::Clear]);
    assert_eq!((under.w, over.w, over.h), (1280, 1280, 720));
    // there is no video
    let (under, over) = apart(&PLANES.replace("0x23554000", "0x0")).unwrap();
    assert_eq!((under.layers.len(), over.layers.len()), (0, 1));
    // the video lies over a menu: it cannot be told apart
    assert_eq!(apart(&PLANES.replacen("order: 0", "order: 2", 1)), None);
}

#[test]
fn what_lies_over_the_video_is_drawn_by_itself() {
    let video = PLANES.replacen("0x23554000", "0x23555000", 1);
    let menu = PLANES.replacen("0x30965000", "0x30966000", 1);
    let now = drawn_over(PLANES);
    assert!(!now.is_empty() && drawn_over(&video) == now && drawn_over(&menu) != now);
}

#[test]
fn whose_video_is_on_the_panel() {
    let of = |plane: &str| {
        video_user(&format!("VOP 0 - vop_lcdc0:\n\t{plane}\n\tplane 5 -  gfx0: order  1, used by pid 9\nVOP 1 - vop_lcdc1:\n\tplane 4 - video: order  0, used by pid 7\n"))
    };
    assert_eq!(
        of("plane 4 - video: order  0, used by pid 12"),
        Some(Some(12))
    );
    for none in [
        "plane 4 - video: order -1, used by pid 12",
        "plane 4 - video: order  0, used by pid 0",
        "plane 4 - video: no frame, used by pid 12",
        "plane 4 - video: unused",
    ] {
        assert_eq!(of(none), Some(None), "{none}");
    }
    for says_nothing in [
        "plane 4 - video: offlin 0, used by pid 12",
        "plane 4 - video: order  0",
        "plane 4 - video: order  0, used by pid x",
        "plane 4 - video: used by pid 12",
        "plane 41 - video: order  0, used by pid 12",
        "",
    ] {
        assert_eq!(of(says_nothing), None, "{says_nothing}");
    }
    assert_eq!(video_user(""), None);
    assert_eq!(
        video_user("VOP 0 -\n\tplane 4 - video: order  0, used by pid 1"),
        None
    );
}

#[test]
fn a_layer_far_beside_the_panel_is_not_read() {
    let sound = |place| {
        let layer = Layer {
            kind: Kind::Video,
            at: 0x2355_4000,
            stride: 1280,
            colour: 1280 * 720,
            crop: (0, 0),
            size: (1280, 720),
            place,
            alpha: None,
        };
        layer.is_sound()
    };
    assert!(sound((0, 0)) && sound((320, 180)) && sound((1920, 1080)));
    for place in [(65_535, 0), (0, 65_535), (usize::MAX, 0), (3000, 0)] {
        assert!(!sound(place), "{place:?}");
    }
}
