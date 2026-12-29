//! The list of shares, for a client that knows only the address: a few calls of Windows' "srvsvc" through a pipe
//! (MS-SRVS 3.1.4, wrapped as C706 and MS-RPCE say). One message at a time, whole in one piece.

use crate::bytes::{byte, int, len16, len32, part, short, text, utf16, Out};

/// The pipe's name.
pub const NAME: &str = "srvsvc";
/// A piece on the way is not longer (C706 12.6.3.1 asks for 1432 at least).
pub const PIECE_MAX: usize = 4280;
const HEAD: usize = 16;
const CONTEXTS_MAX: u8 = 8;
const WHOLE: u8 = 3;
const HAS_OBJECT: u8 = 0x80;

const REQUEST: u8 = 0;
const RESPONSE: u8 = 2;
const FAULT: u8 = 3;
const BIND: u8 = 11;
const BOUND: u8 = 12;
const ALTER: u8 = 14;
const ALTERED: u8 = 15;

/// Interfaces and ways to write, with their versions.
const SRVSVC: [u8; 20] = [
    0xc8, 0x4f, 0x32, 0x4b, 0x70, 0x16, 0xd3, 0x01, 0x12, 0x78, 0x5a, 0x47, 0xbf, 0x6e, 0xe1, 0x88,
    3, 0, 0, 0,
];
const NDR: [u8; 20] = [
    0x04, 0x5d, 0x88, 0x8a, 0xeb, 0x1c, 0xc9, 0x11, 0x9f, 0xe8, 0x08, 0x00, 0x2b, 0x10, 0x48, 0x60,
    2, 0, 0, 0,
];
/// Not a way to write, but a question which extras we know (MS-RPCE 3.3.1.5.3).
const EXTRAS: [u8; 8] = [0x2c, 0x1c, 0xb7, 0x6c, 0x12, 0x98, 0x40, 0x45];

const LIST_SHARES: u16 = 15;
const ONE_SHARE: u16 = 16;
const THE_SERVER: u16 = 21;

const NO_SUCH_CALL: u32 = 0x1c01_0002;
const BROKEN: u32 = 0x6f7;
const NOT_HERE: u32 = 2310;
const NO_SUCH_LEVEL: u32 = 124;

const DISK: u32 = 0;
const PIPES: u32 = 0x8000_0003;

struct Share {
    name: &'static str,
    kind: u32,
    note: &'static str,
}
const SHARES: [Share; 2] = [
    Share {
        name: crate::SHARE,
        kind: DISK,
        note: "Recordings",
    },
    Share {
        name: "IPC$",
        kind: PIPES,
        note: "",
    },
];

/// `None`: not a message of this kind, the pipe breaks.
pub fn answer(message: &[u8], host: &str) -> Option<Vec<u8>> {
    // version 5.0, and numbers with the lowest byte first
    if part(message, 0, 2)? != [5, 0] || part(message, 4, 4)? != [0x10, 0, 0, 0] {
        return None;
    }
    let (kind, flags, call) = (byte(message, 2)?, byte(message, 3)?, int(message, 12)?);
    let whole = usize::from(short(message, 8)?) == message.len() && flags & WHOLE == WHOLE;
    // nobody signs here: SMB does it already
    if !whole || short(message, 10)? != 0 {
        return None;
    }
    match kind {
        BIND => bind(message, BOUND, call),
        ALTER => bind(message, ALTERED, call),
        REQUEST => {
            let at = if flags & HAS_OBJECT != 0 { 40 } else { 24 };
            let context = short(message, 20)?;
            let (kind, body) = match called(short(message, 22)?, message.get(at..)?, host) {
                Ok(body) => (RESPONSE, body),
                Err(why) => (FAULT, Out::default().int(why).int(0).0),
            };
            let head = Out::default().int(len32(&body)).short(context).short(0);
            Some(wrap(kind, call, &head.put(&body).0))
        }
        _ => None,
    }
}

fn wrap(kind: u8, call: u32, body: &[u8]) -> Vec<u8> {
    let long = len16(body) + HEAD as u16;
    let head = Out::default().put(&[5, 0, kind, WHOLE, 0x10, 0, 0, 0]);
    head.short(long).short(0).int(call).put(body).0
}

