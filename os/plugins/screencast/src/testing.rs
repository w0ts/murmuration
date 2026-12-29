//! DJI's video service, made up.

use tg_sys::mdc::{Buffer, Memory, Picture, What};

pub struct Fake {
    pub what: What,
    pub memory: Vec<u8>,
    pub reachable: bool,
}

impl Buffer for Fake {
    fn what(&self) -> What {
        self.what
    }
    fn open(&self, read: &mut dyn FnMut(&dyn Memory)) -> bool {
        if self.reachable {
            read(&Bytes(&self.memory));
        }
        self.reachable
    }
}

struct Bytes<'a>(&'a [u8]);

impl Memory for Bytes<'_> {
    fn read(&self, at: usize, into: &mut [u8]) -> bool {
        let part = at
            .checked_add(into.len())
            .and_then(|end| self.0.get(at..end));
        part.map(|part| into.copy_from_slice(part)).is_some()
    }
}

/// An H.264 frame; a key frame has its parameters behind it.
pub fn unit(data: &[u8], key: bool) -> Fake {
    let extra: &[u8] = if key {
        &[0, 0, 0, 1, 0x67, 1, 2, 3]
    } else {
        &[]
    };
    let len = data.len() as u32;
    let what = What::Encoded {
        len,
        extra_at: len,
        extra_len: extra.len() as u32,
    };
    Fake {
        what,
        memory: [data, extra].concat(),
        reachable: true,
    }
}

/// Brightness: row * 16 + column. Colours: 100 + row * 16 + column. Around them: 255.
pub fn picture(width: u32, height: u32) -> Fake {
    let stride = width + 3;
    let uv_at = stride * height + 5;
    let mut memory = vec![255; (uv_at + stride * height / 2) as usize];
    for y in 0..height {
        for x in 0..width {
            memory[(y * stride + x) as usize] = (y * 16 + x) as u8;
            if y < height / 2 {
                memory[(uv_at + y * stride + x) as usize] = (100 + y * 16 + x) as u8;
            }
        }
    }
    let what = What::Picture(Picture {
        format: 2,
        width,
        height,
        stride,
        uv_stride: stride,
        uv_at,
    });
    Fake {
        what,
        memory,
        reachable: true,
    }
}
