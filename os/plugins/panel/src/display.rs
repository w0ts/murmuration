//! What the display controller says of itself: which layers are on the panel, and where they lie in memory.
//! The same reading as `tg dev snap` (host/core/src/screen.ts).

use std::collections::HashMap;

/// Its own copy of the finished picture.
const COPY: u32 = 7;
/// Only videos lie in it: what is drawn over them has its own ones.
pub const VIDEO: u32 = 4;
const COPY_FORMAT: &str = "rgb888-i32";
const SIZE_MIN: usize = 16;
const SIZE_MAX: usize = 4096;
/// Pictures lie in memory, registers far above it. Reading those could hang the goggles.
const MEMORY: std::ops::Range<u64> = 0x0100_0000..0x8000_0000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plane {
    pub id: u32,
    /// The user of it wants it.
    wanted: bool,
    on: bool,
    pub w: usize,
    pub h: usize,
    format: String,
    pub at: u64,
    pub count: Option<u64>,
    order: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Video,
    /// Each point has its own opacity.
    Clear,
    Solid,
}

/// One layer as it is drawn: the part of it, from `crop`, at `place`.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub kind: Kind,
    pub at: u64,
    pub stride: usize,
    /// From the start of the brightness to that of the colour.
    pub colour: u64,
    pub crop: (usize, usize),
    pub size: (usize, usize),
    pub place: (usize, usize),
    /// `None`: each point's own.
    pub alpha: Option<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub w: usize,
    pub h: usize,
    /// The lowest first.
    pub layers: Vec<Layer>,
    pub matrix: Matrix,
}

/// From YUV to RGB, times 1024, and what is taken off before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub m: [i32; 9],
    pub off: (i32, i32),
}

pub const BT709: Matrix = Matrix {
    m: [1192, 0, 1836, 1192, -218, -546, 1192, 2163, 0],
    off: (16, 128),
};

fn after<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.split_once(key).map(|(_, rest)| rest)
}

fn number<T: std::str::FromStr>(text: &str) -> Option<T> {
    let end = text
        .char_indices()
        .find(|(i, c)| !(c.is_ascii_digit() || (*i == 0 && *c == '-')))
        .map_or(text.len(), |(i, _)| i);
    text[..end].parse().ok()
}

/// The panel's planes, from `/proc/display/plane`.
pub fn planes(text: &str) -> Vec<Plane> {
    let mut all: Vec<Plane> = vec![];
    for line in ours(text).lines().map(str::trim) {
        if let Some(id) = line.strip_prefix("plane ").and_then(number) {
            all.push(Plane {
                id,
                ..Plane::default()
            });
        }
        if let Some(plane) = all.last_mut() {
            plane.told(line);
        }
    }
    all
}

/// The other controller is not the panel's.
fn ours(text: &str) -> &str {
    let from = after(text, "VOP 0").unwrap_or_default();
    from.split("VOP 1").next().unwrap_or_default()
}

impl Plane {
    /// A picture of it is on the panel.
    pub fn is_shown(&self) -> bool {
        self.on && self.at != 0 && self.w > 0
    }

    fn told(&mut self, line: &str) {
        if line.starts_with("status") {
            self.wanted = line.contains("user enabled");
            self.on = line.contains("actually enabled");
        }
        if let Some(rest) = after(line, "phy: 0x") {
            let end = rest.find(|c: char| !c.is_ascii_hexdigit());
            let at = &rest[..end.unwrap_or(rest.len())];
            self.at = u64::from_str_radix(at, 16).unwrap_or(0);
        }
        if let Some(rest) = after(line, "res: ") {
            self.w = number(rest).unwrap_or(0);
            self.h = after(rest, "x").and_then(number).unwrap_or(0);
        }
        if let Some(rest) = after(line, "fmt: ") {
            self.format = rest.split(',').next().unwrap_or_default().into();
        }
        if let Some(rest) = line.strip_prefix("frame cnt: ") {
            self.count = number(rest);
        }
        if let Some(rest) = after(line, "order: ") {
            self.order = number(rest).unwrap_or(0);
        }
    }
}

/// Of the video's layer: pictures left out, and refreshes without a new one, both since it began.
pub fn video_facts(text: &str) -> (Option<u64>, Option<u64>) {
    let of_video = |line: &&str| line.strip_prefix("plane ").and_then(number) == Some(VIDEO);
    let mut lines = ours(text).lines().map(str::trim);
    if lines.find(of_video).is_none() {
        return (None, None);
    }
    let line = lines
        .take_while(|line| !line.starts_with("plane "))
        .find(|line| line.starts_with("frame total drop: "));
    let get = |key| line.and_then(|line| number(after(line, key)?));
    (get("total drop: "), get("total repeat: "))
}

