//! What Home shows, as text. See `CHANNEL.md`.

use tg_plugin::{login, Kind, Setting, Tone};

use crate::{Phase, Supervisor, View};

/// The whole state, at most.
const LONGEST: usize = 64 * 1024;
/// A field of what a plugin says, in letters.
const FIELD: usize = 300;
const ROWS: usize = 64;

pub fn state(core: &Supervisor) -> String {
    let whole = write_all(core, true);
    if whole.len() <= LONGEST {
        return whole;
    }
    eprintln!("the pages of the plugins are too long to show");
    write_all(core, false)
}

fn write_all(core: &Supervisor, pages: bool) -> String {
    let mut out = String::from("state\n");
    let (user, has_password) = core.login();
    line(&mut out, "login", &[login::USER, &user]);
    // never the password
    let set = if has_password { "set" } else { "" };
    line(&mut out, "login", &[login::PASSWORD, set]);
    for view in core.view() {
        service(&mut out, &view);
        let values = core.settings(view.id);
        for one in &view.info.settings {
            let value = values.get(&one.key).map_or("", String::as_str);
            setting(&mut out, one, value);
        }
        if pages {
            page(&mut out, &view);
        }
    }
    out += "end\n";
    out
}

fn service(out: &mut String, view: &View) {
    line(out, "service", &[view.id, &view.info.name]);
    help(out, &view.info.help);
    let phase = match view.phase {
        Phase::Off => "off",
        Phase::Waiting => "waiting",
        Phase::Starting => "starting",
        Phase::On => "on",
        Phase::Stopping => "stopping",
        Phase::Failed(_) => "failed",
    };
    line(out, "phase", &[phase]);
    if let Phase::Failed(why) = view.phase {
        line(out, "why", &[why]);
    }
    let tone = match view.status.tone {
        Tone::Quiet => "quiet",
        Tone::Good => "good",
        Tone::Warning => "warning",
        Tone::Bad => "bad",
    };
    line(
        out,
        "status",
        &[tone, &view.status.text, &view.status.detail],
    );
    if view.info.follows.is_empty() {
        line(out, "power_on", &[if view.at_power_on { "1" } else { "0" }]);
    } else {
        line(out, "follows", &[]);
    }
}

fn setting(out: &mut String, one: &Setting, value: &str) {
    let secret = matches!(one.kind, Kind::Text { secret: true });
    let kind = match one.kind {
        Kind::Switch => "switch",
        Kind::Choice(_) => "choice",
        Kind::Number { .. } => "number",
        Kind::Text { secret: false } => "text",
        Kind::Text { secret: true } => "secret",
    };
    line(out, "setting", &[&one.key, kind, &one.label]);
    help(out, &one.help);
    let shown = if secret && !value.is_empty() {
        "set"
    } else {
        value
    };
    line(out, "value", &[shown]);
    match &one.kind {
        Kind::Choice(all) => all.iter().for_each(|c| line(out, "choice", &[c])),
        Kind::Number { min, max, step } => {
            let range = [min, max, step].map(ToString::to_string);
            line(out, "range", &[&range[0], &range[1], &range[2]]);
        }
        Kind::Switch | Kind::Text { .. } => {}
    }
    for (key, value) in &one.only_with {
        line(out, "only_with", &[key, value]);
    }
}

fn page(out: &mut String, view: &View) {
    if !view.page.note.is_empty() {
        line(out, "note", &[&view.page.note]);
    }
    for row in view.page.rows.iter().take(ROWS) {
        line(out, "row", &[&row.id, &row.label]);
        help(out, &row.help);
        if !row.state.is_empty() {
            line(out, "says", &[&row.state]);
        }
        line(out, "value", &[&row.value]);
    }
}

fn help(out: &mut String, text: &str) {
    if !text.is_empty() {
        line(out, "help", &[text]);
    }
}

pub fn line(out: &mut String, word: &str, fields: &[&str]) {
    *out += word;
    for field in fields {
        out.push('\t');
        let clean = |c: char| if c.is_control() { ' ' } else { c };
        out.extend(field.chars().take(FIELD).map(clean));
    }
    out.push('\n');
}
