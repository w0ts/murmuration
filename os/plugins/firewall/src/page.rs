//! What Home shows: questions, places, rules. FIREWALL.md says how a page of its own could look.

use tg_plugin::{Page, Row};
use tg_sys::{local_time, LocalTime};

use crate::judge::{Judge, Question};
use crate::rules::{allowed, Call, Rule, Where, Who};
use crate::seen::Place;

/// A page is sent whole each time; the file has all of them.
const PLACES: usize = 40;
const RULES: usize = 40;

/// What a pressed row asks for.
#[derive(Debug, PartialEq)]
pub enum Press {
    Answer {
        question: u32,
        allow: bool,
        once: bool,
    },
    /// The other way than now.
    Turn(u32),
    Remove(String),
    Clear,
}

pub fn pressed(row: &str) -> Option<Press> {
    let answer = |text: &str, allow, once| {
        let question = text.parse().ok()?;
        Some(Press::Answer {
            question,
            allow,
            once,
        })
    };
    if row == "clear" {
        return Some(Press::Clear);
    }
    if let Some(rule) = row.strip_prefix("rule.") {
        return Some(Press::Remove(rule.into()));
    }
    if let Some(place) = row.strip_prefix("place.") {
        return place.parse().ok().map(Press::Turn);
    }
    match row.strip_prefix("ask.")?.split_once('.')? {
        (id, "allow") => answer(id, true, false),
        (id, "once") => answer(id, true, true),
        (id, "block") => answer(id, false, false),
        _ => None,
    }
}

/// The rule for one program and one place, on every port.
pub fn rule(allow: bool, program: &str, to: &str) -> Option<Rule> {
    Rule::parse(&format!(
        "{} {program} {to}",
        if allow { "allow" } else { "block" }
    ))
}

/// Whether a rule or the switch blocks it now.
pub fn is_blocked(judge: &Judge, p: &Place) -> bool {
    let call = Call {
        program: &p.program,
        ours: p.ours,
        host: Some(p.to.as_str()),
        address: p.address,
        port: p.port,
    };
    let c = &judge.choice;
    let switch = Rule {
        allow: false,
        who: Who::Dji,
        to: Where::Anywhere,
        port: None,
    };
    let rules = c.rules.iter().chain(c.block_dji.then_some(&switch));
    allowed(rules, &call) == Some(false)
}

pub fn page(judge: &Judge, note: &str) -> Page {
    let mut rows: Vec<Row> = judge.questions.iter().flat_map(question).collect();
    let mut places: Vec<&Place> = judge.seen.places.iter().collect();
    places.sort_by_key(|p| std::cmp::Reverse((p.last, p.id)));
    let shown = places.iter().take(PLACES);
    rows.extend(shown.map(|p| place(p, is_blocked(judge, p))));
    rows.extend(judge.choice.rules.iter().take(RULES).map(|r| Row {
        id: format!("rule.{r}"),
        label: r.to_string(),
        help: "Press: remove rule".into(),
        ..Row::default()
    }));
    if !places.is_empty() {
        rows.push(Row {
            id: "clear".into(),
            label: "Clear the list".into(),
            ..Row::default()
        });
    }
    Page {
        note: note.into(),
        rows,
    }
}

fn question(q: &Question) -> [Row; 3] {
    let port = if q.port == 0 {
        String::new()
    } else {
        format!(":{}", q.port)
    };
    [
        ("allow", "Allow"),
        ("once", "Allow until restart"),
        ("block", "Block"),
    ]
    .map(|(id, label)| Row {
        id: format!("ask.{}.{id}", q.id),
        label: label.into(),
        state: format!("{}: connection to {}{port}", q.program, q.to),
        ..Row::default()
    })
}

fn place(p: &Place, blocked: bool) -> Row {
    let arrow = if p.incoming { "from" } else { "to" };
    let port = if p.port == 0 {
        String::new()
    } else {
        format!(":{}", p.port)
    };
    let mut state = format!(
        "{}, {} sent, {} received",
        crate::counted(p.calls, "call", "calls"),
        amount(p.sent),
        amount(p.received)
    );
    if p.blocked > 0 {
        state.push_str(&format!(", {} blocked", p.blocked));
    }
    if let Some(t) = i64::try_from(p.last).ok().and_then(local_time) {
        state.push_str(&format!(", last {}", when(t)));
    }
    Row {
        id: format!("place.{}", p.id),
        label: format!("{} {arrow} {}{port}", p.program, p.to),
        state,
        value: if blocked { "Blocked" } else { "Allowed" }.into(),
        ..Row::default()
    }
}

fn when(t: LocalTime) -> String {
    format!(
        "{}-{:02}-{:02} {:02}:{:02}",
        t.year, t.month, t.day, t.hour, t.minute
    )
}

fn amount(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{} KB", bytes / 1_000),
        _ => format!("{}.{} MB", bytes / 1_000_000, bytes / 100_000 % 10),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_say_what_was_pressed() {
        let answer = |allow, once| Press::Answer {
            question: 3,
            allow,
            once,
        };
        assert_eq!(pressed("ask.3.allow"), Some(answer(true, false)));
        assert_eq!(pressed("ask.3.once"), Some(answer(true, true)));
        assert_eq!(pressed("ask.3.block"), Some(answer(false, false)));
        assert_eq!(pressed("place.7"), Some(Press::Turn(7)));
        assert_eq!(
            pressed("rule.block dji a.com"),
            Some(Press::Remove("block dji a.com".into()))
        );
        assert_eq!(pressed("clear"), Some(Press::Clear));
        for bad in [
            "",
            "ask.3",
            "ask.x.allow",
            "ask.3.perhaps",
            "place.",
            "other",
        ] {
            assert_eq!(pressed(bad), None);
        }
    }

    #[test]
    fn amounts() {
        assert_eq!(
            [amount(999), amount(12_345), amount(3_450_000)],
            ["999 B", "12 KB", "3.4 MB"]
        );
    }
}
