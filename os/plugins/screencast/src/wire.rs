//! What goes between the goggles and the PC, unchanged from the original: records of a length (u32, without itself), a tag
//! of 4 letters, and what belongs to it. Numbers are big-endian.
//!
//! The PC sends:
//! - `HELO` version, nonce, format, scale, frames a second (all u32; 0: our default)
//! - `PING` its time (u64)
//! - `QUIT`
//!
//! The goggles send:
//! - `INFO` version, the nonce of that HELO, width, height, frames a second, format (all u32)
//! - `FRAM` when the frame came (u64), its number (u32), the frame
//! - `PONG` the PC's time, ours (u64)
//! - `STAT` once a second, see [`Tally`]
//! - `DONE` why it ends (text)
//!
//! Both sides skip what comes before their first record: HELO here, INFO with its nonce there. What an earlier PC left in
//! the cable may be a HELO too, so a later one can follow, see `session`.

use crate::source::Counters;

pub const VERSION: u32 = 5;
pub const HELLO: [u8; 8] = *b"\0\0\0\x18HELO";
pub const HELLO_BODY: usize = 20;
/// The PC's records are short.
pub const BODY_MAX: usize = 64;
const SECOND: u64 = 1_000_000;

const SCREEN: (u32, u32) = (1920, 1080);
const LIVEVIEW_FPS: u32 = 60;
/// The drone view, from our own encoder.
pub const FEED: (u32, u32) = (960, 536);
const FEED_FPS: u32 = 30;
const DRONE_SCALE: u32 = 2;
const DRONE_FPS: u32 = 30;
const FPS_MAX: u32 = 30;
/// Raw pictures are large: over the network only the smallest.
pub const NETWORK_SCALE: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    H264 = 1,
    Nv12 = 2,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::H264 => "H.264",
            Format::Nv12 => "NV12",
        }
    }
}

/// What a PC asked for, with our defaults filled in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Want {
    pub format: Format,
    pub scale: u32,
    pub fps: u32,
}

impl Want {
    /// Before the first frame shows the real size.
    pub fn size(&self) -> (u32, u32) {
        (SCREEN.0 / self.scale, SCREEN.1 / self.scale)
    }
}

pub struct Hello {
    pub nonce: u32,
    format: u32,
    /// `Err`: what the PC gets to read.
    pub want: Result<Want, String>,
    asked_scale: u32,
    asked_fps: u32,
}

impl Hello {
    pub fn read(body: &[u8; HELLO_BODY]) -> Self {
        let [version, nonce, format, asked_scale, asked_fps] =
            [0, 4, 8, 12, 16].map(|at| u32_at(body, at));
        let format = if format == 0 {
            Format::H264 as u32
        } else {
            format
        };
        let mut hello = Hello {
            nonce,
            format,
            want: Err(String::new()),
            asked_scale,
            asked_fps,
        };
        hello.want = hello.check(version);
        hello
    }

    fn check(&self, version: u32) -> Result<Want, String> {
        let (scale, fps) = (self.asked_scale, self.asked_fps);
        if version != VERSION {
            return Err(format!("Version mismatch: PC {version}, goggles {VERSION}"));
        }
        if self.format == Format::H264 as u32 {
            if scale != 0 || fps != 0 {
                return Err(
                    "The liveview has the size and rate of the goggles: scale and fps must be 0"
                        .into(),
                );
            }
            return Ok(Want {
                format: Format::H264,
                scale: 1,
                fps: LIVEVIEW_FPS,
            });
        }
        if self.format != Format::Nv12 as u32 || ![0, 1, 2, 4].contains(&scale) || fps > FPS_MAX {
            return Err(format!(
                "Not possible: format {}, scale {scale}, {fps} fps",
                self.format
            ));
        }
        let or = |asked, default| if asked == 0 { default } else { asked };
        Ok(Want {
            format: Format::Nv12,
            scale: or(scale, DRONE_SCALE),
            fps: or(fps, DRONE_FPS),
        })
    }

    /// The INFO of a request that is turned down has numbers too.
    pub fn info(&self, size: Option<(u32, u32)>) -> Vec<u8> {
        let live = self.format == Format::H264 as u32;
        let or = |asked: u32, default| if asked == 0 { default } else { asked };
        let scale = if live {
            1
        } else {
            or(self.asked_scale, DRONE_SCALE)
        };
        // a recording plays as fast as it says here
        let fps = match (live, size) {
            (true, Some(FEED)) => FEED_FPS,
            (true, _) => LIVEVIEW_FPS,
            _ => or(self.asked_fps, DRONE_FPS),
        };
        let (width, height) = size.unwrap_or((SCREEN.0 / scale, SCREEN.1 / scale));
        numbers(&[VERSION, self.nonce, width, height, fps, self.format])
    }
}

pub fn numbers(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|n| n.to_be_bytes()).collect()
}

pub fn u32_at(bytes: &[u8], at: usize) -> u32 {
    bytes[at..at + 4]
        .iter()
        .fold(0, |n, byte| (n << 8) | u32::from(*byte))
}

