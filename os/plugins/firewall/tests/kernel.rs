//! The service against a real kernel firewall. tests/kernel.sh runs this as root in a container without any other use;
//! a second container (outside.py) is the internet.

mod bench;
#[path = "bench/net.rs"]
mod net;
#[path = "bench/speed.rs"]
mod speed;

use std::fs;
use std::time::{Duration, Instant};

use bench::{Bench, ID};
use net::{output, Net};

const OTHER: &str = "203.0.113.11";
const FAR_HOST: &str = "api.example.com";

const TOOLS: [(&str, &str); 2] = [
    ("iptables", "iptables-legacy"),
    ("ip6tables", "ip6tables-legacy"),
];

fn started(name: &str, settings: &[(&str, &str)]) -> Net {
    let mut n = Net::new(name, &TOOLS);
    for (key, value) in settings {
        n.b.core.set(ID, key, value).unwrap();
    }
    n.b.on();
    n.b.until("the chains", |b| there(b, true));
    n.b.until("a status", |b| {
        b.status().text != "" && !b.status().detail.contains("Incomplete")
    });
    n
}

fn all_rules() -> String {
    let mut all = String::new();
    for program in ["iptables-legacy", "ip6tables-legacy"] {
        for table in ["mangle", "security", "filter", "nat"] {
            all += &format!(
                "{program} {table}\n{}",
                output(program, &["-w", "-t", table, "-S"])
            );
        }
    }
    all
}
fn there(_: &Bench, wanted: bool) -> bool {
    all_rules().matches("-j tg_filter_").count() == if wanted { 4 } else { 0 }
}

fn everything_passes_when_watching() {
    let mut n = started("k-watch", &[]);
    for i in 0..2 {
        assert!(n.dji(&["tcp", &n.far(i, 8443)]));
        assert!(n.dji(&["udp", &n.far(i, 9000)]));
    }
    assert!(n.dji(&["name", &format!("{}:53", n.router), FAR_HOST, "4"]));
    let web = format!("GET /secret HTTP/1.1\r\nHost: {FAR_HOST}\r\n\r\n");
    // a short call, over in a moment
    assert!(n.dji(&["tcp", &n.far(0, 80), &web]));
    n.turn();
    let page = n.b.page();
    let row = |label: &str| {
        let found = page.rows.iter().find(|r| r.label == label);
        found
            .unwrap_or_else(|| panic!("no {label}: {page:#?}"))
            .clone()
    };
    row("dji_a to 203.0.113.10:8443");
    row("dji_a to 2001:db8::10:9000");
    let web = row("dji_a to api.example.com:80");
    println!("    {}: {}", web.label, web.state);
    assert!(
        !page.rows.iter().any(|r| r.label.starts_with("unknown")),
        "{page:#?}"
    );
    assert!(!format!("{page:?}").contains("secret"));
    n.inner_works();
    n.b.off();
    let kept = fs::read_to_string(n.b.dir.join("data/firewall/places.txt")).unwrap();
    assert!(kept.contains("api.example.com") && !kept.contains("secret"));
}

fn the_switch_blocks_dji_only() {
    let mut n = started("k-switch", &[("block_dji", "on")]);
    let dns = format!("{}:53", n.router);
    for i in 0..2 {
        assert!(!n.dji(&["tcp", &n.far(i, 443)]));
        assert!(!n.dji(&["udp", &n.far(i, 9000)]));
        assert!(n.run("ours/service", &["tcp", &n.far(i, 443)]));
        assert!(n.run("ours/service", &["udp", &n.far(i, 9000)]));
    }
    assert!(!n.dji(&["name", &dns, FAR_HOST, "4"]));
    assert!(n.run("ours/service", &["name", &dns, FAR_HOST, "4"]));
    n.inner_works();
    n.b.until("the status", |b| b.status().detail == "5 tries today");
    assert_eq!(n.b.status().text, "DJI internet access blocked");
    // off again at once
    n.b.core.set(ID, "block_dji", "off").unwrap();
    n.turn();
    assert!(n.dji(&["tcp", &n.far(0, 443)]));
}

fn rules_for_one_program_and_one_host() {
    let mut n = started("k-rules", &[("block_dji", "on")]);
    let dns = format!("{}:53", n.router);
    n.b.core
        .set(ID, "add", "allow dji_a api.example.com")
        .unwrap();
    n.b.core
        .set(ID, "add", &format!("allow dji_b {OTHER}:443"))
        .unwrap();
    n.turn();
    assert!(n.dji(&["name", &dns, FAR_HOST, "4"]));
    assert!(n.dji(&["name", &dns, FAR_HOST, "6"]));
    assert!(n.dji(&["tcp", &n.far(0, 443)]) && n.dji(&["tcp", &n.far(1, 443)]));
    assert!(!n.dji(&["tcp", &format!("{OTHER}:443")]));
    assert!(!n.dji(&["name", &dns, "other.example.com", "4"]));
    assert!(n.run("theirs/dji_b", &["tcp", &format!("{OTHER}:443")]));
    assert!(!n.run("theirs/dji_b", &["tcp", &format!("{OTHER}:80")]));
    assert!(!n.run("theirs/dji_b", &["tcp", &n.far(0, 443)]));
}

