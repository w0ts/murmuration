//! The library's functions, made up: that ours call them in the right order, and read its structures at the right places.

use super::*;
use crate::libraries::{OnBuffer, OnStatus};

const SERVICE: *mut c_void = 0x10 as *mut c_void;
const CHANNEL: *mut c_void = 0x20 as *mut c_void;
const RECEIVER: *mut c_void = 0x30 as *mut c_void;

#[derive(Default)]
struct Library {
    calls: Vec<String>,
    on_status: Option<OnStatus>,
    on_buffer: Option<OnBuffer>,
    memory: Vec<u8>,
}

static LIBRARY: Mutex<Option<Library>> = Mutex::new(None);

fn library<T>(use_it: impl FnOnce(&mut Library) -> T) -> T {
    let mut library = LIBRARY.lock().unwrap_or_else(|e| e.into_inner());
    use_it(library.get_or_insert_default())
}

fn note(call: String) -> c_int {
    library(|l| l.calls.push(call));
    0
}

extern "C" fn connect(
    _: c_int,
    status: OnStatus,
    _: *mut c_void,
    service: *mut *mut c_void,
) -> c_int {
    library(|l| l.on_status = Some(status));
    // SAFETY: ours, see `Connection::new`.
    unsafe { *service = SERVICE };
    note("connect".into())
}
extern "C" fn disconnect(service: *mut c_void) -> c_int {
    assert_eq!(service, SERVICE);
    note("disconnect".into())
}
extern "C" fn channel(
    service: *mut c_void,
    attr: *mut ChannelAttr,
    found: *mut *mut c_void,
) -> c_int {
    assert_eq!(service, SERVICE);
    // SAFETY: ours, see `Connection::receive`; the names are C strings.
    let (attr, name) = unsafe { (&*attr, CStr::from_ptr((*attr).name)) };
    let name = name.to_str().unwrap();
    if name == "missing" {
        return -1;
    }
    // SAFETY: as above.
    unsafe { *found = CHANNEL };
    note(format!(
        "channel {name} {} type {}",
        attr.id, attr.buffer_type
    ))
}
extern "C" fn receive(
    _: *mut c_void,
    attr: *mut ReceiverAttr,
    receiver: *mut *mut c_void,
) -> c_int {
    // SAFETY: ours, see `Connection::receive`.
    let attr = unsafe {
        *receiver = RECEIVER;
        &*attr
    };
    assert_eq!(attr.channel, CHANNEL);
    library(|l| l.on_buffer = Some(attr.on_buffer));
    note("receive".into())
}
extern "C" fn release(receiver: *mut c_void) -> c_int {
    assert_eq!(receiver, RECEIVER);
    note("release".into())
}
/// In these tests a buffer is its own description.
extern "C" fn describe(buffer: *mut c_void, description: *mut *mut c_void) -> c_int {
    // SAFETY: ours, see `came`.
    unsafe { *description = buffer };
    0
}
extern "C" fn map(handle: u64, start: *mut *mut c_void) -> c_int {
    let memory = library(|l| l.memory.as_mut_ptr());
    // SAFETY: ours, see `Came::open`. The memory is not changed until the test has read it.
    unsafe { *start = memory.cast() };
    note(format!("map {handle}"))
}
extern "C" fn unmap(handle: u64) -> c_int {
    note(format!("unmap {handle}"))
}

const FUNCTIONS: Functions = Functions {
    connect,
    disconnect,
    channel,
    receive,
    release,
    encoded: describe,
    picture: describe,
    map,
    unmap,
};

/// Reads all that it may, and tries one byte more.
#[derive(Default)]
struct Reader {
    got: Mutex<Vec<(String, Vec<u8>)>>,
    died: Mutex<bool>,
}

