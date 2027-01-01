//! Whether a computer talks with `adb`. Nothing in the system says so. But the thread of `adbd` that sends waits once for each message, and
//! it is a new one after USB was let go: as long as no computer has said hello it has waited once or twice. When there is no such thread
//! nobody can tell, and it counts as not connected.

use std::fs;
use std::path::Path;

const PROGRAM: &str = "adbd";
const SENDS: &str = "->transport";
const WAITED: &str = "voluntary_ctxt_switches:";
/// The start, the hello, and what comes after it.
const TALKED: u64 = 3;

/// The number of the thread that talks with it.
pub fn connected(root: &Path) -> Option<String> {
    let proc = root.join("proc");
    let program = named(&proc, PROGRAM).next()?;
    let mut all = named(&proc.join(program).join("task"), SENDS);
    let waited = |thread: &String| {
        let status = proc.join(thread).join("status");
        let text = fs::read_to_string(status).unwrap_or_default();
        let line = text.lines().find_map(|line| line.strip_prefix(WAITED));
        line.and_then(|n| n.trim().parse::<u64>().ok())
    };
    all.find(|thread| waited(thread).is_some_and(|n| n >= TALKED))
}

fn named(folder: &Path, name: &'static str) -> impl Iterator<Item = String> {
    let all = fs::read_dir(folder).into_iter().flatten().flatten();
    all.filter(move |one| {
        let comm = fs::read_to_string(one.path().join("comm"));
        comm.is_ok_and(|comm| comm.trim_end() == name)
    })
    .filter_map(|one| one.file_name().into_string().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_that_said_hello() {
        let root = std::env::temp_dir().join(format!("tg-usbnet-adb-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let put = |file: &str, text: &str| {
            let file = root.join("proc").join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        };
        assert_eq!(connected(&root), None);
        put("70/comm", "adbd\n");
        put("70/task/70/comm", "adbd\n");
        assert_eq!(connected(&root), None, "USB is let go");
        put("70/task/72/comm", "->transport\n");
        let waited = |n| {
            let text = format!("Name:\t->transport\nvoluntary_ctxt_switches:\t{n}\nnonvoluntary_ctxt_switches:\t90\n");
            put("72/status", &text);
        };
        waited(2);
        assert_eq!(connected(&root), None, "nobody said a word");
        waited(3);
        assert_eq!(connected(&root).as_deref(), Some("72"));
        fs::remove_dir_all(&root).unwrap();
    }
}
