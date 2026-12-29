//! Frames as the kernel hands them to the network's device: made ready to be sent by us. The kernel leaves the checksums and
//! the cutting of long TCP packets to the device, so what we take there has neither.

use crate::packet::{bytes, number};

pub type Mac = [u8; 6];

pub const HEAD: usize = 14;
const IPV4: u16 = 0x0800;
const TCP: u8 = 6;
const UDP: u8 = 17;
const FIN_PSH: u8 = 0x09;
const CWR: u8 = 0x80;
const SYN: u8 = 0x02;

pub struct Frame<'a> {
    pub to: Mac,
    pub from: Mac,
    /// The IPv4 packet, without what fills up a short frame.
    pub packet: &'a [u8],
}

pub fn parse(data: &[u8]) -> Option<Frame<'_>> {
    if number(data, 12)? != IPV4 {
        return None;
    }
    let packet = data.get(HEAD..)?;
    let size = usize::from(number(packet, 2)?);
    Some(Frame {
        to: bytes(data, 0)?,
        from: bytes(data, 6)?,
        packet: packet.get(..size)?,
    })
}

/// Lengths of the IP and the TCP head, when it is the first part of a TCP packet.
fn heads(packet: &[u8]) -> Option<(usize, usize)> {
    let ip = usize::from(packet.first()? & 15) * 4;
    let whole = number(packet, 6)? & 0x1fff == 0;
    let tcp = usize::from(packet.get(ip + 12)? >> 4) * 4;
    let fits = ip >= 20 && tcp >= 20 && packet.len() >= ip + tcp;
    (packet.get(9) == Some(&TCP) && whole && fits).then_some((ip, tcp))
}

/// The most the other side takes in one packet. It says so once, when a connection opens.
pub fn most(packet: &[u8]) -> Option<u16> {
    let (ip, tcp) = heads(packet)?;
    if packet[ip + 13] & SYN == 0 {
        return None;
    }
    let mut options = packet.get(ip + 20..ip + tcp)?;
    loop {
        match options {
            [0, ..] | [] => return None,
            [1, rest @ ..] => options = rest,
            [2, 4, a, b, ..] => return Some(u16::from_be_bytes([*a, *b])),
            [_, length, ..] => options = options.get(usize::from(*length).max(2)..)?,
            _ => return None,
        }
    }
}

/// The frames to send for `packet`. `longest`: a packet on this network; `most`: what the other side said.
pub fn ready(packet: &[u8], to: Mac, from: Mac, longest: usize, most: Option<u16>) -> Vec<Vec<u8>> {
    let whole = |p: Vec<u8>| [&to[..], &from, &IPV4.to_be_bytes(), &p].concat();
    let Some((ip, tcp)) = heads(packet) else {
        return vec![whole(summed(packet.to_vec()))];
    };
    let head = ip + tcp;
    // the options of TCP count for the other side's number, its head does not
    let theirs = most.map_or(usize::MAX, |m| (usize::from(m) + 20).saturating_sub(tcp));
    let room = longest.saturating_sub(head).min(theirs).max(1);
    let body = &packet[head..];
    if body.len() <= room {
        return vec![whole(summed(packet.to_vec()))];
    }
    let count = body.len().div_ceil(room);
    let parts = body.chunks(room).enumerate().map(|(i, part)| {
        let mut one = [&packet[..head], part].concat();
        let size = one.len() as u16;
        one[2..4].copy_from_slice(&size.to_be_bytes());
        let id = u16::from_be_bytes([packet[4], packet[5]]).wrapping_add(i as u16);
        one[4..6].copy_from_slice(&id.to_be_bytes());
        let first = u32::from_be_bytes([
            packet[ip + 4],
            packet[ip + 5],
            packet[ip + 6],
            packet[ip + 7],
        ]);
        let sequence = first.wrapping_add((i * room) as u32);
        one[ip + 4..ip + 8].copy_from_slice(&sequence.to_be_bytes());
        if i + 1 < count {
            one[ip + 13] &= !FIN_PSH;
        }
        if i > 0 {
            one[ip + 13] &= !CWR;
        }
        whole(summed(one))
    });
    parts.collect()
}

/// With its checksums.
fn summed(mut p: Vec<u8>) -> Vec<u8> {
    let ip = usize::from(p.first().map_or(0, |b| b & 15)) * 4;
    if ip < 20 || p.len() < ip {
        return p;
    }
    p[10..12].fill(0);
    let sum = finish(add(0, &p[..ip]));
    p[10..12].copy_from_slice(&sum.to_be_bytes());
    // a packet cut in parts has the sum of all of them already
    let cut = u16::from_be_bytes([p[6], p[7]]) & 0x3fff != 0;
    let at = match p[9] {
        TCP => ip + 16,
        UDP => ip + 6,
        _ => return p,
    };
    if cut || p.len() < at + 2 {
        return p;
    }
    p[at..at + 2].fill(0);
    let ends = add(u32::from(p[9]) + (p.len() - ip) as u32, &p[12..20]);
    let sum = match finish(add(ends, &p[ip..])) {
        // for UDP nothing means "no checksum"
        0 if p[9] == UDP => u16::MAX,
        sum => sum,
    };
    p[at..at + 2].copy_from_slice(&sum.to_be_bytes());
    p
}

