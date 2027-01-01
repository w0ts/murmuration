//! One question to a time server and its answer (RFC 4330). The request says nothing about the goggles: 40 empty bytes and 8 random
//! ones, which the answer has to repeat.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use crate::lease::now;
use crate::run::{Done, Stop};

const PACKET: usize = 48;
/// Version 4, a client.
const FIRST: u8 = 4 << 3 | 3;
const SERVER: u8 = 4;
const LONGEST: Duration = Duration::from_secs(3);
/// Between two looks whether it was stopped.
const LOOK: Duration = Duration::from_millis(100);
/// From 1900, where NTP begins, to 1970.
const TO_UNIX_S: i64 = 2_208_988_800;
/// 2026-12-28. No time before this program was written can be right. NTP's seconds begin again in 2036: one before is after that.
const FIRST_S: i64 = 1_798_416_000;
const LAST_S: i64 = FIRST_S + 10 * 366 * 86_400;

/// Milliseconds since 1970, and when that was, in milliseconds since power-on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Time {
    pub utc: i64,
    pub at: i64,
}

impl Time {
    /// How far the two are from each other, whenever each was asked.
    pub fn apart(self, other: Time) -> i64 {
        ((self.utc - self.at) - (other.utc - other.at)).abs()
    }
}

/// The inner `Err`: why it has none, for the log. `None` in it: nobody answered.
pub fn ask(server: SocketAddrV4, stop: &Stop) -> Done<Result<Time, Option<String>>> {
    let (socket, mark) = match open(server) {
        Ok(open) => open,
        // such as "no way there"
        Err(e) => {
            eprintln!("the time server: {e}");
            return Ok(Err(None));
        }
    };
    let sent = ms();
    if socket.send(&request(mark)).is_err() {
        return Ok(Err(None));
    }
    let end = Instant::now() + LONGEST;
    let mut answer = [0; 128];
    while Instant::now() < end {
        stop.check()?;
        match socket.recv(&mut answer) {
            Ok(n) => {
                let at = ms();
                let utc = read(&answer[..n], mark, at - sent);
                return Ok(utc.map(|utc| Time { utc, at }).map_err(|e| Some(e.into())));
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            // such as "no way there"
            Err(_) => return Ok(Err(None)),
        }
    }
    Ok(Err(None))
}

/// Connected: the system drops what comes from another address.
fn open(server: SocketAddrV4) -> std::io::Result<(UdpSocket, [u8; 8])> {
    let mut mark = [0; 8];
    File::open("/dev/urandom")?.read_exact(&mut mark)?;
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_read_timeout(Some(LOOK))?;
    socket.connect(server)?;
    Ok((socket, mark))
}

fn ms() -> i64 {
    i64::try_from(now().as_millis()).unwrap_or(i64::MAX)
}

fn request(mark: [u8; 8]) -> [u8; PACKET] {
    let mut all = [0; PACKET];
    all[0] = FIRST;
    all[40..].copy_from_slice(&mark);
    all
}

/// The time as the answer came. `took`: from the request to the answer, in milliseconds.
fn read(answer: &[u8], mark: [u8; 8], took: i64) -> Result<i64, &'static str> {
    let part = |from: usize| -> Option<[u8; 8]> { answer.get(from..from + 8)?.try_into().ok() };
    let (Some(repeated), Some(received), Some(sent)) = (part(24), part(32), part(40)) else {
        return Err("too short");
    };
    if answer[0] & 7 != SERVER {
        return Err("not an answer");
    }
    if repeated != mark {
        return Err("not the answer to this request");
    }
    // 3: its clock was never set. 0: it wants no more questions
    if answer[0] >> 6 == 3 || !(1..=15).contains(&answer[1]) || sent == [0; 8] {
        return Err("the server has no time");
    }
    let (received, sent) = (stamp(received), stamp(sent));
    if sent >= LAST_S * 1000 {
        return Err("years off");
    }
    let held = Some(sent - received).filter(|held| (0..took).contains(held));
    Ok(sent + (took - held.unwrap_or(0)) / 2)
}

/// Milliseconds since 1970.
fn stamp(all: [u8; 8]) -> i64 {
    let both = u64::from_be_bytes(all);
    let (seconds, part) = (both >> 32, both & u64::from(u32::MAX));
    let seconds = i64::try_from(seconds).unwrap_or(0) - TO_UNIX_S;
    let again = if seconds < FIRST_S { 1 << 32 } else { 0 };
    (seconds + again) * 1000 + i64::try_from(part * 1000 >> 32).unwrap_or(0)
}

#[cfg(test)]
pub mod testing {
    use super::*;

    /// What a server answers at `utc`, in milliseconds.
    pub fn answer(request: &[u8], utc: i64) -> [u8; PACKET] {
        let seconds = u64::try_from((utc / 1000 + TO_UNIX_S) % (1 << 32)).unwrap();
        let part = u64::try_from(utc % 1000).unwrap() * (1 << 32) / 1000 + 1;
        let time = (seconds << 32 | part).to_be_bytes();
        let mut all = [0; PACKET];
        (all[0], all[1]) = (4 << 3 | SERVER, 3);
        all[24..32].copy_from_slice(&request[40..48]);
        all[32..40].copy_from_slice(&time);
        all[40..].copy_from_slice(&time);
        all
    }
}

#[cfg(test)]
mod tests {
    use super::testing::answer;
    use super::*;

    const MARK: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
    const NOW: i64 = 1_800_000_000_250;

    fn changed(at: usize, to: u8) -> Result<i64, &'static str> {
        let mut all = answer(&request(MARK), NOW);
        all[at] = to;
        read(&all, MARK, 0)
    }

    #[test]
    fn a_request_says_nothing_about_the_goggles() {
        let all = request(MARK);
        assert_eq!((all[0], &all[40..]), (0x23, &MARK[..]));
        assert!(all[1..40].iter().all(|b| *b == 0));
    }

    #[test]
    fn half_of_the_way_is_added() {
        let good = answer(&request(MARK), NOW);
        assert_eq!(read(&good, MARK, 0), Ok(NOW));
        assert_eq!(read(&good, MARK, 80), Ok(NOW + 40));
    }

    #[test]
    fn a_wrong_answer_is_no_time() {
        let good = answer(&request(MARK), NOW);
        assert_eq!(read(&good[..47], MARK, 0), Err("too short"));
        assert_eq!(read(&[], MARK, 0), Err("too short"));
        assert_eq!(
            read(&good, [0; 8], 0),
            Err("not the answer to this request")
        );
        assert_eq!(changed(0, 0x23), Err("not an answer"));
        assert_eq!(changed(0, 0xe4), Err("the server has no time"));
        for stratum in [0, 16, 255] {
            assert_eq!(changed(1, stratum), Err("the server has no time"));
        }
        let mut none = good;
        none[40..].fill(0);
        assert_eq!(read(&none, MARK, 0), Err("the server has no time"));
    }

    #[test]
    fn years_off_is_no_time() {
        let at = |seconds: i64| read(&answer(&request(MARK), seconds * 1000), MARK, 0);
        assert_eq!(at(FIRST_S), Ok(FIRST_S * 1000));
        assert_eq!(at(LAST_S - 1), Ok((LAST_S - 1) * 1000), "after 2036");
        for wrong in [LAST_S, FIRST_S - 1, 1_600_000_000, 0] {
            assert_eq!(at(wrong), Err("years off"), "{wrong}");
        }
    }
}
