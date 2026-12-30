//! Where a change that stopped in the middle left the flight controller, in words.

use crate::keep::Kept;
use crate::values::{shown, Part, Values};

/// Home shows no longer note.
const NOTE: usize = 160;
const NAMED: usize = 2;
pub const UNSAVED: &str = "Unsaved changes from before connecting. Save or restore them first";

/// The profile that is active is neither the pilot's nor the one that was asked for: with rates or PIDs that they do not expect.
fn astray(now: &Values, pilots: &Values, asked: &Values) -> Option<String> {
    let one = |what: &str, of: fn(&Values) -> Option<u8>| {
        let (now, pilots) = (of(now)?, of(pilots)?);
        (now != pilots && of(asked) != Some(now)).then(|| {
            (
                format!("{what} profile {}", shown(now)),
                shown(pilots).to_string(),
            )
        })
    };
    let all = [
        one("rate", |v| v.rate_profile),
        one("PID", |v| v.pid_profile),
    ];
    let (is, shall): (Vec<_>, Vec<_>) = all.into_iter().flatten().unzip();
    (!is.is_empty()).then(|| format!("Active: {}, edited: {}", is.join(", "), shall.join(", ")))
}

fn changed(from: &Values, to: &Values, now: &Values) -> Vec<Part> {
    let mut parts = from.parts(to);
    // a profile that is not active cannot be seen
    parts.retain(|p| p.is_in(now) && !matches!(p, Part::RateProfile(_) | Part::PidProfile(_)));
    parts
}

/// After at least one command. `from`: before it, `now`: read afterwards.
pub fn stopped(why: &str, from: &Values, to: &Values, now: &Values) -> String {
    let parts = changed(from, to, now);
    let names: Vec<String> = parts.iter().take(NAMED).map(Part::label).collect();
    let more = parts.len().saturating_sub(NAMED);
    let named = match (names.is_empty(), more) {
        (true, _) => "Changed. Check the values".into(),
        (_, 0) => format!("Changed: {}", names.join(", ")),
        _ => format!("Changed: {} +{more}", names.join(", ")),
    };
    let text = |changed: String| {
        let all = [Some(why.to_string()), astray(now, from, to), Some(changed)];
        let all: Vec<String> = all.into_iter().flatten().collect();
        format!("{}. Not saved", all.join(". "))
    };
    Some(text(named))
        .filter(|t| t.len() < NOTE)
        .unwrap_or_else(|| text("Partly changed".into()))
}

/// For the page, as long as a change is not finished.
pub fn unfinished(kept: Option<&Kept>, now: &Values) -> Option<String> {
    let kept = kept?;
    let begun = kept.begun.as_ref()?;
    let pilots = if begun.back { &begun.to } else { &kept.at };
    let astray = astray(now, pilots, &begun.to).map_or(String::new(), |a| format!(". {a}"));
    Some(if begun.back {
        format!("Restore interrupted{astray}. Select Finish restore")
    } else {
        format!("Last change interrupted{astray}. Finish or restore")
    })
}

/// Before the first change since the flight controller was connected, a full backup is made. With changes that are not saved the
/// restart that it needs would lose them: then only those go on, see `may_write`.
pub fn needs_backup(kept: Option<&Kept>, is_backed: bool) -> bool {
    !is_backed && is_left(kept, true).is_ok()
}

/// Nothing new without a backup of this connection. Changes from an earlier one are finished, saved or put back first.
pub fn may_write(
    kept: Option<&Kept>,
    is_backed: bool,
    to: &Values,
    back: bool,
) -> Result<(), String> {
    let begun = kept.and_then(|k| k.begun.as_ref());
    if is_backed || back || begun.is_some_and(|b| b.to == *to) {
        return Ok(());
    }
    is_left(kept, true).map_err(|why| if begun.is_some() { why } else { UNSAVED.into() })
}

/// Before everything is kept for good. `all`: also what was changed and not saved has to be settled.
pub fn is_left(kept: Option<&Kept>, all: bool) -> Result<(), String> {
    match kept {
        Some(k) if k.begun.as_ref().is_some_and(|b| b.back) => Err("Finish restore first".into()),
        Some(k) if k.begun.is_some() => Err("Finish or restore the last change first".into()),
        Some(k) if all && !k.saved && k.is_changed() => Err("Save or restore changes first".into()),
        _ => Ok(()),
    }
}

/// Saving keeps the profiles that are not active too. One that this service changed and that was not read since: what is in it
/// cannot be on the page.
pub fn is_all_known(kept: Option<&Kept>, now: &Values) -> Result<(), String> {
    let Some(kept) = kept else {
        return Ok(());
    };
    let now = kept.now.with(now);
    let before = [Some(&kept.old), kept.stored.as_ref(), kept.tried.as_ref()];
    let parts = before
        .into_iter()
        .flatten()
        .flat_map(|v| Values::default().parts(v));
    let is_unknown = |p: &Part| match p {
        Part::Rates(p, _) => now.rates.get(*p).is_none(),
        Part::Pids(p, _) => now.pids.get(*p).is_none(),
        _ => false,
    };
    match parts.into_iter().find(is_unknown) {
        Some(part) => Err(format!(
            "{} not read yet. Select that profile first",
            part.label()
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longest_text_fits() {
        let from = Values {
            name: Some("a".into()),
            rate_profile: Some(0),
            pid_profile: Some(0),
            ..Values::default()
        };
        let to = Values {
            name: Some("b".into()),
            ..Values::default()
        };
        let now = Values {
            name: Some("b".into()),
            rate_profile: Some(3),
            pid_profile: Some(3),
            ..Values::default()
        };
        let longest = "Invalid response from flight controller";
        for why in [longest, "Drone armed"] {
            let said = stopped(why, &from, &to, &now);
            assert!(said.contains("Active: rate profile 4, PID profile 4, edited: 1, 1"));
            assert!(said.len() < NOTE && said.contains("hanged"), "{said}");
        }
        let kept = Kept::before(None, &from, crate::keep::Begun { to, back: false });
        assert!(unfinished(Some(&kept), &now).unwrap().len() < NOTE);
        assert!(is_left(Some(&kept), false).is_err());
    }

    #[test]
    fn the_pilots_profile_is_the_one_from_before() {
        let profile = |p| Values {
            rate_profile: Some(p),
            ..Values::default()
        };
        let begun = |back| crate::keep::Begun {
            to: profile(1),
            back,
        };
        let said = |back, now| {
            let kept = Kept::before(None, &profile(0), begun(back));
            unfinished(Some(&kept), &profile(now)).unwrap()
        };
        // from 1 to 2, and it did not begin: 1 is the pilot's
        assert!(!said(false, 0).contains("edited:"));
        assert!(!stopped("x", &profile(0), &profile(1), &profile(0)).contains("edited:"));
        assert!(said(false, 2).contains("Active: rate profile 3, edited: 1"));
        // on the way back it is the one from before all changes
        assert!(said(true, 0).contains("Active: rate profile 1, edited: 2"));
    }
}
