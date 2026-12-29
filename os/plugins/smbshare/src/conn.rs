//! One client: from its first message to its files (MS-SMB2 3.3.5). What would change something is refused, unless the User
//! allows it. Nothing in here waits for the network.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::bytes::{byte, int, len16, long, part, short, shorts, sixteen, Out};
use crate::changes::{Changes, Upload};
use crate::files::{self, Files, Meta, Names, Path, Wanted};
use crate::info;
use crate::litter::Litter;
use crate::ntlm::{Login, Side, Users, Welcome};
use crate::sign::{Dialect, Key, Said};
use crate::spnego::{self, State, Token};
use crate::status::{self as st, Status};
pub use request::End;
use request::*;

mod disk;
mod request;
mod write;

/// A longer message is none that we understand. Before the login even less.
pub const MESSAGE_MAX: usize = 80 * 1024;
const STRANGER_MAX: usize = 16 * 1024;
/// Read from the card and sent in one turn: others and the end wait no longer than this takes.
pub const READ_MAX: u32 = 128 * 1024;
const OTHER_MAX: u32 = 64 * 1024;
/// Several requests may come in one message.
const IN_ONE_MAX: usize = 16;
const ANSWER_MAX: usize = 512 * 1024;
const HANDLES_MAX: usize = 128;
/// Open folders whose names we remember.
/// The system lets a program have only so many.
const OPEN_MAX: usize = 8;
const LISTS_MAX: usize = 8;
const TREES_MAX: usize = 8;
const CREDITS_MAX: u16 = 128;
/// A file that nobody reads is closed: the card can go. It is opened again for the next read.
const FILE_IDLE: Duration = Duration::from_secs(2);

const ANSWERS: u32 = 1;
const ASYNC: u32 = 2;
const RELATED: u32 = 4;
const SIGNED: u32 = 8;
/// Signatures: we can, and we want them always.
const SIGNING: u16 = 3;
/// Messages longer than 64 kB.
const LARGE: u32 = 4;

/// Writes to a pipe and reads from it in one request.
const TALK: u32 = 0x0011_c017;

/// For all clients.
pub struct Share {
    /// The server's name.
    pub host: String,
    pub files: Files,
    /// `None`: it is only for reading.
    pub changes: Option<Changes>,
    pub litter: Litter,
    pub users: Users,
    /// Who we are, until the next start.
    pub id: [u8; 16],
    pub started: u64,
    pub random: File,
    pub failed: Failed,
    pub log: Vec<String>,
}

/// Wrong logins, and from where: guessing takes too long. One device does not lock out the others at once.
#[derive(Default)]
pub struct Failed(Vec<(Instant, String)>);

impl Failed {
    const OF_ONE: usize = 10;
    const OF_ALL: usize = 60;
    const FOR: Duration = Duration::from_secs(60);

    fn too_many(&mut self, peer: &str) -> bool {
        self.0.retain(|(at, _)| at.elapsed() < Self::FOR);
        let of_one = self.0.iter().filter(|(_, from)| from == peer).count();
        of_one >= Self::OF_ONE || self.0.len() >= Self::OF_ALL
    }
}

impl Share {
    fn changes(&self) -> Result<&Changes, Status> {
        self.changes.as_ref().ok_or(st::READ_ONLY)
    }
    fn rights(&self) -> u32 {
        if self.changes.is_some() {
            info::ALL_RIGHTS
        } else {
            info::RIGHTS
        }
    }
    fn random<const N: usize>(&self) -> Option<[u8; N]> {
        let mut bytes = [0; N];
        std::io::Read::read_exact(&mut &self.random, &mut bytes).ok()?;
        Some(bytes)
    }
}

/// What the client said at the beginning, asked again later (MS-SMB2 3.3.5.15.12).
struct Agreed {
    dialect: Dialect,
    wants: u32,
    client: [u8; 16],
    security: u16,
}

struct Session {
    id: u64,
    key: Key,
}

