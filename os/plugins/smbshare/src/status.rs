//! What an answer says about how it went (MS-ERREF 2.3). Only those we use.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status(pub u32);

pub const OK: Status = Status(0);
pub const MORE: Status = Status(0xC000_0016);
pub const CUT: Status = Status(0x8000_0005);
pub const NO_MORE_FILES: Status = Status(0x8000_0006);
pub const NOT_A_CLASS: Status = Status(0xC000_0003);
pub const WRONG_LENGTH: Status = Status(0xC000_0004);
pub const INVALID: Status = Status(0xC000_000D);
pub const NO_SUCH_FILE: Status = Status(0xC000_000F);
pub const NO_SUCH_REQUEST: Status = Status(0xC000_0010);
pub const END_OF_FILE: Status = Status(0xC000_0011);
pub const IN_USE: Status = Status(0xC000_0043);
pub const DISK_FULL: Status = Status(0xC000_007F);
pub const NOT_EMPTY: Status = Status(0xC000_0101);
pub const TOO_BIG: Status = Status(0xC000_0904);
pub const DENIED: Status = Status(0xC000_0022);
pub const TOO_SMALL: Status = Status(0xC000_0023);
pub const BAD_NAME: Status = Status(0xC000_0033);
pub const NOT_FOUND: Status = Status(0xC000_0034);
pub const EXISTS: Status = Status(0xC000_0035);
pub const NO_FOLDER: Status = Status(0xC000_003A);
pub const WRONG_LOGIN: Status = Status(0xC000_006D);
pub const TOO_MUCH: Status = Status(0xC000_009A);
pub const READ_ONLY: Status = Status(0xC000_00A2);
pub const IS_FOLDER: Status = Status(0xC000_00BA);
pub const NOT_SUPPORTED: Status = Status(0xC000_00BB);
pub const NO_TREE: Status = Status(0xC000_00C9);
pub const NO_SHARE: Status = Status(0xC000_00CC);
pub const NOT_ACCEPTED: Status = Status(0xC000_00D0);
pub const NO_FOLDER_HERE: Status = Status(0xC000_0103);
pub const CLOSED: Status = Status(0xC000_0128);
pub const NO_REFERRAL: Status = Status(0xC000_019C);
pub const NO_SESSION: Status = Status(0xC000_0203);
pub const LOCKED_OUT: Status = Status(0xC000_0234);
pub const CARD: Status = Status(0xC000_0185);
