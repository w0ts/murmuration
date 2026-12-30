//! Is it the libavcodec that edge/src/soft.rs was written for? It has no build id, and its avcodec_version() ends the program,
//! so the whole file counts: its length and its FNV-1a sum.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::text::log;

struct Library {
    firmware: &'static str,
    bytes: u64,
    sum: u64,
}

/// Another one only after its disassembly was read
const KNOWN: [Library; 1] = [Library { firmware: "01.00.1600", bytes: 2_380_608, sum: 0xfcdd_729e_38a6_8ac6 }];
const PART: usize = 65_536;

#[cfg(target_os = "android")]
fn is_the_tests(_sum: u64) -> bool {
    false
}

/// The tests' stand-in
#[cfg(not(target_os = "android"))]
fn is_the_tests(sum: u64) -> bool {
    std::env::var("PLAYER_AVCODEC_SUM").is_ok_and(|test| u64::from_str_radix(&test, 16) == Ok(sum))
}

/// Else the log says why
pub fn is_known(library: &Path) -> bool {
    let name = library.display();
    let Ok(mut file) = File::open(library) else {
        log(&format!("picture: no {name} on these goggles"));
        return false;
    };
    let (mut part, mut bytes, mut sum) = (vec![0; PART], 0u64, 0xcbf2_9ce4_8422_2325u64);
    loop {
        match file.read(&mut part) {
            Ok(0) => break,
            Ok(n) => {
                bytes += n as u64;
                sum = part[..n].iter().fold(sum, |sum, b| (sum ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3));
            }
            Err(why) if why.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => {
                log(&format!("picture: {name} cannot be read"));
                return false;
            }
        }
    }
    if KNOWN.iter().any(|k| (k.bytes, k.sum) == (bytes, sum)) || is_the_tests(sum) {
        return true;
    }
    let firmware = KNOWN[0].firmware;
    log(&format!("picture: {name} is not the one of firmware {firmware} ({bytes} bytes, sum {sum:016x}): not used"));
    false
}
