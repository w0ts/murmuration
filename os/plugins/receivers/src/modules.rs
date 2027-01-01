//! Where an installed part is: in the folder of its module on `/data` while that runs, else in the version. tgd writes what runs
//! before it starts anything of ours. The same as `tgc_installed` in tinkerglass' `tgc.c`.

use std::fs;
use std::path::{Path, PathBuf};

const VERSION: &str = "vendor/tinkerglass/current";
const MODULES: &str = "data/tinkerglass/modules";
/// A line each: `module <name> <folder> runs`, or why it does not.
const REPORT: &str = "data/tinkerglass/run/modules";

/// The modules that run, and their folders. None: there is no report, or the base runs alone.
pub fn running(root: &Path) -> Vec<(String, PathBuf)> {
    let report = fs::read_to_string(root.join(REPORT)).unwrap_or_default();
    let runs = |line: &str| {
        let words: Vec<_> = line.split_ascii_whitespace().collect();
        match words[..] {
            ["module", name, folder, "runs"] if is_token(name) && is_token(folder) => {
                Some((name.to_owned(), root.join(MODULES).join(name).join(folder)))
            }
            _ => None,
        }
    };
    report.lines().filter_map(runs).collect()
}

/// `file`: as it is called in a version, `mods/<name>` or `mods/<name>/...`. `root`: `/` on the goggles.
pub fn installed(root: &Path, file: &str) -> PathBuf {
    let of_module = || {
        let path = file.strip_prefix("mods/")?;
        let (name, rest) = path.split_once('/').unwrap_or((path, ""));
        let (_, folder) = running(root).into_iter().find(|(n, _)| n == name)?;
        Some(if rest.is_empty() {
            folder
        } else {
            folder.join(rest)
        })
    };
    of_module().unwrap_or_else(|| root.join(VERSION).join(file))
}

/// No way out of the folder.
fn is_token(word: &str) -> bool {
    let fine = |c: char| c.is_ascii_alphanumeric() || "._-+".contains(c);
    !word.starts_with('.') && word.len() < 80 && word.chars().all(fine)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_module_that_runs_has_its_own_folder() {
        let root = std::env::temp_dir().join(format!("tg-modules-{}", std::process::id()));
        let at = |file: &str| installed(&root, file);
        assert_eq!(
            at("mods/home"),
            root.join("vendor/tinkerglass/current/mods/home")
        );
        fs::create_dir_all(root.join("data/tinkerglass/run")).unwrap();
        let report =
            "tinkerglass-modules 1\nran set\nmodule homes v3-c runs\nmodule home v1.0.0-ab runs\n\
                      module rx v2-b needs home 3\nmodule rz ../x runs\n";
        fs::write(root.join(REPORT), report).unwrap();
        let ours = root.join("data/tinkerglass/modules/home/v1.0.0-ab");
        assert_eq!(at("mods/home"), ours);
        assert_eq!(at("mods/home/bin/home"), ours.join("bin/home"));
        for file in ["mods/hom", "mods/rx/a", "mods/rz", "core/home"] {
            assert_eq!(at(file), root.join(VERSION).join(file), "{file}");
        }
        assert_eq!(running(&root).len(), 2);
        fs::remove_dir_all(&root).unwrap();
    }
}
