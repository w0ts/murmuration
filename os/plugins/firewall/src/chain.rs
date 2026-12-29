//! Our two chains in the kernel's firewall, `tg_filter_out` and `tg_filter_in`. They hold no decision: what is inside
//! passes, the rest goes to the queue. They come and go whole, and no other rule is touched.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::nets::{Net, INNER};
use crate::queue::NUMBER;
use crate::tool::{self, Done, TOO_LONG};

const OUT: &str = "tg_filter_out";
const IN: &str = "tg_filter_in";
/// Each with the kernel's chain it hangs on.
const CHAINS: [(&str, &str); 2] = [("OUTPUT", OUT), ("INPUT", IN)];
/// A packet that the queue lets pass skips the rest of its table. So the first table without rules of somebody else is ours.
const TABLES: [&str; 3] = ["mangle", "security", "filter"];
const PLACES: [&str; 2] = ["system/bin", "system/xbin"];
/// It waits up to 1 s for another program (`-w`).
const LONGEST: Duration = Duration::from_millis(1200);
const MOST_LINKS: usize = 16;

pub struct Chains {
    /// The programs for IPv4 and IPv6.
    programs: Vec<(PathBuf, bool)>,
}

impl Chains {
    /// `proc`: whether there is IPv6 at all.
    pub fn find(root: &Path, proc: &Path) -> Done<Self> {
        let find = |name: &str| {
            let all = PLACES.iter().map(|p| root.join(p).join(name));
            all.into_iter()
                .find(|p| p.exists())
                .ok_or(format!("the goggles have no {name}"))
        };
        let mut programs = vec![(find("iptables")?, false)];
        if proc.join("net/if_inet6").exists() {
            programs.push((find("ip6tables")?, true));
        }
        Ok(Chains { programs })
    }

    /// Everything or nothing. `may`: asked before each change.
    pub fn add(&self, links: &[Net], may: impl Fn() -> Done<()>) -> Done<()> {
        self.clear_while(&may)?;
        for (program, v6) in &self.programs {
            let done = self.table(program).and_then(|(table, first)| {
                rules(*v6, links, first)
                    .iter()
                    .try_for_each(|r| may().and_then(|()| run(program, table, r)).map(drop))
            });
            if let Err(e) = done {
                // nothing half done; what went wrong first is told
                return Err(self
                    .clear_while(&may)
                    .err()
                    .map_or(e.clone(), |c| format!("{e}; {c}")));
            }
        }
        Ok(())
    }

    /// The table to use, and whether ours come first in it.
    fn table(&self, program: &Path) -> Done<(&'static str, bool)> {
        let mut last = None;
        for table in TABLES {
            if let Ok(all) = run(program, table, &words("-S")) {
                let foreign = |l: &str| l.starts_with("-A INPUT ") || l.starts_with("-A OUTPUT ");
                if !all.lines().any(foreign) {
                    return Ok((table, true));
                }
                last = Some((table, false));
            }
        }
        last.ok_or("the kernel has no firewall".into())
    }

    /// Whether all of it is still there.
    pub fn are_there(&self) -> bool {
        self.programs.iter().all(|(program, _)| {
            TABLES.iter().any(|table| {
                let all = run(program, table, &words("-S")).unwrap_or_default();
                CHAINS.iter().all(|(hook, chain)| {
                    let jump = format!("-A {hook} -j {chain}");
                    all.lines().any(|l| l == jump)
                })
            })
        })
    }

    /// Takes away what is ours, also of an earlier run that was ended by force. `may`: asked before each change.
    pub fn clear_while(&self, may: impl Fn() -> Done<()>) -> Done<()> {
        for (program, _) in &self.programs {
            for table in TABLES {
                let all = match run(program, table, &words("-S")) {
                    Ok(all) => all,
                    Err(e) if is_busy(&e) => return Err(e),
                    // a table the kernel does not have holds nothing
                    Err(_) => continue,
                };
                for rule in undo(&all) {
                    may()?;
                    run(program, table, &rule)?;
                }
            }
        }
        Ok(())
    }
}

/// The table may be there: it could not be read just now.
fn is_busy(why: &str) -> bool {
    why.contains("xtables lock") || why.ends_with(TOO_LONG)
}

type Rule = Vec<String>;

fn words(text: &str) -> Rule {
    text.split(' ').map(String::from).collect()
}

/// The jumps are last: until then no packet meets a chain that is half done.
fn rules(v6: bool, links: &[Net], first: bool) -> Vec<Rule> {
    let queue = format!("NFQUEUE --queue-num {NUMBER} --queue-bypass");
    let fixed = INNER.iter().filter_map(|n| Net::parse(n));
    let inner = fixed.chain(links.iter().take(MOST_LINKS).copied());
    let inner: Vec<Net> = inner.filter(|n| n.address.is_ipv6() == v6).collect();
    let mut all = vec![];
    for (chain, device, port, address) in
        [(OUT, "-o", "--dport", "-d"), (IN, "-i", "--sport", "-s")]
    {
        all.push(format!("-N {chain}"));
        all.push(format!("-A {chain} {device} lo -j RETURN"));
        // the names of hosts are asked at an inner address
        for proto in ["udp", "tcp"] {
            all.push(format!("-A {chain} -p {proto} {port} 53 -j {queue}"));
        }
        for net in &inner {
            all.push(format!("-A {chain} {address} {net} -j RETURN"));
        }
        all.push(format!("-A {chain} -j {queue}"));
    }
    for (hook, chain) in CHAINS {
        let place = if first {
            format!("-I {hook} 1")
        } else {
            format!("-A {hook}")
        };
        all.push(format!("{place} -j {chain}"));
    }
    all.iter().map(|r| words(r)).collect()
}

