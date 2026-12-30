//! MSP version 1, Betaflight's language on its serial lines: `$M<` length command payload checksum.

/// Not every command of MSP: only what this plugin says. The one that blocks arming (99) is left out on purpose: it also
/// disarms an aircraft that is armed.
pub mod command {
    pub const API_VERSION: u8 = 1;
    pub const FC_VARIANT: u8 = 2;
    pub const FC_VERSION: u8 = 3;
    pub const BOARD_INFO: u8 = 4;
    pub const NAME: u8 = 10;
    pub const SET_NAME: u8 = 11;
    pub const BATTERY_CONFIG: u8 = 32;
    pub const SET_BATTERY_CONFIG: u8 = 33;
    pub const MODE_RANGES: u8 = 34;
    pub const FEATURE_CONFIG: u8 = 36;
    pub const RX_CONFIG: u8 = 44;
    pub const RSSI_CONFIG: u8 = 50;
    pub const SERIAL_CONFIG: u8 = 54;
    pub const RX_MAP: u8 = 64;
    pub const REBOOT: u8 = 68;
    pub const FAILSAFE_CONFIG: u8 = 75;
    pub const VTX_CONFIG: u8 = 88;
    pub const SET_VTX_CONFIG: u8 = 89;
    pub const FILTER_CONFIG: u8 = 92;
    pub const RC: u8 = 105;
    pub const ANALOG: u8 = 110;
    pub const RC_TUNING: u8 = 111;
    pub const PID: u8 = 112;
    pub const VTXTABLE_BAND: u8 = 137;
    pub const VTXTABLE_POWERLEVEL: u8 = 138;
    pub const SIMPLIFIED_TUNING: u8 = 140;
    pub const STATUS_EX: u8 = 150;
    pub const UID: u8 = 160;
    pub const SET_PID: u8 = 202;
    pub const SET_RC_TUNING: u8 = 204;
    pub const ACC_CALIBRATION: u8 = 205;
    pub const SELECT_SETTING: u8 = 210;
    pub const MODE_RANGES_EXTRA: u8 = 238;
    pub const EEPROM_WRITE: u8 = 250;
    /// Around a command of MSP version 2, whose numbers are longer.
    pub const V2: u8 = 255;
}

const HEAD: usize = 5;

#[derive(Debug, PartialEq)]
pub struct Reply {
    pub command: u8,
    /// `false`: the flight controller refused it.
    pub well: bool,
    pub payload: Vec<u8>,
}

fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, b| sum ^ b)
}

fn frame(kind: u8, command: u8, payload: &[u8]) -> Vec<u8> {
    let length = u8::try_from(payload.len()).expect("our own payloads are short");
    let mut all = vec![b'$', b'M', kind, length, command];
    all.extend(payload);
    all.push(checksum(&all[3..]));
    all
}

pub fn request(command: u8, payload: &[u8]) -> Vec<u8> {
    frame(b'<', command, payload)
}

/// `crc8_dvb_s2` in Betaflight.
fn checksum_v2(bytes: &[u8]) -> u8 {
    let bit = |sum: u8, _| (sum << 1) ^ if sum & 0x80 == 0 { 0 } else { 0xd5 };
    bytes.iter().fold(0, |sum, b| (0..8).fold(sum ^ b, bit))
}

/// A question of MSP version 2 without a payload, to be sent with the command `V2`.
pub fn question_v2(command: u16) -> Vec<u8> {
    let [low, high] = command.to_le_bytes();
    let mut all = vec![0, low, high, 0, 0];
    all.push(checksum_v2(&all));
    all
}

/// The answer to it.
pub fn answer_v2(command: u16, p: &[u8]) -> Option<&[u8]> {
    let (sum, all) = p.split_last()?;
    let is_it = all.get(1..3)? == command.to_le_bytes() && checksum_v2(all) == *sum;
    let length = usize::from(u16::from_le_bytes([*all.get(3)?, *all.get(4)?]));
    all.get(5..).filter(|rest| is_it && rest.len() == length)
}

/// Finds the replies in what comes, whatever is in between.
#[derive(Default)]
pub struct Reader(Vec<u8>);

impl Reader {
    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Reply> {
        self.0.extend(bytes);
        let mut found = vec![];
        while let Some(reply) = self.next() {
            found.extend(reply);
        }
        found
    }

