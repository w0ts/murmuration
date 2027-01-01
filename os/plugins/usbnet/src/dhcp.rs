//! Lends the computer on the cable an address (RFC 2131), and says nothing else: no way out and no names. So the computer's internet
//! stays where it is.

use std::net::Ipv4Addr;

const FIXED: usize = 236;
const COOKIE: [u8; 4] = [99, 130, 83, 99];
/// Some old computers throw a shorter one away.
const LEAST: usize = 300;
/// Shorter than a day at the desk: a computer asks again when half of it is over.
const SECONDS: u32 = 3600;
const BROADCAST: u16 = 0x8000;

const DISCOVER: u8 = 1;
const OFFER: u8 = 2;
const REQUEST: u8 = 3;
const ACK: u8 = 5;
const NAK: u8 = 6;
const INFORM: u8 = 8;

const MASK: u8 = 1;
const WANTED: u8 = 50;
const LEASE: u8 = 51;
const KIND: u8 = 53;
const SERVER: u8 = 54;
const END: u8 = 255;

/// An address of the hardware.
pub type Hardware = [u8; 6];

/// As the kernel writes it. The USB driver has a zero before the end of the line.
pub fn hardware(text: &str) -> Option<Hardware> {
    let mut parts = text.trim_matches(['\0', '\n']).split(':').map(|part| {
        let is_byte = part.len() == 2 && part.bytes().all(|b| b.is_ascii_hexdigit());
        is_byte.then(|| u8::from_str_radix(part, 16).ok()).flatten()
    });
    let mut out = [0; 6];
    for byte in &mut out {
        *byte = parts.next()??;
    }
    parts.next().is_none().then_some(out)
}

pub struct Lender {
    ours: Ipv4Addr,
    mask: Ipv4Addr,
    lends: Ipv4Addr,
    /// The computer's own adapter. Whoever asks through the computer is somebody else, and hears nothing, no refusal either: another
    /// lender may be there for them.
    to: Hardware,
}

struct Asked<'a> {
    message: &'a [u8],
    kind: u8,
    wanted: Option<Ipv4Addr>,
    server: Option<Ipv4Addr>,
}

impl Lender {
    pub fn new(ours: Ipv4Addr, bits: u8, lends: Ipv4Addr, to: Hardware) -> Self {
        let mask = u32::MAX
            .checked_shl(32 - u32::from(bits.min(32)))
            .unwrap_or(0);
        Lender {
            ours,
            mask: mask.into(),
            lends,
            to,
        }
    }

    /// `None`: not a question, or for another server.
    /// Asked by somebody else than the computer's own adapter.
    pub fn is_strange(&self, message: &[u8]) -> bool {
        Asked::read(message).is_some_and(|asked| asked.hardware() != Some(self.to))
    }

    pub fn answer(&self, message: &[u8]) -> Option<Vec<u8>> {
        let asked = Asked::read(message)?;
        let is_ours = asked.server.is_none_or(|s| s == self.ours);
        if !is_ours || asked.hardware() != Some(self.to) {
            return None;
        }
        match asked.kind {
            DISCOVER => {
                let lends = Some(self.lends);
                Some(self.reply(&asked, OFFER, lends))
            }
            REQUEST => {
                let address = self.lends;
                let has = asked.wanted.or(asked.own());
                let kind = if has == Some(address) { ACK } else { NAK };
                Some(self.reply(&asked, kind, (kind == ACK).then_some(address)))
            }
            // it has an address of its own, and asks for the rest
            INFORM => Some(self.reply(&asked, ACK, None)),
            _ => None,
        }
    }