/// From what `-S` shows: first the jumps go, then the chains.
fn undo(shown: &str) -> Vec<Rule> {
    let mut all = vec![];
    for (hook, chain) in CHAINS {
        let jump = format!("-A {hook} -j {chain}");
        let jumps = shown.lines().filter(|l| *l == jump).count();
        all.extend((0..jumps).map(|_| words(&format!("-D {hook} -j {chain}"))));
        if shown.lines().any(|l| l == format!("-N {chain}")) {
            all.extend([words(&format!("-F {chain}")), words(&format!("-X {chain}"))]);
        }
    }
    all
}

fn run(program: &Path, table: &str, rule: &[String]) -> Done<String> {
    let mut command = Command::new(program);
    // -w: another program may be changing its rules right now
    command.args(["-w", "1", "-t", table]).args(rule);
    let done = tool::run(&mut command, "", LONGEST, || false);
    done.map_err(|e| format!("{} -t {table} {}: {e}", program.display(), rule.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_go_to_the_queue_and_inner_networks_pass() {
        let link = Net::parse("203.0.113.0/24").unwrap();
        let v4: Vec<String> = rules(false, &[link], true)
            .iter()
            .map(|r| r.join(" "))
            .collect();
        let at = |r: &str| {
            v4.iter()
                .position(|l| l == r)
                .unwrap_or_else(|| panic!("no {r}"))
        };
        let queue = "NFQUEUE --queue-num 7351 --queue-bypass";
        let dns = at(&format!("-A tg_filter_out -p udp --dport 53 -j {queue}"));
        let inner = at("-A tg_filter_out -d 192.168.0.0/16 -j RETURN");
        let link = at("-A tg_filter_out -d 203.0.113.0/24 -j RETURN");
        let rest = at(&format!("-A tg_filter_out -j {queue}"));
        let jump = at("-I OUTPUT 1 -j tg_filter_out");
        assert!(dns < inner && inner < link && link < rest && rest < jump);
        assert!(v4
            .iter()
            .filter(|r| r.contains("NFQUEUE"))
            .all(|r| r.ends_with("--queue-bypass")));
        assert!(!v4.iter().any(|r| r.contains("::")));
        let v6: Vec<String> = rules(true, &[], true).iter().map(|r| r.join(" ")).collect();
        assert!(v6
            .iter()
            .any(|r| r == "-A tg_filter_in -s fe80::/10 -j RETURN"));
        assert!(!v6.iter().any(|r| r.contains("192.168")));
    }

    /// An aircraft may be switched on meanwhile.
    #[test]
    fn it_looks_before_each_rule_whether_it_may() {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::temp_dir().join(format!("tg-chain-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (program, log) = (folder.join("iptables"), folder.join("log"));
        let shown = "-N tg_filter_out\n-A OUTPUT -j tg_filter_out";
        let text = format!(
            "#!/bin/sh\ncase \"$*\" in *-S) echo '{shown}';; *) echo \"$*\" >> '{}';; esac\n",
            log.display()
        );
        std::fs::write(&program, text).unwrap();
        std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
        let chains = Chains {
            programs: vec![(program, false)],
        };
        let looks = std::cell::Cell::new(0);
        let done = chains.clear_while(|| {
            looks.set(looks.get() + 1);
            if looks.get() > 1 {
                return Err("Drone armed".into());
            }
            Ok(())
        });
        let ran = std::fs::read_to_string(&log).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(done, Err("Drone armed".into()));
        assert_eq!(ran, "-w 1 -t mangle -D OUTPUT -j tg_filter_out\n");
    }

    #[test]
    fn a_table_that_is_busy_is_not_an_empty_one() {
        let lock = "Another app is currently holding the xtables lock; waited 1s.";
        assert!(is_busy(&format!("iptables -t mangle -S: {lock}")));
        assert!(is_busy("iptables -t mangle -S: it took too long"));
        let none = "can't initialize iptables table `security': Table does not exist";
        assert!(!is_busy(&format!("iptables -t security -S: {none}")));
    }

    #[test]
    fn only_ours_is_undone() {
        let shown = "-P INPUT ACCEPT\n-N dji\n-N tg_filter_out\n-A OUTPUT -j dji\n-A OUTPUT -j tg_filter_out\n-A OUTPUT -j tg_filter_out\n-A tg_filter_out -j dji\n";
        let all: Vec<String> = undo(shown).iter().map(|r| r.join(" ")).collect();
        let jump = "-D OUTPUT -j tg_filter_out";
        assert_eq!(all, [jump, jump, "-F tg_filter_out", "-X tg_filter_out"]);
        assert!(undo("-P INPUT ACCEPT\n-A INPUT -j dji\n").is_empty());
    }
}
