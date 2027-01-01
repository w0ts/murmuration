//! What the user allows and blocks, one line for each rule: `block dji anywhere`, `allow dji_network example.com:443`,
//! `block all 203.0.113.0/24`. A host's name also means the names below it.

use std::fmt;
use std::net::IpAddr;

use crate::nets::Net;

/// More is a mistake.
pub const MOST: usize = 200;
const LONGEST: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub enum Who {
    All,
    /// Every program that is not tinkerglass' or ours, also one that ended before it could be asked for its name.
    Dji,
    Program(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Where {
    Anywhere,
    Host(String),
    Net(Net),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub allow: bool,
    pub who: Who,
    pub to: Where,
    pub port: Option<u16>,
}

/// One connection, as the rules see it.
#[derive(Clone, Copy, Debug)]
pub struct Call<'a> {
    pub program: &'a str,
    pub ours: bool,
    pub host: Option<&'a str>,
    pub address: IpAddr,
    pub port: u16,
}

impl Rule {
    pub fn parse(line: &str) -> Option<Rule> {
        if line.len() > LONGEST {
            return None;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let [what, who, to] = words[..] else {
            return None;
        };
        let allow = match what {
            "allow" => true,
            "block" => false,
            _ => return None,
        };
        let who = match who {
            "all" => Who::All,
            "dji" => Who::Dji,
            name if name.chars().all(|c| c.is_ascii_graphic()) => Who::Program(name.into()),
            _ => return None,
        };
        let (to, port) = place(to)?;
        Some(Rule {
            allow,
            who,
            to,
            port,
        })
    }

    /// How closely it says what is meant; `None`: it says nothing about this call. The program counts before the place.
    fn fits(&self, call: &Call) -> Option<(u8, u8, u8, bool)> {
        let who = match &self.who {
            Who::All => 0,
            Who::Dji if !call.ours => 1,
            Who::Program(name) if name == call.program => 2,
            _ => return None,
        };
        let to = match &self.to {
            Where::Anywhere => 0,
            Where::Net(net) if net.has(call.address) => 1 + net.bits.min(200),
            Where::Host(host) if call.host.is_some_and(|h| below(h, host)) => 202,
            _ => return None,
        };
        let port = match self.port {
            None => 0,
            Some(port) if port == call.port => 1,
            _ => return None,
        };
        // of two that say it equally closely, the one that blocks
        Some((who, to, port, !self.allow))
    }

    /// The same but for allow or block.
    pub fn is_about(&self, other: &Rule) -> bool {
        (&self.who, &self.to, self.port) == (&other.who, &other.to, other.port)
    }
}

/// `None`: no rule says anything.
pub fn allowed<'a>(rules: impl Iterator<Item = &'a Rule>, call: &Call) -> Option<bool> {
    rules
        .filter_map(|r| Some((r.fits(call)?, r.allow)))
        .max_by_key(|(how, _)| *how)
        .map(|(_, allow)| allow)
}

/// `a.example.com` is below `example.com`, `badexample.com` is not.
fn below(host: &str, rule: &str) -> bool {
    host.strip_suffix(rule)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

fn place(text: &str) -> Option<(Where, Option<u16>)> {
    if let Some(net) = Net::parse(text) {
        return Some((Where::Net(net), None));
    }
    let (to, port) = match text.rsplit_once(':') {
        Some((to, port)) => (to, Some(port.parse().ok()?)),
        None => (text, None),
    };
    let bare = to.strip_prefix('[').and_then(|t| t.strip_suffix(']'));
    if let Some(net) = Net::parse(bare.unwrap_or(to)) {
        // without brackets the port of such an address is part of it
        let clear = net.address.is_ipv4() || bare.is_some();
        return clear.then_some((Where::Net(net), port));
    }
    let host = to.trim_end_matches('.').to_ascii_lowercase();
    if host == "anywhere" {
        return Some((Where::Anywhere, port));
    }
    let fine = |b: u8| b.is_ascii_alphanumeric() || b"-_.".contains(&b);
    // without a letter it is an address with a mistake in it
    let is_host = host.bytes().all(fine) && host.bytes().any(|b| b.is_ascii_alphabetic());
    (is_host && !host.starts_with('.')).then_some((Where::Host(host), port))
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if self.allow { "allow " } else { "block " })?;
        match &self.who {
            Who::All => f.write_str("all ")?,
            Who::Dji => f.write_str("dji ")?,
            Who::Program(name) => write!(f, "{name} ")?,
        }
        match (&self.to, self.port) {
            (Where::Anywhere, _) => f.write_str("anywhere")?,
            (Where::Host(host), _) => f.write_str(host)?,
            (Where::Net(net), Some(_)) if net.address.is_ipv6() => write!(f, "[{net}]")?,
            (Where::Net(net), _) => write!(f, "{net}")?,
        }
        self.port.map_or(Ok(()), |port| write!(f, ":{port}"))
    }
}

/// Everything but ours, unless a closer rule allows it.
pub fn block_all() -> Rule {
    Rule {
        allow: false,
        who: Who::Dji,
        to: Where::Anywhere,
        port: None,
    }
}

/// It comes first: the page and the next start leave out the end of a long list.
pub fn block_all_and(others: Vec<Rule>) -> Vec<Rule> {
    let all = block_all();
    let others = others.into_iter().filter(|r| !r.is_about(&all));
    [all.clone()].into_iter().chain(others).take(MOST).collect()
}

