//! Scripts of the system that go on without us.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

/// init ends all that is in the group of its service together with it (Android 9: `/acct`, or the memory group), also what has a group of
/// processes of its own. `$1`: whether to give up when we cannot leave it, `$2`: `/`.
const LEAVES: &str = r#"
strict=$1 root=$2; shift 2
for all in "$root/acct" "$root/dev/memcg"; do [ -f "$all/cgroup.procs" ] && echo $$ > "$all/cgroup.procs"; done 2> /dev/null
known=no
for turn in 1 2; do
    while read -r group; do
        known=yes
        case $group in */uid_*|*/pid_*) [ $strict = no ] || exit 3 ;; esac
    done < "$root/proc/self/cgroup"
    [ $known = no ] || break
    sleep 0.2
done
[ $known = yes ] || [ $strict = no ] || exit 5
"#;
const IN_GROUP: i32 = 3;
const NOT_KNOWN: i32 = 5;

/// Returns as soon as it runs. In its own group of processes, and without the mark of the services in its environment: the core ends all that
/// have one of both. `name`: for [`is_there`]. `is_strict`: not at all when init would end it with the session.
pub fn start<'a>(
    root: &Path,
    name: &str,
    text: &str,
    words: impl IntoIterator<Item = &'a OsStr>,
    is_strict: bool,
) -> io::Result<()> {
    let done = Command::new(root.join("system/bin/sh"))
        .args(["-c", &format!("{LEAVES}{text}"), name])
        .arg(if is_strict { "yes" } else { "no" })
        .arg(root)
        .args(words)
        .env_clear()
        .env("PATH", "/system/bin:/bin:/usr/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .status()?;
    match done.code() {
        Some(0) => Ok(()),
        Some(IN_GROUP) => Err(io::Error::other("script still in the session's group")),
        Some(NOT_KNOWN) => Err(io::Error::other("the script's group is not readable")),
        _ => Err(io::Error::other(done.to_string())),
    }
}

/// Whether one with this name runs.
pub fn is_there(root: &Path, name: &str) -> bool {
    let all = fs::read_dir(root.join("proc")).into_iter().flatten();
    all.flatten()
        .filter_map(|process| fs::read(process.path().join("cmdline")).ok())
        .any(|line| line.split(|b| *b == 0).any(|word| word == name.as_bytes()))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    /// `/` of a test. What still runs for it is ended with it.
    pub struct Folder(PathBuf);

    impl Folder {
        pub fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("tg-usbnet-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let folder = Folder(root);
            folder.put("system/bin/x", "");
            folder.put("proc/self/cgroup", "0::/\n");
            let shell = std::env::var_os("TG_SHELL").unwrap_or("/bin/sh".into());
            symlink(shell, folder.0.join("system/bin/sh")).unwrap();
            folder
        }
        pub fn path(&self) -> &Path {
            &self.0
        }
        pub fn put(&self, file: &str, text: &str) {
            let file = self.0.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        /// In one step: whoever reads it meanwhile finds the old text or the new one.
        pub fn replace(&self, file: &str, text: &str) {
            let new = format!("{file}.new");
            self.put(&new, text);
            fs::rename(self.0.join(new), self.0.join(file)).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The groups of the scripts with this name for this folder.
    pub fn running(name: &str, root: &Path) -> Vec<i32> {
        let all = Command::new("ps").args(["-Awwo", "pgid=,args="]).output();
        let all = String::from_utf8_lossy(&all.unwrap().stdout).into_owned();
        // the text of the script has more than one line; its words are behind the last
        let ours = format!(" {name} ");
        let mut group = 0;
        let mut found = vec![];
        for line in all.lines() {
            let first = line.split_whitespace().next().and_then(|n| n.parse().ok());
            group = first.unwrap_or(group);
            if line.contains(&ours) && line.contains(&*root.to_string_lossy()) {
                found.push(group);
            }
        }
        found
    }

    #[test]
    fn it_has_a_group_of_its_own() {
        let folder = Folder::new("script");
        let sleeps = "( while [ -d \"$root\" ]; do sleep 0.1; done ) &";
        start(folder.path(), "usbnet-test", sleeps, [], false).unwrap();
        let groups = running("usbnet-test", folder.path());
        let ours = rustix::process::getpgrp().as_raw_nonzero().get();
        assert_eq!(groups.len(), 1, "{groups:?}");
        assert_ne!(groups[0], ours, "the core ends all of the plugin's group");
    }
}
