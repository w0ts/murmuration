//! All that is on the panel, for who makes a video of it: where the video lies, and which pages lie over it. The lists are asked often, the
//! controller's registers only when a layer has another shape, and now and then.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::display::{copy, drawn_over, planes, shape, Kind, Layer, Plane, Registers, VIDEO};
use crate::text;
use crate::video::Lines;

const REGISTERS_FOR: Duration = Duration::from_secs(1);

/// A page of Home's or DJI's: four bytes a point, blue, green, red and opacity.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub at: u64,
    pub stride: usize,
    pub crop: (usize, usize),
    pub size: (usize, usize),
    pub place: (usize, usize),
    /// `None`: each point's own.
    pub alpha: Option<u8>,
}

/// The panel at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Whole {
    pub size: (usize, usize),
    /// DJI's service makes its own video: it takes the controller's finished pictures for it.
    pub is_taken: bool,
    /// The video's layer, below all others: where its picture begins, and how it lies there.
    pub video: Option<(u64, Lines)>,
    /// Pictures of the video since it began.
    pub count: Option<u64>,
    /// The lowest first.
    pub over: Vec<Page>,
    /// Another text when one of the pages was drawn.
    pub drawn: String,
}

/// Whether the front cameras are on the panel and DJI's service makes no video meanwhile. `None`: the display does not say it.
pub fn is_camera_alone(root: &Path) -> Option<bool> {
    let all = planes(&text::whole(&root.join("proc/display/plane")).ok()?);
    let video = all.iter().find(|p| p.id == VIDEO)?;
    Some(copy(&all).is_none() && video.is_shown())
}

pub struct Look {
    proc: PathBuf,
    registers: Registers,
    status: String,
    shape: Vec<(u32, bool, usize, usize, String)>,
    at: Option<Instant>,
}

impl Look {
    /// `root`: `/` on the goggles.
    pub fn new(root: &Path) -> Self {
        Look {
            proc: root.join("proc/display"),
            registers: Registers::default(),
            status: String::new(),
            shape: vec![],
            at: None,
        }
    }

    /// `None`: it cannot be told how the layers lie, or one lies under the video.
    pub fn look(&mut self) -> io::Result<Option<Whole>> {
        let list = text::whole(&self.proc.join("plane"))?;
        let all = planes(&list);
        let new = shape(&all);
        if new != self.shape || self.at.is_none_or(|at| at.elapsed() > REGISTERS_FOR) {
            self.registers = Registers::read(&text::whole(&self.proc.join("regcfg"))?);
            // not every version has it
            self.status = text::whole(&self.proc.join("status")).unwrap_or_default();
            (self.shape, self.at) = (new, Some(Instant::now()));
        }
        Ok(self.whole(&list, &all))
    }

    fn whole(&self, list: &str, all: &[Plane]) -> Option<Whole> {
        let screen = self.registers.screen(all, &self.status)?;
        let size = (screen.w, screen.h);
        let is_usual = screen.matrix == crate::display::BT709;
        let (under, over) = screen.apart()?;
        let video = under.layers.first().map(|l| (l.at, lines(l, is_usual)));
        Some(Whole {
            size,
            is_taken: copy(all).is_some(),
            video,
            count: all.iter().find(|p| p.id == VIDEO).and_then(|p| p.count),
            over: over.layers.iter().map(page).collect(),
            drawn: drawn_over(list),
        })
    }
}

fn lines(l: &Layer, is_usual: bool) -> Lines {
    let rows = (l.crop.1 + l.size.1).next_multiple_of(2);
    Lines {
        stride: l.stride,
        colour: l.colour,
        crop: l.crop,
        size: l.size,
        place: l.place,
        bytes: l.colour as usize + l.stride * rows / 2,
        is_usual,
    }
}

fn page(l: &Layer) -> Page {
    debug_assert!(l.kind != Kind::Video);
    Page {
        at: l.at,
        stride: l.stride,
        crop: l.crop,
        size: l.size,
        place: l.place,
        alpha: l.alpha,
    }
}

#[cfg(test)]
#[path = "whole_tests.rs"]
mod tests;