/// What changes when a layer is drawn, moved, or comes and goes. The controller's own copy is not one, and it counts always.
pub fn drawn(text: &str) -> String {
    drawn_of(text, |id| id != Some(COPY))
}

/// The same of what lies over the video.
pub fn drawn_over(text: &str) -> String {
    drawn_of(text, |id| ![Some(COPY), Some(VIDEO)].contains(&id))
}

fn drawn_of(text: &str, is_one: impl Fn(Option<u32>) -> bool) -> String {
    let mut all = String::new();
    let mut is_layer = false;
    for line in ours(text).lines().map(str::trim) {
        if let Some(id) = line.strip_prefix("plane ") {
            is_layer = is_one(number(id));
        }
        // the numbers of repeats change without a new picture
        if !is_layer || line.starts_with("frame total") || line.starts_with("frame cfg") {
            continue;
        }
        let counts = line.starts_with("frame cnt");
        let line = if counts {
            line.split(',').next().unwrap_or_default()
        } else {
            line
        };
        all.push_str(line);
        all.push('\n');
    }
    all
}

/// The finished picture, if the controller makes one. It is told only while it is written.
pub fn copy(planes: &[Plane]) -> Option<&Plane> {
    planes.iter().find(|p| p.id == COPY && p.wanted)
}

impl Plane {
    /// As the only layer, when it can be read.
    pub fn screen(&self) -> Option<Screen> {
        let layer = Layer {
            kind: Kind::Solid,
            at: self.at,
            stride: self.w * 4,
            colour: 0,
            crop: (0, 0),
            size: (self.w, self.h),
            place: (0, 0),
            alpha: Some(255),
        };
        (self.format == COPY_FORMAT && self.w.min(self.h) >= SIZE_MIN && layer.is_sound()).then(
            || Screen {
                w: self.w,
                h: self.h,
                layers: vec![layer],
                matrix: BT709,
            },
        )
    }
}

impl Screen {
    /// The video, and what lies over it. The first one has no layer when there is no video. `None`: something lies under the video.
    pub fn apart(mut self) -> Option<(Screen, Screen)> {
        let is_video = |l: &Layer| l.kind == Kind::Video;
        let videos = usize::from(self.layers.first().is_some_and(is_video));
        let layers = self.layers.split_off(videos);
        let over = Screen {
            layers,
            ..self.clone()
        };
        (!over.layers.iter().any(is_video)).then_some((self, over))
    }
}

impl Layer {
    /// Whether all that would be read is a picture in memory.
    fn is_sound(&self) -> bool {
        let point = if self.kind == Kind::Video { 1 } else { 4 };
        let (w, h) = (self.crop.0 + self.size.0, self.crop.1 + self.size.1);
        let long = (self.stride * h) as u64;
        let whole = if self.kind == Kind::Video {
            self.colour + long / 2
        } else {
            long
        };
        let is_near = |place: usize, size: usize| place <= SIZE_MAX.saturating_sub(size);
        self.size.0 > 0
            && self.size.1 > 0
            && is_near(self.place.0, self.size.0)
            && is_near(self.place.1, self.size.1)
            && w <= SIZE_MAX
            && h <= SIZE_MAX
            && (w * point..=SIZE_MAX * 4).contains(&self.stride)
            && MEMORY.contains(&self.at)
            && MEMORY.contains(&(self.at + whole))
    }
}

/// The controller's registers, from `/proc/display/regcfg`.
#[derive(Default)]
pub struct Registers(HashMap<String, Vec<i64>>);

impl Registers {
    pub fn read(text: &str) -> Self {
        let from = after(text, "vop_id: 0=").unwrap_or_default();
        let ours = from.split("vop_id: 1=").next().unwrap_or_default();
        let one = |line: &str| {
            let (name, value) = line.trim().strip_prefix('"')?.split_once("\" :")?;
            let value = value.trim().trim_end_matches(',').trim();
            let value = value.trim_start_matches('[').trim_end_matches(']');
            let all: Result<Vec<i64>, _> = value.split(',').map(|n| n.trim().parse()).collect();
            Some((name.to_owned(), all.ok()?))
        };
        Self(ours.lines().filter_map(one).collect())
    }

    fn at(&self, name: &str, i: usize) -> Option<i64> {
        self.0.get(name)?.get(i).copied()
    }

    fn size(&self, name: &str, i: usize) -> Option<usize> {
        self.at(name, i)?.try_into().ok()
    }