/// Ready to send; `more` follows it on its own, so a frame is not copied once more.
pub fn record(tag: &[u8; 4], body: &[u8], more: usize) -> Vec<u8> {
    let len = (tag.len() + body.len() + more) as u32;
    [&len.to_be_bytes()[..], tag, body].concat()
}

/// What one second sent.
pub struct Tally {
    from: Counters,
    frames: u32,
    bytes: u32,
    smallest: u32,
    largest: u32,
    keys: u32,
    delay: u64,
    longest_write: u64,
}

impl Tally {
    pub fn new(from: Counters) -> Self {
        Tally {
            from,
            frames: 0,
            bytes: 0,
            smallest: 0,
            largest: 0,
            keys: 0,
            delay: 0,
            longest_write: 0,
        }
    }

    /// `delay`: from when it came until it was written.
    pub fn sent(&mut self, bytes: usize, key: bool, delay: u64, write: u64) {
        let bytes = bytes as u32;
        self.smallest = if self.frames == 0 {
            bytes
        } else {
            self.smallest.min(bytes)
        };
        self.largest = self.largest.max(bytes);
        self.frames += 1;
        self.bytes = self.bytes.wrapping_add(bytes);
        self.keys += u32::from(key);
        self.delay += delay;
        self.longest_write = self.longest_write.max(write);
    }

    /// The body of STAT, once a second. The second ends when the source's counters were read: a frame after that is in the
    /// next one.
    pub fn finish(&mut self, now: Counters) -> Option<Vec<u8>> {
        let took = now.at - self.from.at;
        if took < SECOND {
            return None;
        }
        let mean = self.delay / u64::from(self.frames.max(1));
        let mut body = now.at.to_be_bytes().to_vec();
        body.extend(numbers(&[
            (took / 1000) as u32,
            (now.came - self.from.came) as u32,
            self.frames,
            (now.dropped - self.from.dropped) as u32,
            now.waiting,
            self.bytes,
            self.smallest,
            self.largest,
            self.keys,
            mean as u32,
            self.longest_write as u32,
        ]));
        *self = Tally::new(now);
        Some(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(all: [u32; 5]) -> Hello {
        Hello::read(numbers(&all).as_slice().try_into().unwrap())
    }

    #[test]
    fn zero_leaves_it_to_the_goggles() {
        let live = Want {
            format: Format::H264,
            scale: 1,
            fps: 60,
        };
        assert_eq!(hello([5, 9, 0, 0, 0]).want, Ok(live));
        assert_eq!(hello([5, 9, 1, 0, 0]).want, Ok(live));
        assert_eq!(
            hello([5, 9, 2, 0, 0]).want,
            Ok(Want {
                format: Format::Nv12,
                scale: 2,
                fps: 30
            })
        );
        assert_eq!(
            hello([5, 9, 2, 4, 10]).want,
            Ok(Want {
                format: Format::Nv12,
                scale: 4,
                fps: 10
            })
        );
    }

    #[test]
    fn what_cannot_be_is_turned_down_with_a_reason() {
        for (all, why) in [
            ([4, 9, 1, 0, 0], "PC 4,"),
            ([5, 9, 0, 2, 10], "scale and fps must be 0"),
            ([5, 9, 3, 0, 0], "format 3"),
            ([5, 9, 2, 3, 0], "scale 3"),
            ([5, 9, 2, 2, 31], "31 fps"),
        ] {
            assert!(hello(all).want.unwrap_err().contains(why), "{all:?}");
        }
    }

    #[test]
    fn info_has_the_real_size_once_it_is_known() {
        assert_eq!(
            hello([5, 9, 2, 0, 0]).info(None),
            numbers(&[5, 9, 960, 540, 30, 2])
        );
        assert_eq!(
            hello([5, 9, 2, 2, 10]).info(Some((720, 540))),
            numbers(&[5, 9, 720, 540, 10, 2])
        );
        assert_eq!(
            hello([5, 9, 0, 0, 0]).info(None),
            numbers(&[5, 9, 1920, 1080, 60, 1])
        );
    }

    #[test]
    fn a_record_counts_what_follows_it() {
        assert_eq!(record(b"FRAM", &[1, 2], 10), b"\0\0\0\x10FRAM\x01\x02");
    }

    #[test]
    fn the_tally_is_of_one_second() {
        let from = Counters {
            came: 10,
            dropped: 1,
            waiting: 0,
            at: 5_000_000,
        };
        let mut tally = Tally::new(from);
        tally.sent(300, true, 2000, 900);
        tally.sent(100, false, 4000, 100);
        assert_eq!(
            tally.finish(Counters {
                at: 5_999_999,
                ..from
            }),
            None
        );
        let body = tally
            .finish(Counters {
                came: 14,
                dropped: 3,
                waiting: 1,
                at: 6_500_000,
            })
            .unwrap();
        let expected = [0, 6_500_000, 1500, 4, 2, 2, 1, 400, 100, 300, 1, 3000, 900];
        assert_eq!(body, numbers(&expected));
        let next = tally
            .finish(Counters {
                came: 14,
                dropped: 3,
                waiting: 0,
                at: 7_500_000,
            })
            .unwrap();
        assert_eq!(
            next,
            numbers(&[0, 7_500_000, 1000, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
        );
        assert_eq!(next.len(), 52);
    }
}