struct Pending {
    id: u64,
    said: Said,
    login: Option<Login>,
    /// The client's list of logins.
    kinds: Vec<u8>,
    raw: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Tree {
    Card,
    Pipes,
}

enum Handle {
    Folder {
        path: Path,
        meta: Meta,
        list: Option<List>,
    },
    File {
        path: Path,
        meta: Meta,
        open: Option<(File, Instant)>,
    },
    /// On its way to the card.
    Upload(Arc<Upload>),
    /// Something of macOS's that never comes to the card.
    Litter { path: String, meta: Meta },
    /// What the client has to fetch.
    Pipe(Vec<u8>),
}

impl Handle {
    /// `None`: a pipe.
    fn meta(&self) -> Option<Meta> {
        match self {
            Handle::Folder { meta, .. }
            | Handle::File { meta, .. }
            | Handle::Litter { meta, .. } => Some(meta.clone()),
            Handle::Upload(upload) => Some(upload.meta()),
            Handle::Pipe(_) => None,
        }
    }
}

struct List {
    names: Names,
    wanted: Wanted,
    /// 0 and 1: the folder itself and the one above it.
    at: usize,
}

impl List {
    fn name(&self) -> Option<&str> {
        match self.at {
            0 => Some("."),
            1 => Some(".."),
            at => self.names.get(at - 2).map(|n| &**n),
        }
    }
}

pub struct Conn {
    agreed: Option<Agreed>,
    said: Said,
    session: Option<Session>,
    pending: Option<Pending>,
    trees: BTreeMap<u32, Tree>,
    handles: BTreeMap<u64, Handle>,
    /// These are deleted when they are closed.
    goes: BTreeSet<u64>,
    next: u64,
    credits: u16,
    /// For the log.
    peer: String,
    /// Bytes read and written for the last message.
    pub read: usize,
}

/// What it did not close was not whole.
impl Drop for Conn {
    fn drop(&mut self) {
        self.let_go();
    }
}

impl Conn {
    pub fn new(peer: String) -> Self {
        Conn {
            agreed: None,
            said: Said([0; 64]),
            session: None,
            pending: None,
            trees: BTreeMap::new(),
            handles: BTreeMap::new(),
            goes: BTreeSet::new(),
            next: 1,
            credits: 1,
            peer,
            read: 0,
        }
    }

    /// From this device, and without a login.
    pub fn is_stranger(&self, peer: &str) -> bool {
        !self.is_in() && self.peer == peer
    }

    pub fn is_in(&self) -> bool {
        self.session.is_some()
    }

    pub fn longest(&self) -> usize {
        if self.is_in() {
            MESSAGE_MAX
        } else {
            STRANGER_MAX
        }
    }

    #[cfg(test)]
    pub fn files_open(&self) -> usize {
        let is_open = |h: &&Handle| matches!(h, Handle::File { open: Some(_), .. });
        self.handles.values().filter(is_open).count()
    }

    #[cfg(test)]
    pub fn let_go_of_all(&mut self) {
        self.let_go();
    }

    #[cfg(test)]
    pub fn is_full(&self) -> bool {
        self.handles.len() >= HANDLES_MAX
    }

    /// Once a second or so.
    pub fn rest(&mut self) {
        for handle in self.handles.values_mut() {
            if let Handle::File { open, .. } = handle {
                open.take_if(|(_, used)| used.elapsed() > FILE_IDLE);
            }
        }
    }

    /// One message, without the length in front of it. What we answer may be nothing.
    pub fn hear(&mut self, share: &mut Share, message: &[u8]) -> Result<Vec<u8>, End> {
        self.read = 0;
        if message.starts_with(b"\xffSMB") {
            return self.old_greeting(share, message);
        }
        let mut answers: Vec<u8> = vec![];
        let (mut rest, mut before) = (message, None);
        for _ in 0..IN_ONE_MAX {
            let next = int(rest, 20).ok_or(End)? as usize;
            let is_last = next == 0;
            if !next.is_multiple_of(8) || (!is_last && next < HEAD) {
                return Err(End);
            }
            let (this, after) = if is_last {
                (rest, &[][..])
            } else {
                rest.split_at_checked(next).ok_or(End)?
            };
            let begins = answers.len();
            self.one(share, this, &mut before, &mut answers)?;
            if is_last {
                return Ok(answers);
            }
            // the next one begins at a number of eight bytes; what was signed must have that room already
            self.finish(&mut answers, begins, true);
            rest = after;
        }
        Err(End)
    }

