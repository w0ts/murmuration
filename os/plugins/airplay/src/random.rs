//! The system's random numbers.

use std::fs::File;
use std::io::{self, Read};

pub fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut all = [0; N];
    File::open("/dev/urandom")?.read_exact(&mut all)?;
    Ok(all)
}

/// Four digits, each code as likely as the others.
pub fn code() -> io::Result<String> {
    loop {
        let n = u16::from_be_bytes(random()?);
        if n < 60_000 {
            return Ok(format!("{:04}", n % 10_000));
        }
    }
}