fn add(start: u32, data: &[u8]) -> u32 {
    let pairs = data.chunks(2);
    let sum = pairs.fold(u64::from(start), |sum, two| {
        let low = two.get(1).copied().unwrap_or(0);
        sum + u64::from(u16::from_be_bytes([two[0], low]))
    });
    // a packet has at most 32768 pairs, so it fits
    sum as u32
}

fn finish(sum: u32) -> u16 {
    let once = (sum & 0xffff) + (sum >> 16);
    !((once & 0xffff) + (once >> 16)) as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Random;

    const TO: Mac = [1; 6];
    const FROM: Mac = [2; 6];

    fn tcp(body: usize, flags: u8, options: &[u8]) -> Vec<u8> {
        let head = 20 + options.len();
        let size = (20 + head + body) as u16;
        let mut p = vec![
            0x45, 0, 0, 0, 0xff, 0xff, 0x40, 0, 64, 6, 0, 0, 10, 0, 0, 1, 203, 0, 113, 9,
        ];
        p[2..4].copy_from_slice(&size.to_be_bytes());
        p.extend([0x10, 0, 1, 0xbb, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0]);
        p.extend([(head as u8 / 4) << 4, flags, 1, 0, 0, 0, 0, 0]);
        p.extend(options);
        p.extend((0..body).map(|i| i as u8));
        p
    }
    /// 0 when head and body have the right sums.
    fn wrong(p: &[u8]) -> (u16, u16) {
        let ends = add(u32::from(p[9]) + (p.len() - 20) as u32, &p[12..20]);
        (finish(add(0, &p[..20])), finish(add(ends, &p[20..])))
    }

    #[test]
    fn a_long_packet_is_cut() {
        let options = [1, 1, 8, 10, 0, 0, 0, 1, 0, 0, 0, 2];
        let long = tcp(4000, 0x19 | CWR, &options);
        let all = ready(&long, TO, FROM, 1500, Some(1400));
        let parts: Vec<Frame> = all.iter().map(|f| parse(f).unwrap()).collect();
        assert_eq!(parts.len(), 3);
        let mut body: Vec<u8> = vec![];
        for (i, f) in parts.iter().enumerate() {
            assert_eq!((f.to, f.from), (TO, FROM));
            // 1400 with the 12 bytes of options
            assert!(f.packet.len() <= 1440 && wrong(f.packet) == (0, 0));
            assert_eq!(number(f.packet, 4), Some(0xffff_u16.wrapping_add(i as u16)));
            let at = 0xffff_ffff_u32.wrapping_add(body.len() as u32);
            assert_eq!(bytes(f.packet, 24), Some(at.to_be_bytes()));
            let flags = [0x10 | CWR, 0x10, 0x19][i];
            assert_eq!(f.packet[33], flags);
            body.extend(&f.packet[52..]);
        }
        assert_eq!(body, long[52..]);
    }

    #[test]
    fn short_ones_only_get_their_sums() {
        for body in [0, 1, 1460] {
            let all = ready(&tcp(body, 0x10, &[]), TO, FROM, 1500, None);
            assert_eq!(all.len(), 1);
            assert_eq!(wrong(parse(&all[0]).unwrap().packet), (0, 0));
        }
        let mut udp = tcp(3, 0, &[]);
        udp[9] = UDP;
        let all = ready(&udp, TO, FROM, 1500, None);
        assert_eq!(wrong(parse(&all[0]).unwrap().packet), (0, 0));
        // a part of a cut packet keeps what it has
        udp[6] = 0x20;
        let all = ready(&udp, TO, FROM, 1500, None);
        assert_eq!(all[0][HEAD + 20..], udp[20..]);
    }

    #[test]
    fn what_the_other_side_takes() {
        assert_eq!(most(&tcp(0, SYN, &[1, 2, 4, 5, 0xb4, 0, 0, 0])), Some(1460));
        assert_eq!(most(&tcp(0, 0x10, &[2, 4, 5, 0xb4])), None);
        assert_eq!(most(&tcp(0, SYN, &[3, 0, 3, 0])), None);
    }

    #[test]
    fn hostile_frames_do_no_harm() {
        let mut random = Random::new(7);
        for _ in 0..50_000 {
            let mut frame = [&TO[..], &FROM, &[8, 0], &tcp(40, SYN, &[2, 4, 0, 0])].concat();
            for _ in 0..4 {
                let at = random.below(frame.len());
                frame[at] = random.next() as u8;
            }
            frame.truncate(random.below(frame.len() + 1));
            if let Some(f) = parse(&frame) {
                let most = most(f.packet);
                let sent = ready(f.packet, TO, FROM, 1500, most);
                assert!(sent.len() <= f.packet.len() + 1);
            }
        }
    }
}