impl Receive for Reader {
    fn came(&self, buffer: &dyn Buffer) {
        let end = match buffer.what() {
            What::Encoded {
                extra_at,
                extra_len,
                ..
            } => (extra_at + extra_len) as usize,
            What::Picture(p) => p.size(),
        };
        let mut all = vec![0; end];
        assert!(buffer.open(&mut |memory| {
            assert!(memory.read(0, &mut all));
            assert!(!memory.read(1, &mut vec![0; end]));
            assert!(!memory.read(usize::MAX, &mut [0]));
        }));
        self.got
            .lock()
            .unwrap()
            .push((format!("{:?}", buffer.what()), all));
    }
    fn died(&self) {
        *self.died.lock().unwrap() = true;
    }
}

/// A description with these numbers at these places, and the handle 7.
fn description(fields: &[(usize, u32)]) -> [u64; 24] {
    let mut words = [0u64; 24];
    for (at, value) in fields.iter().chain(&[(HANDLE, 7)]) {
        words[at / 8] |= u64::from(*value) << (at % 8 * 8);
    }
    words
}

fn call(mut description: [u64; 24]) {
    let on_buffer = library(|l| l.on_buffer.unwrap());
    on_buffer(null_mut(), description.as_mut_ptr().cast(), 0, null_mut());
}

/// One test: the library is there once.
#[test]
fn it_receives_one_channel_after_the_other() {
    library(|l| l.memory = (0..200).collect());
    let reader = Arc::new(Reader::default());
    let mut service = Connection::new(FUNCTIONS, c"tester", reader.clone()).unwrap();
    assert!(
        Connection::new(FUNCTIONS, c"tester", reader.clone()).is_err(),
        "one at a time"
    );

    service
        .receive(&Channel {
            name: c"live",
            id: 1,
            kind: Kind::Encoded,
        })
        .unwrap();
    let encoded = description(&[(0x40, 5), (0x54, 6), (0x58, 3)]);
    call(encoded);
    let on_encoded = library(|l| l.on_buffer);

    service
        .receive(&Channel {
            name: c"drone",
            id: 10,
            kind: Kind::Picture,
        })
        .unwrap();
    let sizes = [
        (0x28, 2),
        (0x38, 4),
        (0x3c, 4),
        (0x40, 6),
        (0x5c, 8),
        (0x60, 30),
    ];
    call(description(&sizes));
    // a late call for the channel before
    let on_picture = library(|l| std::mem::replace(&mut l.on_buffer, on_encoded));
    call(encoded);
    library(|l| l.on_buffer = on_picture);

    let got = std::mem::take(&mut *reader.got.lock().unwrap());
    let picture =
        "Picture(Picture { format: 2, width: 4, height: 4, stride: 6, uv_stride: 8, uv_at: 30 })";
    assert_eq!(got.len(), 2);
    assert_eq!(
        got[0],
        (
            "Encoded { len: 5, extra_at: 6, extra_len: 3 }".into(),
            (0..9).collect()
        )
    );
    assert_eq!(got[1], (picture.into(), (0..42).collect()));

    assert!(service
        .receive(&Channel {
            name: c"missing",
            id: 1,
            kind: Kind::Picture
        })
        .unwrap_err()
        .contains("missing"));
    let on_status = library(|l| l.on_status.unwrap());
    on_status(0, null_mut());
    assert!(!*reader.died.lock().unwrap());
    on_status(SERVICE_DIED, null_mut());
    assert!(*reader.died.lock().unwrap());
    drop(service);
    // and calls after the end
    call(encoded);
    on_status(SERVICE_DIED, null_mut());
    assert!(reader.got.lock().unwrap().is_empty());

    let calls = library(|l| l.calls.join(", "));
    let expected = "connect, channel live 1 type 1, receive, map 7, unmap 7, release, channel drone 10 type 0, receive, \
                    map 7, unmap 7, release, disconnect";
    assert_eq!(calls, expected);
    assert!(
        Connection::new(FUNCTIONS, c"tester", reader).is_ok(),
        "free again"
    );
}