fn bind(message: &[u8], kind: u8, call: u32) -> Option<Vec<u8>> {
    let count = byte(message, 24).filter(|c| (1..=CONTEXTS_MAX).contains(c))?;
    let mut at = 28;
    let mut results = Out::default().put(&[count, 0, 0, 0]);
    for _ in 0..count {
        let ways = usize::from(byte(message, at + 2)?);
        let ours = part(message, at + 4, 20)? == SRVSVC;
        let (offered, _) = part(message, at + 24, 20 * ways)?.as_chunks::<20>();
        results = if offered.iter().any(|way| way.starts_with(&EXTRAS)) {
            // understood, and none of them
            results.short(3).short(0).zeros(20)
        } else if ours && offered.contains(&NDR) {
            results.short(0).short(0).put(&NDR)
        } else {
            results.short(2).short(if ours { 2 } else { 1 }).zeros(20)
        };
        at += 24 + 20 * ways;
    }
    let pipe: &[u8] = if kind == BOUND {
        b"\\PIPE\\srvsvc\0"
    } else {
        b""
    };
    let long = PIECE_MAX as u16;
    let mut body = Out::default()
        .short(long)
        .short(long)
        .int(1)
        .short(len16(pipe))
        .put(pipe);
    body = body.pad();
    Some(wrap(kind, call, &body.put(&results.0).0))
}

impl Out {
    /// To the next number of four bytes, counted from the start: every head before is as long as some of them.
    fn pad(self) -> Self {
        let more = self.0.len().next_multiple_of(4) - self.0.len();
        self.zeros(more)
    }
    /// Not the address of anything: only not 0.
    fn there(self) -> Self {
        self.int(0x2_0000)
    }
    fn string(self, text: &str) -> Self {
        let units = utf16(text);
        let count = len32(&units) / 2 + 1;
        self.int(count).int(0).int(count).put(&units).short(0).pad()
    }
    fn entry(self, level: u32, share: &Share) -> Self {
        let name = self.there();
        match level {
            0 => name,
            1 => name.int(share.kind).there(),
            _ => name.int(share.kind).there().int(0),
        }
    }
    fn entry_texts(self, level: u32, share: &Share) -> Self {
        let name = self.string(share.name);
        if level == 0 {
            name
        } else {
            name.string(share.note)
        }
    }
}

/// What a call brings with it.
struct Given<'a> {
    all: &'a [u8],
    at: usize,
}

impl Given<'_> {
    fn number(&mut self) -> Option<u32> {
        let at = self.at.next_multiple_of(4);
        self.at = at + 4;
        int(self.all, at)
    }
    fn string(&mut self) -> Option<String> {
        let (_, from, count) = (self.number()?, self.number()?, self.number()?);
        let long = usize::try_from(count).ok()?.checked_mul(2)?;
        let units = part(self.all, self.at, long)?;
        self.at += long;
        let string = text(units).filter(|_| from == 0)?;
        Some(string.trim_end_matches('\0').into())
    }
    /// Our own name, as the client knows it.
    fn server(&mut self) -> Option<()> {
        if self.number()? != 0 {
            self.string()?;
        }
        Some(())
    }
}

/// `Err`: the number that says why not.
fn called(number: u16, given: &[u8], host: &str) -> Result<Vec<u8>, u32> {
    let mut given = Given { all: given, at: 0 };
    let done = match number {
        LIST_SHARES => list(&mut given),
        ONE_SHARE => one(&mut given),
        THE_SERVER => server(&mut given, host),
        _ => return Err(NO_SUCH_CALL),
    };
    done.ok_or(BROKEN)
}

fn list(given: &mut Given) -> Option<Vec<u8>> {
    given.server()?;
    let (level, _, has_place) = (given.number()?, given.number()?, given.number()? != 0);
    if has_place && (given.number()?, given.number()?) != (0, 0) {
        return None;
    }
    let (_longest, resumes) = (given.number()?, given.number()? != 0);
    let resume = |out: Out| {
        if resumes {
            out.there().int(0)
        } else {
            out.int(0)
        }
    };
    let out = Out::default().int(level).int(level);
    if !matches!(level, 0 | 1 | 501) {
        return Some(resume(out.int(0).int(0)).int(NO_SUCH_LEVEL).0);
    }
    let count = SHARES.len() as u32;
    let mut out = out.there().int(count).there().int(count);
    for share in &SHARES {
        out = out.entry(level, share);
    }
    for share in &SHARES {
        out = out.entry_texts(level, share);
    }
    Some(resume(out.int(count)).int(0).0)
}

