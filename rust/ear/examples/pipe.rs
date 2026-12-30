//! The ear alone, for the listener's tests (not in this source): `pipe --ear <file> <boot> <run>`, as Home is started for it
use std::path::Path;

fn main() -> std::io::Result<()> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    match &words[..] {
        [ear, file, boot, run] if ear == "--ear" => home_ear::hear::run(std::io::stdin().lock(), Path::new(file), boot, run),
        _ => Err(std::io::Error::other("--ear <file> <boot> <run>")),
    }
}