fn asking_and_answering() {
    let mut n = started("k-ask", &[("other", "ask")]);
    assert!(!n.dji(&["tcp", &n.far(0, 443)]));
    assert!(n.run("ours/service", &["tcp", &n.far(0, 443)]));
    n.b.until("a question", |b| b.status().text == "1 question");
    let row = n.b.page().rows[1].clone();
    assert!(row.id.ends_with(".once") && row.state == "dji_a: connection to 203.0.113.10:443");
    n.b.core.press(ID, &row.id);
    n.b.until("no question", |b| b.status().text == "Monitoring");
    assert!(n.dji(&["tcp", &n.far(0, 443)]));
    n.b.off();
    n.b.on();
    n.b.until("the chains", |b| there(b, true));
    assert!(!n.dji(&["tcp", &n.far(0, 443)]), "once is over");
}

fn foreign_rules_stay_and_ours_go() {
    for (program, net) in [
        ("iptables-legacy", "203.0.113.99"),
        ("ip6tables-legacy", "2001:db8::99"),
    ] {
        output(program, &["-N", "dji_own"]);
        output(program, &["-A", "OUTPUT", "-d", net, "-j", "dji_own"]);
        output(
            program,
            &["-t", "mangle", "-A", "OUTPUT", "-d", net, "-j", "ACCEPT"],
        );
    }
    output(
        "iptables-legacy",
        &["-A", "OUTPUT", "-d", OTHER, "-j", "REJECT"],
    );
    output(
        "iptables-legacy",
        &[
            "-t",
            "nat",
            "-A",
            "POSTROUTING",
            "-o",
            "eth9",
            "-j",
            "MASQUERADE",
        ],
    );
    let before = all_rules();
    let mut n = started("k-foreign", &[]);
    let other = format!("{OTHER}:443");
    assert!(
        !n.run("ours/service", &["tcp", &other]),
        "somebody else's rule counts still"
    );
    assert!(all_rules().contains("security\n-P INPUT ACCEPT"));
    n.b.off();
    assert_eq!(all_rules(), before);

    // ended by force: everything passes, and nothing stays
    n.b.core.set(ID, "block_dji", "on").unwrap();
    n.b.on();
    n.b.until("the chains", |b| there(b, true));
    n.b.until("blocking", |b| {
        b.status().text == "DJI internet access blocked"
    });
    assert!(!n.dji(&["tcp", &n.far(0, 443)]));
    output("pkill", &["-9", "-f", "firewall-apart"]);
    n.b.until("it crashed", |b| {
        matches!(b.phase(), tg_core::Phase::Failed(_))
    });
    // the core has it cleared up at once
    n.b.until("no chains", |b| there(b, false));
    assert!(n.dji(&["tcp", &n.far(0, 443)]) && n.dji(&["udp", &n.far(1, 9000)]));
    n.b.on();
    n.b.until("blocking", |b| {
        b.status().text == "DJI internet access blocked"
    });
    assert!(there(&n.b, true), "each chain once");
    assert!(!n.dji(&["tcp", &n.far(0, 443)]));

    // hung: nothing is held for ever
    output("pkill", &["-STOP", "-f", "firewall-apart"]);
    n.b.until("it hung", |b| {
        matches!(b.phase(), tg_core::Phase::Failed(_))
    });
    assert!(n.dji(&["tcp", &n.far(0, 443)]));

    // off while an aircraft is armed: the kernel's rules are left alone
    n.b.on();
    n.b.until("blocking", |b| {
        b.status().text == "DJI internet access blocked"
    });
    let with = all_rules();
    let flying = n.b.dir.join("run/radio/flying");
    fs::write(&flying, "").unwrap();
    n.b.core.set(ID, "block_dji", "off").unwrap();
    n.b.until("it waits", |b| b.page().note == "Applied after landing");
    n.b.off();
    assert_eq!(all_rules(), with);
    assert!(n.dji(&["tcp", &n.far(0, 443)]));
    fs::remove_file(flying).unwrap();
    n.b.on();
    n.b.until("the chains", |b| {
        b.status().text == "Monitoring" && !b.status().detail.contains("Incomplete")
    });
    n.b.off();
    assert_eq!(all_rules(), before);
}

fn chains_thrown_away_come_back() {
    let mut n = started("k-flush", &[("block_dji", "on")]);
    for program in ["iptables-legacy", "ip6tables-legacy"] {
        output(program, &["-t", "security", "-F"]);
    }
    let end = Instant::now() + Duration::from_secs(62);
    while Instant::now() < end {
        n.turn();
    }
    assert!(there(&n.b, true));
    assert!(!n.dji(&["tcp", &n.far(0, 443)]));
}

fn with_and_without() {
    let n = Net::new("k-speed", &TOOLS);
    speed::speed("without", &n);
    drop(n);
    speed::speed("with", &started("k-speed2", &[]));
}

fn main() {
    net::run(&[
        (
            "everything_passes_when_watching",
            everything_passes_when_watching,
        ),
        ("the_switch_blocks_dji_only", the_switch_blocks_dji_only),
        (
            "rules_for_one_program_and_one_host",
            rules_for_one_program_and_one_host,
        ),
        ("asking_and_answering", asking_and_answering),
        ("speed", with_and_without),
        (
            "foreign_rules_stay_and_ours_go",
            foreign_rules_stay_and_ours_go,
        ),
        ("chains_thrown_away_come_back", chains_thrown_away_come_back),
    ]);
}
