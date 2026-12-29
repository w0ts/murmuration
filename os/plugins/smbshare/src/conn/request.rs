//! One request and its answer, as they lie in a message (MS-SMB2 2.2).

use crate::bytes::{byte, int, long, part, short, text, Out};
use crate::sign::Key;
use crate::status::{self as st, Status};

/// In front of every request and answer.
pub const HEAD: usize = 64;

/// The connection ends.
#[derive(Debug, PartialEq)]
pub struct End;

/// One request, without what is around it.
pub struct Request<'a> {
    /// With its head.
    pub all: &'a [u8],
    pub command: u16,
    pub session: u64,
    pub tree: u32,
    /// Of the request before, when this one goes on with it.
    pub handle: Option<Result<u64, Status>>,
}

/// Without its head.
pub struct Answer {
    pub status: Status,
    pub body: Vec<u8>,
    pub session: Option<u64>,
    pub tree: Option<u32>,
    pub handle: Option<u64>,
    /// When the login ends with it, it has its signature already.
    pub key: Option<Key>,
}

pub type Done = Result<Answer, Status>;

impl From<Out> for Answer {
    fn from(body: Out) -> Self {
        Answer {
            status: st::OK,
            body: body.0,
            session: None,
            tree: None,
            handle: None,
            key: None,
        }
    }
}

/// A field is missing or lies outside.
pub trait Or {
    type Value;
    fn or_invalid(self) -> Result<Self::Value, Status>;
}

impl<T> Or for Option<T> {
    type Value = T;
    fn or_invalid(self) -> Result<T, Status> {
        self.ok_or(st::INVALID)
    }
}

impl Request<'_> {
    /// Fields are counted from the end of the head.
    pub fn byte(&self, at: usize) -> Result<u8, Status> {
        byte(self.all, HEAD + at).or_invalid()
    }
    pub fn short(&self, at: usize) -> Result<u16, Status> {
        short(self.all, HEAD + at).or_invalid()
    }
    pub fn int(&self, at: usize) -> Result<u32, Status> {
        int(self.all, HEAD + at).or_invalid()
    }
    pub fn long(&self, at: usize) -> Result<u64, Status> {
        long(self.all, HEAD + at).or_invalid()
    }
    /// Where a field lies is counted from the head's start.
    pub fn field(&self, at: usize, long: usize) -> Result<&[u8], Status> {
        if long == 0 {
            return Ok(&[]);
        }
        part(self.all, at, long).filter(|_| at >= HEAD).or_invalid()
    }
    /// `at`: where its place and its length are written.
    pub fn short_field(&self, at: usize) -> Result<&[u8], Status> {
        self.field(self.short(at)?.into(), self.short(at + 2)?.into())
    }
    pub fn text(&self, at: usize) -> Result<String, Status> {
        text(self.short_field(at)?).ok_or(st::BAD_NAME)
    }
}

/// What stands in front of an answer.
#[derive(Default)]
pub struct Head {
    pub command: u16,
    pub status: u32,
    pub charge: u16,
    pub credits: u16,
    pub flags: u32,
    pub number: u64,
    pub tree: u32,
    pub session: u64,
}

impl Head {
    pub fn write(&self) -> Out {
        let out = Out::default().put(b"\xfeSMB").short(HEAD as u16);
        let out = out.short(self.charge).int(self.status);
        let out = out.short(self.command).short(self.credits);
        let out = out.int(self.flags).int(0).long(self.number).int(0);
        out.int(self.tree).long(self.session).zeros(16)
    }
}

pub const NEGOTIATE: u16 = 0;
pub const SESSION_SETUP: u16 = 1;
pub const LOGOFF: u16 = 2;
pub const TREE_CONNECT: u16 = 3;
pub const TREE_DISCONNECT: u16 = 4;
pub const CREATE: u16 = 5;
pub const CLOSE: u16 = 6;
pub const FLUSH: u16 = 7;
pub const READ: u16 = 8;
pub const WRITE: u16 = 9;
pub const IOCTL: u16 = 11;
pub const CANCEL: u16 = 12;
pub const ECHO: u16 = 13;
pub const QUERY_DIRECTORY: u16 = 14;
pub const QUERY_INFO: u16 = 16;
pub const SET_INFO: u16 = 17;