    fn reply(&self, asked: &Asked, kind: u8, lends: Option<Ipv4Addr>) -> Vec<u8> {
        let from = asked.message;
        let mut out = vec![0; FIXED];
        // an answer, by Ethernet
        out[..3].copy_from_slice(&[2, 1, 6]);
        out[4..8].copy_from_slice(&from[4..8]);
        out[10..12].copy_from_slice(&BROADCAST.to_be_bytes());
        if kind == ACK {
            out[12..16].copy_from_slice(&from[12..16]);
        }
        if let Some(lends) = lends {
            out[16..20].copy_from_slice(&lends.octets());
        }
        out[28..44].copy_from_slice(&from[28..44]);
        out.extend(COOKIE);
        out.extend([KIND, 1, kind]);
        out.extend([SERVER, 4]);
        out.extend(self.ours.octets());
        if lends.is_some() {
            out.extend([LEASE, 4]);
            out.extend(SECONDS.to_be_bytes());
        }
        if kind != NAK {
            out.extend([MASK, 4]);
            out.extend(self.mask.octets());
        }
        out.push(END);
        out.resize(out.len().max(LEAST), 0);
        out
    }
}

impl<'a> Asked<'a> {
    fn read(message: &'a [u8]) -> Option<Self> {
        let is_question = message.get(..3)? == [1, 1, 6];
        if !is_question || message.get(FIXED..FIXED + 4)? != COOKIE {
            return None;
        }
        let mut asked = Asked {
            message,
            kind: 0,
            wanted: None,
            server: None,
        };
        let mut rest = &message[FIXED + 4..];
        while let [kind, after @ ..] = rest {
            match *kind {
                END => break,
                0 => rest = after,
                kind => {
                    let long = usize::from(*after.first()?);
                    let value = after.get(1..1 + long)?;
                    rest = &after[1 + long..];
                    let address = || <[u8; 4]>::try_from(value).ok().map(Ipv4Addr::from);
                    match kind {
                        KIND => asked.kind = *value.first()?,
                        WANTED => asked.wanted = address(),
                        SERVER => asked.server = address(),
                        _ => {}
                    }
                }
            }
        }
        Some(asked)
    }

    fn hardware(&self) -> Option<Hardware> {
        self.message.get(28..34)?.try_into().ok()
    }