    /// The layers are where `planes` says, since that is newer than the registers. The rest is theirs.
    pub fn screen(&self, planes: &[Plane], status: &str) -> Option<Screen> {
        let mut on: Vec<&Plane> = planes.iter().filter(|p| p.on && p.id != COPY).collect();
        on.retain(|p| !is_displaced(status, p.id));
        on.sort_by_key(|p| p.order);
        let layers: Vec<Layer> = on.into_iter().filter_map(|p| self.layer(p)).collect();
        let size = |name| {
            self.size(name, 0)
                .filter(|n| (SIZE_MIN..=SIZE_MAX).contains(n))
        };
        Some(Screen {
            w: size("frame_fmt0_hactive")?,
            h: size("frame_fmt0_vactive")?,
            layers,
            matrix: self.matrix().unwrap_or(BT709),
        })
    }

    fn layer(&self, plane: &Plane) -> Option<Layer> {
        let (part, i) = match plane.id {
            4 => ("video", 0),
            5 => ("gfx", 0),
            6 => ("gfx", 1),
            _ => return None,
        };
        let kind = match &*plane.format {
            "yuv420sp-8" => Kind::Video,
            "argb8888" => Kind::Clear,
            "xrgb8888" => Kind::Solid,
            _ => return None,
        };
        let get = |name: &str| self.size(&format!("{part}_{name}"), i);
        let stride = get("y_stride_stride")?;
        let start = |name| get(name).map(|n| n as u64 * 16);
        let near = |far: &u64| (1..=(stride * SIZE_MAX) as u64).contains(far);
        let colour = start("rd_u_u_addr_addr").zip(start("rd_y_y_addr_addr"));
        let colour = colour.and_then(|(u, y)| u.checked_sub(y)).filter(near);
        let mut layer = Layer {
            kind,
            at: plane.at,
            stride,
            colour: colour.unwrap_or((stride * plane.h) as u64),
            crop: (0, 0),
            size: (plane.w, plane.h),
            place: (
                get("offset_hoffset").unwrap_or(0),
                get("offset_voffset").unwrap_or(0),
            ),
            alpha: None,
        };
        if get("crop_en") == Some(1) {
            let crop = (get("crop_hoffset")?, get("crop_voffset")?);
            let left = (plane.w.checked_sub(crop.0)?, plane.h.checked_sub(crop.1)?);
            layer.crop = crop;
            layer.size = (
                get("crop_size_h")?.min(left.0),
                get("crop_size_v")?.min(left.1),
            );
        }
        if get("alg_global_alpha_en") == Some(1) {
            layer.alpha = Some(get("alg_alpha").unwrap_or(255).min(255) as u8);
        } else if kind != Kind::Clear {
            layer.alpha = Some(255);
        }
        layer.is_sound().then_some(layer)
    }

    fn matrix(&self) -> Option<Matrix> {
        let mut m = [0; 9];
        for (i, one) in m.iter_mut().enumerate() {
            let value = self.at(&format!("video_y2r_0_reg_csc_matrix{i}"), 0)?;
            // 13 bits with a sign
            *one = (if value >= 4096 { value - 8192 } else { value }) as i32;
        }
        let off = |i, or| {
            self.at(&format!("video_y2r_0_reg_csc_offs_in{i}"), 0)
                .map_or(or, |n| (n / 16) as i32)
        };
        Some(Matrix {
            m,
            off: (off(0, 16), off(1, 128)),
        })
    }
}

/// Another plane has its place, though it is on.
fn is_displaced(status: &str, id: u32) -> bool {
    let head = format!("plane {id} ");
    ours(status)
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with(&head))
        .any(|line| after(line, "order").is_some_and(|rest| rest.trim().starts_with("-1")))
}

/// The number of the program that has the video's layer, while that is on the panel. The outer `None`: the line is not there or not whole,
/// so it says nothing. The display writes its list for one reader into the text of another now and then: "offlin 0" for "order 0".
pub fn video_user(status: &str) -> Option<Option<u32>> {
    let head = format!("plane {VIDEO} ");
    let mut lines = ours(status).split_inclusive('\n');
    let line = lines.find_map(|line| line.trim_start().strip_prefix(&head))?;
    let said = line.strip_suffix('\n')?.split_once("video: ")?.1.trim();
    if said == "unused" {
        return Some(None);
    }
    let (place, user) = said.split_once(", used by pid ")?;
    let user: u32 = user.parse().ok()?;
    if place == "no frame" {
        return Some(None);
    }
    let order: i32 = place.strip_prefix("order ")?.trim_start().parse().ok()?;
    Some((order >= 0 && user > 0).then_some(user))
}

/// When this changes, the registers are read again.
pub fn shape(planes: &[Plane]) -> Vec<(u32, bool, usize, usize, String)> {
    planes
        .iter()
        .map(|p| (p.id, p.on, p.w, p.h, p.format.clone()))
        .collect()
}

#[cfg(test)]
#[path = "display_tests.rs"]
pub mod tests;