    /// `None`: more has to come. `Some(None)`: something was thrown away.
    fn next(&mut self) -> Option<Option<Reply>> {
        let start = self.0.iter().position(|b| *b == b'$');
        self.0.drain(..start.unwrap_or(self.0.len()));
        let head = self.0.get(..HEAD)?;
        let (kind, length) = (head[2], head[3] as usize);
        if head[1] == b'M' && (kind == b'>' || kind == b'!') {
            let sum = *self.0.get(HEAD + length)?;
            if checksum(&self.0[3..HEAD + length]) == sum {
                let all: Vec<u8> = self.0.drain(..=HEAD + length).collect();
                return Some(Some(Reply {
                    command: all[4],
                    well: kind == b'>',
                    payload: all[HEAD..HEAD + length].into(),
                }));
            }
        }
        // no reply begins here
        self.0.drain(..1);
        Some(None)
    }
}

/// The other side's half, for the made-up flight controller.
#[cfg(test)]
pub mod other_side {
    pub fn reply_v2(command: u16, payload: &[u8]) -> Vec<u8> {
        let mut all = vec![0];
        all.extend(command.to_le_bytes());
        all.extend((payload.len() as u16).to_le_bytes());
        all.extend(payload);
        all.push(super::checksum_v2(&all));
        all
    }

    pub fn reply(command: u8, well: bool, payload: &[u8]) -> Vec<u8> {
        super::frame(if well { b'>' } else { b'!' }, command, payload)
    }

    /// The first whole request in it, taken out.
    pub fn take(bytes: &mut Vec<u8>) -> Option<(u8, Vec<u8>)> {
        let length = *bytes.get(3)? as usize;
        if bytes.len() < length + 6 {
            return None;
        }
        let all: Vec<u8> = bytes.drain(..length + 6).collect();
        assert_eq!(&all[..3], b"$M<");
        assert_eq!(super::checksum(&all[3..length + 5]), all[length + 5]);
        Some((all[4], all[5..length + 5].into()))
    }
}

#[cfg(test)]
mod tests {
    use super::other_side::reply;
    use super::*;

    #[test]
    fn a_request_as_betaflight_reads_it() {
        assert_eq!(request(1, &[]), b"$M<\x00\x01\x01");
        assert_eq!(
            request(210, &[0x81]),
            [b'$', b'M', b'<', 1, 210, 0x81, 1 ^ 210 ^ 0x81]
        );
    }

    #[test]
    fn replies_are_found_byte_by_byte_and_in_noise() {
        let mut line = b"boot\r\n$M$X$M<\x00\x01\x01".to_vec();
        line.extend(reply(10, true, b"quad"));
        let mut broken = reply(10, true, b"wrong");
        *broken.last_mut().unwrap() ^= 1;
        line.extend(broken);
        line.extend(reply(11, false, &[]));
        let want = [
            Reply {
                command: 10,
                well: true,
                payload: b"quad".to_vec(),
            },
            Reply {
                command: 11,
                well: false,
                payload: vec![],
            },
        ];
        assert_eq!(Reader::default().feed(&line), want);
        let mut reader = Reader::default();
        let found: Vec<Reply> = line.iter().flat_map(|b| reader.feed(&[*b])).collect();
        assert_eq!(found, want);
    }

    #[test]
    fn version_2_in_version_1() {
        // the check value of this checksum's definition
        assert_eq!(checksum_v2(b"123456789"), 0xbc);
        let answer = other_side::reply_v2(0x1009, &[7, 8]);
        assert_eq!(answer_v2(0x1009, &answer), Some(&[7, 8][..]));
        assert_eq!(answer_v2(0x100a, &answer), None);
        for cut in 0..answer.len() {
            assert_eq!(answer_v2(0x1009, &answer[..cut]), None);
        }
        assert_eq!(answer_v2(0x1009, &question_v2(0x1009)), Some(&[][..]));
    }

    #[test]
    fn anything_may_come() {
        let mut state = 7u32;
        let mut reader = Reader::default();
        for _ in 0..20_000 {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let byte = [b'$', b'M', b'>', (state >> 24) as u8][(state >> 16) as usize % 4];
            reader.feed(&[byte]);
        }
        assert!(reader.0.len() <= 261);
    }
}