    /// What it has already.
    fn own(&self) -> Option<Ipv4Addr> {
        let own: [u8; 4] = self.message.get(12..16)?.try_into().ok()?;
        Some(own.into()).filter(|a: &Ipv4Addr| !a.is_unspecified())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OURS: Ipv4Addr = Ipv4Addr::new(10, 200, 7, 1);
    const LENDS: Ipv4Addr = Ipv4Addr::new(10, 200, 7, 2);

    fn ask(kind: u8, who: u8, options: &[u8]) -> Vec<u8> {
        let mut out = vec![0; FIXED];
        out[..3].copy_from_slice(&[1, 1, 6]);
        out[4..8].copy_from_slice(b"mark");
        out[28..34].copy_from_slice(&[2, 0, 0, 0, 0, who]);
        out.extend(COOKIE);
        out.extend([KIND, 1, kind]);
        out.extend(options);
        out.push(END);
        out
    }

    fn option(reply: &[u8], wanted: u8) -> Option<Vec<u8>> {
        let mut rest = &reply[FIXED + 4..];
        while rest[0] != END {
            let long = usize::from(rest[1]);
            if rest[0] == wanted {
                return Some(rest[2..2 + long].into());
            }
            rest = &rest[2 + long..];
        }
        None
    }

    fn lender() -> Lender {
        Lender::new(OURS, 29, LENDS, [2, 0, 0, 0, 0, 1])
    }

    fn wants(address: Ipv4Addr) -> Vec<u8> {
        [&[WANTED, 4][..], &address.octets()].concat()
    }

    #[test]
    fn a_computer_gets_an_address_and_no_way_out() {
        let lender = lender();
        let offer = lender.answer(&ask(DISCOVER, 1, &[])).unwrap();
        assert_eq!((&offer[..3], &offer[4..8]), (&[2, 1, 6][..], &b"mark"[..]));
        assert_eq!(offer[16..20], LENDS.octets());
        assert_eq!(option(&offer, KIND), Some(vec![OFFER]));
        let ack = lender.answer(&ask(REQUEST, 1, &wants(LENDS))).unwrap();
        assert_eq!(ack[16..20], LENDS.octets());
        assert_eq!(option(&ack, KIND), Some(vec![ACK]));
        assert_eq!(option(&ack, MASK), Some(vec![255, 255, 255, 248]));
        assert_eq!(option(&ack, SERVER), Some(OURS.octets().into()));
        for reply in [&offer, &ack] {
            assert!(reply.len() >= LEAST);
            // router, name servers, domain, routes of two kinds, proxy
            for none in [3, 6, 15, 33, 121, 249, 252] {
                assert_eq!(option(reply, none), None, "{none}");
            }
        }
    }

    /// Behind a bridge on the computer: they would come in without a login.
    #[test]
    fn who_comes_through_the_computer_hears_nothing() {
        let lender = lender();
        for (kind, options) in [
            (DISCOVER, vec![]),
            (REQUEST, wants(LENDS)),
            // no refusal: it may be right in its own network
            (REQUEST, wants(Ipv4Addr::new(192, 168, 1, 9))),
            (INFORM, vec![]),
        ] {
            let other = ask(kind, 7, &options);
            assert!(
                lender.answer(&other).is_none() && lender.is_strange(&other),
                "{kind}"
            );
            let ours = ask(kind, 1, &options);
            assert!(
                lender.answer(&ours).is_some() && !lender.is_strange(&ours),
                "{kind}"
            );
        }
    }

    #[test]
    fn an_address_of_the_hardware() {
        assert_eq!(
            hardware("02:02:1f:0A:ff:09\n"),
            Some([2, 2, 0x1f, 10, 255, 9])
        );
        // as the driver writes it
        assert_eq!(
            hardware("02:02:1f:0a:ff:09\0\n"),
            Some([2, 2, 0x1f, 10, 255, 9])
        );
        for bad in [
            "",
            "02:02:1f:0a:ff",
            "02:02:1f:0a:ff:09:01",
            "2:2:1f:a:ff:9",
            "02:02:1f:0a:ff:+9",
        ] {
            assert_eq!(hardware(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_address_of_another_network_is_refused() {
        let lender = lender();
        let home = wants(Ipv4Addr::new(192, 168, 1, 9));
        let no = lender.answer(&ask(REQUEST, 1, &home)).unwrap();
        assert_eq!(option(&no, KIND), Some(vec![NAK]));
        assert_eq!((&no[16..20], option(&no, LEASE)), (&[0; 4][..], None));
        // half of the time is over: it says what it has in another place
        let mut again = ask(REQUEST, 1, &[]);
        again[12..16].copy_from_slice(&LENDS.octets());
        let yes = lender.answer(&again).unwrap();
        assert_eq!(option(&yes, KIND), Some(vec![ACK]));
    }

    #[test]
    fn only_questions_for_us() {
        let lender = lender();
        let other = [SERVER, 4, 192, 168, 1, 1];
        assert!(lender.answer(&ask(REQUEST, 1, &other)).is_none());
        for kind in [0, 2, 4, 5, 6, 7] {
            assert!(lender.answer(&ask(kind, 1, &[])).is_none(), "{kind}");
        }
        let offer = lender.answer(&ask(DISCOVER, 1, &[])).unwrap();
        assert!(lender.answer(&offer).is_none());
    }

    #[test]
    fn broken_messages_never_crash() {
        let good = ask(REQUEST, 1, &wants(LENDS));
        for end in 0..good.len() {
            let _ = lender().answer(&good[..end]);
        }
        for at in FIXED..good.len() {
            for value in [0, 1, 4, 127, 254, 255] {
                let mut bad = good.clone();
                bad[at] = value;
                let _ = lender().answer(&bad);
            }
        }
    }
}