    /// Writes where the next answer begins, and signs.
    fn finish(&self, answers: &mut Vec<u8>, begins: usize, more: bool) {
        if answers.len() == begins {
            return;
        }
        if more {
            answers.resize(answers.len().next_multiple_of(8), 0);
        }
        let long = answers.len() - begins;
        let this = &mut answers[begins..];
        if more {
            this[20..24].copy_from_slice(&u32::try_from(long).unwrap_or_default().to_le_bytes());
        }
        if this[16] & SIGNED as u8 != 0 {
            if let Some(session) = &self.session {
                session.key.sign(this);
            }
        }
    }

    /// The first word of old clients, which also know the new way (MS-SMB2 3.3.5.3).
    fn old_greeting(&mut self, share: &Share, message: &[u8]) -> Result<Vec<u8>, End> {
        const NEGOTIATE: u8 = 0x72;
        const NEW: &[u8] = b"\x02SMB 2.???\0";
        let knows = message.windows(NEW.len()).any(|w| w == NEW);
        if self.agreed.is_some() || byte(message, 4) != Some(NEGOTIATE) || !knows {
            return Err(End);
        }
        // "ask again, the new way"
        let body = greeting(share, 0x02ff, 0, &[]);
        let head = Head {
            credits: 1,
            flags: ANSWERS,
            ..Head::default()
        };
        Ok(head.write().put(&body.0).0)
    }

    fn one(
        &mut self,
        share: &mut Share,
        all: &[u8],
        before: &mut Option<(u64, u32, Result<u64, Status>)>,
        answers: &mut Vec<u8>,
    ) -> Result<(), End> {
        if !all.starts_with(b"\xfeSMB") || short(all, 4) != Some(HEAD as u16) || all.len() < HEAD {
            return Err(End);
        }
        let field = |at| int(all, at).ok_or(End);
        let (command, flags) = (short(all, 12).ok_or(End)?, field(16)?);
        let (number, asked) = (long(all, 24).ok_or(End)?, short(all, 14).ok_or(End)?);
        if flags & (ANSWERS | ASYNC) != 0 && command != CANCEL {
            return Err(End);
        }
        let related = flags & RELATED != 0;
        let mut request = Request {
            all,
            command,
            session: long(all, 40).ok_or(End)?,
            tree: field(36)?,
            handle: None,
        };
        if related {
            let (session, tree, handle) = before.ok_or(End)?;
            (request.session, request.tree, request.handle) = (session, tree, Some(handle));
        }
        // nothing waits here that could be called off
        if command == CANCEL {
            return Ok(());
        }
        self.may(&request, flags)?;
        if command == NEGOTIATE {
            self.said.add(all);
        }
        let done = if answers.len() > ANSWER_MAX - READ_MAX as usize - 1024 {
            Err(st::TOO_MUCH)
        } else {
            self.does(share, &request)?
        };
        let failed = done.as_ref().err().copied();
        let answer = done.unwrap_or_else(|status| Answer {
            status,
            // no more details (2.2.2)
            ..Out::default().short(9).short(0).int(0).byte(0).into()
        });
        let session = answer.session.unwrap_or(request.session);
        let tree = answer.tree.unwrap_or(request.tree);
        // which file the next one means that goes on with this
        let handle = match (failed, answer.handle, request.handle) {
            (Some(why), ..) => Err(why),
            (_, Some(handle), _) => Ok(handle),
            (.., Some(handle)) => handle,
            _ => self.meant(&request).or(Err(st::INVALID)),
        };
        *before = Some((session, tree, handle));

        let charge = short(all, 6).unwrap_or_default().max(1);
        self.credits = self.credits.saturating_sub(charge);
        let grants = asked
            .max(1)
            .min(CREDITS_MAX.saturating_sub(self.credits))
            .max(1);
        self.credits = self.credits.saturating_add(grants);

        let is_ours = self.session.as_ref().is_some_and(|s| s.id == session);
        let signs = answer.key.is_some() || (is_ours && command != NEGOTIATE);
        let flags = ANSWERS | if related { RELATED } else { 0 } | if signs { SIGNED } else { 0 };
        let begins = answers.len();
        let head = Head {
            command,
            status: answer.status.0,
            charge,
            credits: grants,
            flags,
            number,
            tree,
            session,
        };
        answers.extend(head.write().0);
        answers.extend(&answer.body);
        if command == NEGOTIATE {
            self.said.add(&answers[begins..]);
        }
        if let (SESSION_SETUP, Some(pending)) = (command, &mut self.pending) {
            pending.said.add(&answers[begins..]);
        }
        self.finish(answers, begins, false);
        if command == LOGOFF {
            self.session = None;
            self.trees.clear();
            self.let_go();
        }
        Ok(())
    }

