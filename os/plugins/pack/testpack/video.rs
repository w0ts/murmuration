//! DJI's video service, made up: a small key frame, or a small picture, every 5 ms.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::thread::{sleep, JoinHandle};
use std::time::Duration;

use tg_sys::mdc::{Buffer, Channel, Kind, Media, Memory, Picture, Receive, Service, What};

const PAUSE: Duration = Duration::from_millis(5);
const SIDE: u32 = 16;
const PARAMETERS: [u8; 8] = [0, 0, 0, 1, 0x67, 1, 2, 3];

const NOTHING: u8 = 0;
const ENCODED: u8 = 1;
const PICTURE: u8 = 2;
const OVER: u8 = 3;

pub struct Video;

struct Playing {
    what: Arc<AtomicU8>,
    thread: Option<JoinHandle<()>>,
}

impl Media for Video {
    fn connect(&self, to: Arc<dyn Receive>) -> Result<Box<dyn Service>, String> {
        let what = Arc::new(AtomicU8::new(NOTHING));
        let now = what.clone();
        let play = move || loop {
            match now.load(Ordering::Relaxed) {
                ENCODED => to.came(&Frame(Kind::Encoded)),
                PICTURE => to.came(&Frame(Kind::Picture)),
                OVER => return,
                _ => {}
            }
            sleep(PAUSE);
        };
        Ok(Box::new(Playing {
            what,
            thread: Some(std::thread::spawn(play)),
        }))
    }
}

impl Service for Playing {
    fn receive(&mut self, channel: &Channel) -> Result<(), String> {
        let what = if channel.kind == Kind::Encoded {
            ENCODED
        } else {
            PICTURE
        };
        self.what.store(what, Ordering::Relaxed);
        Ok(())
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        self.what.store(OVER, Ordering::Relaxed);
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("the video crashed");
        }
    }
}

struct Frame(Kind);

impl Buffer for Frame {
    fn what(&self) -> What {
        let len = PARAMETERS.len() as u32;
        match self.0 {
            Kind::Encoded => What::Encoded {
                len,
                extra_at: len,
                extra_len: len,
            },
            Kind::Picture => What::Picture(Picture {
                format: 2,
                width: SIDE,
                height: SIDE,
                stride: SIDE,
                uv_stride: SIDE,
                uv_at: SIDE * SIDE,
            }),
        }
    }
    fn open(&self, read: &mut dyn FnMut(&dyn Memory)) -> bool {
        read(&Repeated);
        true
    }
}

/// The parameters, again and again.
struct Repeated;

impl Memory for Repeated {
    fn read(&self, at: usize, into: &mut [u8]) -> bool {
        for (i, byte) in into.iter_mut().enumerate() {
            *byte = PARAMETERS[(at + i) % PARAMETERS.len()];
        }
        true
    }
}