fn one(given: &mut Given) -> Option<Vec<u8>> {
    given.server()?;
    let (name, level) = (given.string()?, given.number()?);
    let out = Out::default().int(level);
    let share = SHARES.iter().find(|s| s.name.eq_ignore_ascii_case(&name));
    Some(match share {
        _ if !matches!(level, 0 | 1 | 501) => out.int(0).int(NO_SUCH_LEVEL).0,
        None => out.int(0).int(NOT_HERE).0,
        Some(share) => {
            out.there()
                .entry(level, share)
                .entry_texts(level, share)
                .int(0)
                .0
        }
    })
}

fn server(given: &mut Given, host: &str) -> Option<Vec<u8>> {
    given.server()?;
    let level = given.number()?;
    let out = Out::default().int(level);
    if !matches!(level, 100 | 101) {
        return Some(out.int(0).int(NO_SUCH_LEVEL).0);
    }
    // like Windows (500), 10.0, a server with shares
    let mut out = out.there().int(500).there();
    if level == 101 {
        out = out.int(10).int(0).int(0x9003).there();
    }
    out = out.string(host);
    if level == 101 {
        out = out.string("");
    }
    Some(out.int(0).0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::damaged;

    fn bind_message() -> Vec<u8> {
        let head = Out::default()
            .short(4280)
            .short(4280)
            .int(0)
            .put(&[1, 0, 0, 0]);
        wrap(
            BIND,
            1,
            &head.short(0).put(&[1, 0]).put(&SRVSVC).put(&NDR).0,
        )
    }
    fn call(number: u16, given: Out) -> Vec<u8> {
        wrap(
            REQUEST,
            2,
            &Out::default().int(0).short(0).short(number).put(&given.0).0,
        )
    }
    fn list_message(level: u32) -> Vec<u8> {
        let given = Out::default()
            .there()
            .string("\\\\192.168.1.2")
            .int(level)
            .int(level);
        call(
            LIST_SHARES,
            given.there().int(0).int(0).int(u32::MAX).int(0),
        )
    }
    fn has(all: &[u8], name: &str) -> bool {
        let name = utf16(name);
        all.windows(name.len()).any(|w| w == name)
    }

    #[test]
    fn the_shares_are_listed() {
        let bound = answer(&bind_message(), "goggles").unwrap();
        assert_eq!((bound[2], bound.len() % 4), (BOUND, 0));
        assert!(bound.ends_with(&NDR));
        for level in [0, 1, 501] {
            let listed = answer(&list_message(level), "goggles").unwrap();
            assert_eq!(
                (listed[2], usize::from(listed[8])),
                (RESPONSE, listed.len())
            );
            assert!(has(&listed, "Goggles") && has(&listed, "IPC$") && listed.ends_with(&[0; 4]));
        }
        assert!(answer(&list_message(2), "goggles")
            .unwrap()
            .ends_with(&NO_SUCH_LEVEL.to_le_bytes()));
        let ask = |name: &str| call(ONE_SHARE, Out::default().int(0).string(name).int(1));
        assert!(has(
            &answer(&ask("goggles"), "goggles").unwrap(),
            "Recordings"
        ));
        assert!(answer(&ask("C$"), "goggles")
            .unwrap()
            .ends_with(&NOT_HERE.to_le_bytes()));
        assert_eq!(
            answer(&call(99, Out::default()), "goggles").unwrap()[2],
            FAULT
        );
    }

    #[test]
    fn broken_ones_never_crash() {
        for good in [
            bind_message(),
            list_message(1),
            call(THE_SERVER, Out::default().int(0).int(101)),
        ] {
            for bad in damaged(&good, 10_000) {
                // with a right length, to come further
                let mut fixed = bad.clone();
                if let Some(place) = fixed.get_mut(8..10) {
                    place.copy_from_slice(&(bad.len() as u16).to_le_bytes());
                }
                assert!(answer(&fixed, "goggles").is_none_or(|a| a.len() < PIECE_MAX));
                let _ = answer(&bad, "goggles");
            }
        }
    }
}