    /// Before the login only the login; after it nothing without a right signature.
    fn may(&self, request: &Request, flags: u32) -> Result<(), End> {
        let signed = flags & SIGNED != 0;
        match &self.session {
            _ if request.command == NEGOTIATE => Ok(()),
            Some(s) if signed && s.id == request.session => {
                s.key.is_right(request.all).then_some(()).ok_or(End)
            }
            _ if request.command == SESSION_SETUP && !signed => Ok(()),
            // only asks whether we are there
            _ if request.command == ECHO && request.session == 0 => Ok(()),
            _ => Err(End),
        }
    }

    fn does(&mut self, share: &mut Share, request: &Request) -> Result<Done, End> {
        if request.command == NEGOTIATE {
            return self.negotiate(share, request).map(Ok);
        }
        if self.agreed.is_none() {
            return Err(End);
        }
        Ok(match request.command {
            SESSION_SETUP => self.log_in(share, request),
            LOGOFF | ECHO => Ok(Out::default().short(4).short(0).into()),
            TREE_CONNECT => self.connect(share, request),
            _ if !self.is_in() => return Err(End),
            IOCTL => return self.control(share, request),
            _ => self.in_tree(share, request),
        })
    }

    fn in_tree(&mut self, share: &mut Share, request: &Request) -> Done {
        let tree = *self.trees.get(&request.tree).ok_or(st::NO_TREE)?;
        match (request.command, tree) {
            (TREE_DISCONNECT, _) => {
                self.trees.remove(&request.tree);
                Ok(Out::default().short(4).short(0).into())
            }
            (CREATE, Tree::Card) => self.open(share, request),
            (CREATE, Tree::Pipes) => self.open_pipe(request),
            (CLOSE, _) => self.close(share, request),
            (FLUSH, _) => self.flush(request),
            (READ, _) => self.read(share, request),
            (WRITE, Tree::Pipes) => self.write_pipe(share, request),
            (WRITE, Tree::Card) => self.write(share, request),
            (SET_INFO, Tree::Card) => self.set(share, request),
            (SET_INFO, Tree::Pipes) => Err(st::NOT_SUPPORTED),
            (QUERY_DIRECTORY, Tree::Card) => self.list(share, request),
            (QUERY_INFO, _) => self.tell(share, request),
            // clients look again by themselves, and lock nothing they only read
            _ => Err(st::NOT_SUPPORTED),
        }
    }

    /// The first request (3.3.5.4).
    fn negotiate(&mut self, share: &Share, request: &Request) -> Result<Answer, End> {
        if self.agreed.is_some() {
            return Err(End);
        }
        let read = |at| request.short(at).or(Err(End));
        let count = usize::from(read(2)?);
        let offered = request.field(HEAD + 36, 2 * count).or(Err(End))?;
        let offered: Vec<u16> = shorts(offered).collect();
        let Some(dialect) = Dialect::best(&offered) else {
            return Ok(Answer {
                status: st::NOT_SUPPORTED,
                ..Out::default().short(9).short(0).int(0).byte(0).into()
            });
        };
        self.agreed = Some(Agreed {
            dialect,
            wants: request.int(8).or(Err(End))?,
            client: sixteen(request.all, HEAD + 12).ok_or(End)?,
            security: read(4)?,
        });
        let mut extra = vec![];
        if dialect == Dialect::V311 {
            // SHA-512 over all that is said, with a random number. Signatures stay with AES-CMAC, which is what counts when
            // we say nothing about them; and nothing is encrypted
            let salt: [u8; 32] = share.random().ok_or(End)?;
            let body = Out::default().short(1).short(32).short(1).put(&salt);
            extra = Out::default()
                .short(1)
                .short(len16(&body.0))
                .int(0)
                .put(&body.0)
                .0;
        }
        Ok(greeting(share, dialect.number(), LARGE, &extra).into())
    }