/// What the user has to know of rules that were damaged. It is the first line of the file until the user has changed a rule: so it is there
/// as long as those rules are, and no other file can take it away or bring it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Lost {
    #[default]
    Nothing,
    /// There was no rule that allows.
    Blocks,
    /// Rules that allow were taken away, or nobody can tell.
    Allows,
}

impl Lost {
    pub fn note(self) -> &'static str {
        match self {
            Lost::Nothing => "",
            Lost::Blocks => "Rules damaged: all blocked",
            Lost::Allows => "Rules damaged: all blocked, allow rules removed",
        }
    }
    fn line(self) -> String {
        format!("# {}", self.note())
    }
    /// As it was noted in a whole file.
    pub fn noted(text: &str) -> Lost {
        let first = text.lines().next().unwrap_or_default();
        let mut all = [Lost::Blocks, Lost::Allows].into_iter();
        all.find(|l| l.line() == first).unwrap_or_default()
    }
    /// What a damaged file has lost.
    pub fn of(text: &str) -> Lost {
        // only a line that was meant to block, and that can be read, had surely no rule that allows
        let blocks =
            |l: &str| l.starts_with("block ") && l.bytes().all(|b| (b' '..=b'~').contains(&b));
        let noted = Lost::Blocks.line();
        let tells = |l: &str| blocks(l) || l.is_empty() || l == noted;
        // cut off: there may have been more
        if text.ends_with('\n') && text.lines().all(tells) {
            Lost::Blocks
        } else {
            Lost::Allows
        }
    }
}

/// With what the user has to know of them.
pub fn noted(rules: &[Rule], lost: Lost) -> String {
    match lost {
        Lost::Nothing => text(rules),
        lost => format!("{}\n{}", lost.line(), text(rules)),
    }
}

/// As they are kept. Never an empty file: that is what a power cut leaves.
pub fn text(rules: &[Rule]) -> String {
    match rules {
        [] => "# no rules\n".into(),
        all => all.iter().map(|r| format!("{r}\n")).collect(),
    }
}

/// The rules in a file. Lines that are none are left out, and their number is told.
pub fn read(text: &str) -> (Vec<Rule>, usize) {
    let is_rule = |l: &&str| !l.trim().is_empty() && !l.starts_with('#');
    let lines = text.lines().filter(is_rule);
    let all: Vec<Option<Rule>> = lines.map(Rule::parse).collect();
    let bad = all.iter().filter(|r| r.is_none()).count();
    let good = all.into_iter().flatten().take(MOST).collect();
    (good, bad)
}

/// With this one, instead of one about the same.
pub fn with(rules: &[Rule], new: Rule) -> Vec<Rule> {
    let others = rules.iter().filter(|r| !r.is_about(&new)).cloned();
    others.chain([new.clone()]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(rules: &str, program: &str, host: Option<&str>, address: &str) -> Option<bool> {
        let (rules, bad) = read(rules);
        assert_eq!(bad, 0);
        let call = Call {
            program,
            ours: program.starts_with("tinkerglass"),
            host,
            address: address.parse().unwrap(),
            port: 443,
        };
        allowed(rules.iter(), &call)
    }

    #[test]
    fn a_line_says_the_same_after_reading() {
        for line in [
            "block dji anywhere",
            "allow dji_network example.com:443",
            "block all 203.0.113.0/24",
            "block all 203.0.113.9:53",
            "allow busybox:wget [2001:db8::9]:443",
            "allow all 2001:db8::/32",
            "block dji anywhere:80",
        ] {
            assert_eq!(Rule::parse(line).unwrap().to_string(), line);
        }
        // written again as it was understood, and read again it means the same
        for (typed, means) in [
            ("block dji Anywhere:80", "block dji anywhere:80"),
            ("block dji Example.com..", "block dji example.com"),
        ] {
            assert_eq!(Rule::parse(typed).unwrap().to_string(), means);
        }
        for bad in [
            "",
            "block",
            "deny dji anywhere",
            "block dji a b",
            "block dji 1.2.3",
            "block dji 1.2.3.4/33",
            "block dji x:99999",
            "block dji a/b",
            "block dji .com",
        ] {
            assert_eq!(Rule::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_closest_rule_counts() {
        let rules = "block dji anywhere\nallow dji example.com\nblock dji bad.example.com\nallow dji_a anywhere";
        let far = "203.0.113.9";
        assert_eq!(ask(rules, "dji_b", None, far), Some(false));
        assert_eq!(ask(rules, "dji_b", Some("x.example.com"), far), Some(true));
        assert_eq!(
            ask(rules, "dji_b", Some("badexample.com"), far),
            Some(false)
        );
        assert_eq!(
            ask(rules, "dji_b", Some("bad.example.com"), far),
            Some(false)
        );
        assert_eq!(
            ask(rules, "dji_a", Some("bad.example.com"), far),
            Some(true)
        );
        assert_eq!(ask(rules, "tinkerglass_plugins", None, far), None);
        let nets = "block all 203.0.113.0/24\nallow all 203.0.113.9";
        assert_eq!(ask(nets, "x", None, far), Some(true));
        assert_eq!(ask(nets, "x", None, "203.0.113.8"), Some(false));
        assert_eq!(
            ask("allow x a.com\nblock x a.com", "x", Some("a.com"), far),
            Some(false)
        );
        assert_eq!(ask("block x a.com:80", "x", Some("a.com"), far), None);
    }
}
