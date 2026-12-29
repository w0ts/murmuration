//! Where the picture goes. On the goggles that is [`crate::bridge::Bridge`]; tests have their own.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

/// The goggles' panel, and the largest picture a phone may send.
pub const PANEL: Size = Size {
    width: 1920,
    height: 1080,
};

#[derive(Debug, PartialEq)]
pub enum Over {
    /// The user pressed Back.
    User,
    Broken(String),
}

pub trait Display: Send + Sync {
    /// Takes the screen. An earlier [`Picture`] is gone by then. `over`: nobody wants it any more; then it ends soon.
    fn open(&self, size: Size, over: &dyn Fn() -> bool) -> Result<Box<dyn Picture>, Over>;
    /// The plugin ends: from now on giving the screen back may take 3 s at most.
    fn hurry(&self) {}
}

/// The screen, until this is dropped.
pub trait Picture: Send {
    /// One picture of an H.264 stream, with start codes. `key`: it needs no other one.
    fn show(&mut self, picture: &[u8], key: bool) -> Result<(), Over>;
    /// There was no new one for a second: the phone's screen stands still.
    fn still(&mut self) -> Result<(), Over>;
}