    /// 3.3.5.5. The first message brings our question, the second one its answer.
    fn log_in(&mut self, share: &mut Share, request: &Request) -> Done {
        let dialect = self.agreed.as_ref().ok_or(st::INVALID)?.dialect;
        // one that joins a session of another connection
        if request.byte(2)? & 1 != 0 {
            return Err(st::NOT_ACCEPTED);
        }
        let token = spnego::read(request.short_field(12)?).ok_or(st::WRONG_LOGIN)?;
        let known = self
            .session
            .as_ref()
            .filter(|s| s.id == request.session)
            .map(|s| s.id);
        let (ntlm, proof) = match token {
            Token::Next { ntlm, proof } => (Some(ntlm), proof),
            Token::Raw(ntlm) => (Some(ntlm), None),
            Token::First { ntlm, .. } => (ntlm, None),
        };
        let begins = match &token {
            Token::First { .. } => true,
            Token::Raw(ntlm) => byte(ntlm, 8) == Some(1),
            Token::Next { .. } => false,
        };
        if begins {
            if known.is_none() && (self.is_in() || request.session != 0) {
                // one session is enough for a connection
                return Err(if self.is_in() {
                    st::NOT_ACCEPTED
                } else {
                    st::NO_SESSION
                });
            }
            let random: [u8; 8] = share.random().ok_or(st::TOO_MUCH)?;
            self.pending = Some(Pending {
                id: known.unwrap_or(u64::from_le_bytes(random) | 1),
                said: self.said.clone(),
                login: None,
                kinds: if let Token::First { kinds, .. } = token {
                    kinds.into()
                } else {
                    vec![]
                },
                raw: matches!(token, Token::Raw(_)),
            });
        }
        let mut pending = self
            .pending
            .take()
            .filter(|p| begins || p.id == request.session)
            .ok_or(st::NO_SESSION)?;
        pending.said.add(request.all);
        let Some(login) = &pending.login else {
            let (state, challenge) = match ntlm {
                // the client's first choice was another one
                None => (State::Proof, None),
                Some(ntlm) => {
                    let random = share.random().ok_or(st::TOO_MUCH)?;
                    let login =
                        Login::begin(ntlm, &share.host, random, now()).ok_or(st::WRONG_LOGIN)?;
                    let challenge = login.challenge().to_vec();
                    pending.login = Some(login);
                    (State::More, Some(challenge))
                }
            };
            let body = match (&challenge, pending.raw) {
                (Some(challenge), true) => challenge.clone(),
                _ => spnego::answer(state, challenge.as_deref(), None),
            };
            let id = pending.id;
            self.pending = Some(pending);
            return Ok(Answer {
                status: st::MORE,
                session: Some(id),
                ..logged_in(&body)
            });
        };
        let welcome = self.check(share, login, ntlm.or_invalid()?, &pending, proof)?;
        let body = if pending.raw {
            vec![]
        } else {
            let signed = proof.and_then(|_| welcome.signature(Side::Server, &pending.kinds));
            spnego::answer(State::Done, None, signed.as_ref().map(|s| &s[..]))
        };
        let answer = Answer {
            session: Some(pending.id),
            ..logged_in(&body)
        };
        if known.is_some() {
            // it only said again who it is
            return Ok(answer);
        }
        let key = Key::new(dialect, &welcome.key, &pending.said);
        self.session = Some(Session {
            id: pending.id,
            key: key.clone(),
        });
        share.log.push(format!("{} logged in", self.peer));
        Ok(Answer {
            key: Some(key),
            ..answer
        })
    }

    fn check(
        &self,
        share: &mut Share,
        login: &Login,
        ntlm: &[u8],
        pending: &Pending,
        proof: Option<&[u8]>,
    ) -> Result<Welcome, Status> {
        if share.failed.too_many(&self.peer) {
            return Err(st::LOCKED_OUT);
        }
        let is_whole = |w: &Welcome| match (proof, w.signature(Side::Client, &pending.kinds)) {
            (Some(sent), Some(right)) => crate::sign::same(sent, &right),
            _ => true,
        };
        let welcome = login.end(ntlm, &share.users).filter(is_whole);
        welcome.ok_or_else(|| {
            share.failed.0.push((Instant::now(), self.peer.clone()));
            share
                .log
                .push(format!("{}: wrong name or password", self.peer));
            st::WRONG_LOGIN
        })
    }

