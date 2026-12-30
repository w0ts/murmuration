//! Where the player's pictures come from. A source gives the next encoded picture with its time, and can jump. The player
//! knows nothing else of a recording.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    H265,
}

/// 300 years: a damaged file may say more. A time can still be made 400 times as long
pub const LONGEST_US: i64 = 10_000_000_000_000_000;

/// What a recording is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct About {
    pub codec: Codec,
    /// As it is shown
    pub w: i32,
    pub h: i32,
    /// The shape of one of its pixels; 0: square
    pub wide: i32,
    pub high: i32,
    /// As the decoder writes it: at least that
    pub coded_w: i32,
    pub coded_h: i32,
    /// Pictures are not stored in the order they are shown in
    pub reorders: bool,
    /// The length
    pub us: i64,
    /// From one picture to the next, on the whole
    pub frame_us: i64,
}

/// One whole encoded picture with start codes (Annex B); a key picture has its parameter sets before it
#[derive(Debug, Default)]
pub struct Picture {
    pub data: Box<[u8]>,
    pub len: usize,
    /// When it is shown; the first picture of the recording is 0
    pub us: i64,
    /// No picture from here on is shown before that
    pub decode_us: i64,
    pub key: bool,
}

impl Picture {
    /// With room for so many bytes. They cost no memory before they are used
    pub fn new(room: usize) -> Self {
        Self { data: vec![0; room].into(), ..Self::default() }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.data[..self.len]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Picture,
    End,
    /// This one and all after it cannot be read
    Bad,
}

pub trait Source {
    fn about(&self) -> &About;
    /// In the order they are decoded in
    fn next(&mut self, into: &mut Picture) -> Next;
    /// The next one is the key picture at or before that time. Whether it can
    fn jump(&mut self, us: i64) -> bool;
}