    fn connect(&mut self, share: &Share, request: &Request) -> Done {
        if !self.is_in() {
            return Err(st::NO_SESSION);
        }
        let path = request.text(4)?;
        let name = path.rsplit('\\').next().unwrap_or_default();
        let (tree, kind, rights) = match name {
            n if n.eq_ignore_ascii_case(crate::SHARE) => (Tree::Card, 1, share.rights()),
            // a question goes into a pipe by writing
            n if n.eq_ignore_ascii_case("IPC$") => (Tree::Pipes, 2, 0x001f_01ff),
            _ => return Err(st::NO_SHARE),
        };
        if self.trees.len() >= TREES_MAX {
            return Err(st::TOO_MUCH);
        }
        let id = u32::try_from(self.new_number()).map_err(|_| st::TOO_MUCH)?;
        self.trees.insert(id, tree);
        // clients shall keep no copies for later: 0x30
        let body = Out::default()
            .short(16)
            .byte(kind)
            .byte(0)
            .int(0x30)
            .int(0)
            .int(rights);
        Ok(Answer {
            tree: Some(id),
            ..body.into()
        })
    }

    fn new_number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// 3.3.5.15. `Err(End)`: somebody changed what was agreed.
    fn control(&mut self, share: &Share, request: &Request) -> Result<Done, End> {
        const AGREED: u32 = 0x0014_0204;
        const REFERRAL: u32 = 0x0006_0194;
        const REFERRAL_EX: u32 = 0x0006_01b0;
        let Ok(what) = request.int(4) else {
            return Ok(Err(st::INVALID));
        };
        Ok(match what {
            AGREED => {
                let agreed = self.agreed.as_ref().ok_or(End)?;
                let given = disk::given(request).or(Err(End))?;
                let count = short(given, 22).ok_or(End)?;
                let offered = part(given, 24, 2 * usize::from(count)).ok_or(End)?;
                let offered: Vec<u16> = shorts(offered).collect();
                let same = int(given, 0) == Some(agreed.wants)
                    && sixteen(given, 4) == Some(agreed.client)
                    && short(given, 20) == Some(agreed.security)
                    && Dialect::best(&offered) == Some(agreed.dialect);
                if !same {
                    return Err(End);
                }
                let out = Out::default()
                    .int(LARGE)
                    .put(&share.id)
                    .short(SIGNING)
                    .short(agreed.dialect.number());
                Ok(disk::controlled(what, u64::MAX, &out.0))
            }
            TALK => self.talk(share, request),
            // a share is where it is
            REFERRAL | REFERRAL_EX => Err(st::NO_REFERRAL),
            _ => Err(st::NO_SUCH_REQUEST),
        })
    }
}

fn logged_in(token: &[u8]) -> Answer {
    Out::default()
        .short(9)
        .short(0)
        .short(HEAD as u16 + 8)
        .short(len16(token))
        .put(token)
        .into()
}

/// The answer to the first request. `extra`: one more part of it, for 3.1.1.
fn greeting(share: &Share, dialect: u16, can: u32, extra: &[u8]) -> Out {
    let offer = spnego::offer();
    let extra_at = (HEAD + 64 + offer.len()).next_multiple_of(8);
    let place = if extra.is_empty() { 0 } else { extra_at as u32 };
    let out = Out::default()
        .short(65)
        .short(SIGNING)
        .short(dialect)
        .short((!extra.is_empty()).into());
    let out = out.put(&share.id).int(can).int(OTHER_MAX);
    let out = out
        .int(if can & LARGE != 0 {
            READ_MAX
        } else {
            OTHER_MAX
        })
        .int(OTHER_MAX);
    let out = out
        .long(now())
        .long(0)
        .short(HEAD as u16 + 64)
        .short(len16(&offer))
        .int(place)
        .put(&offer);
    if extra.is_empty() {
        return out;
    }
    let gap = extra_at - HEAD - out.0.len();
    out.zeros(gap).put(extra)
}

pub fn now() -> u64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    files::windows_time(since.as_secs().into(), since.subsec_nanos().into())
}
