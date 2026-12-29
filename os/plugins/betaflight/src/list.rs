//! Changes in words, for the page before each yes.

use crate::craft::Craft;
use crate::values::{shown, Spot, Values, Vtx};

/// "R3, 5732 MHz". `craft`: for its table.
pub fn place(craft: &Craft, vtx: &Vtx) -> String {
    let Some(band) = usize::from(vtx.band).checked_sub(1) else {
        return format!("{} MHz", vtx.mhz);
    };
    let letter = craft.bands.get(band).map_or('?', |b| b.letter);
    format!(
        "{letter}{}, {} MHz",
        vtx.channel,
        craft.mhz(vtx.band, vtx.channel)
    )
}

pub fn power(craft: &Craft, vtx: &Vtx) -> String {
    let level = usize::from(vtx.power).checked_sub(1);
    match level.and_then(|l| craft.powers.get(l)) {
        // its own label; most are numbers of mW
        Some(label) if label.bytes().all(|b| b.is_ascii_digit()) => format!("{label} mW"),
        Some(label) => label.clone(),
        None => format!("level {}", vtx.power),
    }
}

pub fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

/// What, and "old to new".
pub type Item = (String, String);

fn item(what: &str, old: &str, new: &str) -> Option<Item> {
    (old != new).then(|| (what.into(), format!("{old} to {new}")))
}

/// Everything that `to` changes.
pub fn changes(craft: &Craft, from: &Values, to: &Values) -> Vec<Item> {
    let to = from.with(to);
    let name = |v: &Values| {
        v.name
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or("no name".into())
    };
    let profile = |p: Option<u8>| p.map_or("?".into(), |p| shown(p).to_string());
    let mut all: Vec<Option<Item>> = vec![item("Craft name", &name(from), &name(&to))];
    if let (Some(old), Some(new)) = (&from.vtx, &to.vtx) {
        all.push(item("Channel", &place(craft, old), &place(craft, new)));
        all.push(item("VTX power", &power(craft, old), &power(craft, new)));
        all.push(item("Pit mode", on_off(old.pit), on_off(new.pit)));
    }
    let spots: Vec<Spot> = Spot::all().collect();
    let of = |spot: &&Spot| spot.profile_kind();
    all.extend(
        spots
            .iter()
            .filter(|s| of(s).is_none())
            .map(|s| number(*s, from, &to, "")),
    );
    for p in to.rates.keys() {
        let (old, new) = (with_rates(from, *p), with_rates(&to, *p));
        let whose = format!(", profile {}", shown(*p));
        let rates = spots.iter().filter(|s| of(s) == Some(true));
        all.extend(rates.map(|s| number(*s, &old, &new, &whose)));
    }
    for p in to.pids.keys() {
        let (old, new) = (with_pids(from, *p), with_pids(&to, *p));
        let whose = format!(", profile {}", shown(*p));
        let pids = spots.iter().filter(|s| of(s) == Some(false));
        all.extend(pids.map(|s| number(*s, &old, &new, &whose)));
    }
    all.push(item(
        "Rate profile",
        &profile(from.rate_profile),
        &profile(to.rate_profile),
    ));
    all.push(item(
        "PID profile",
        &profile(from.pid_profile),
        &profile(to.pid_profile),
    ));
    all.into_iter().flatten().collect()
}

fn with_rates(values: &Values, profile: u8) -> Values {
    Values {
        rate_profile: Some(profile),
        ..values.clone()
    }
}

fn with_pids(values: &Values, profile: u8) -> Values {
    Values {
        pid_profile: Some(profile),
        ..values.clone()
    }
}

fn number(spot: Spot, from: &Values, to: &Values, whose: &str) -> Option<Item> {
    let show = |v: &Values| v.get(spot).map_or("?".into(), |n| spot.show(n));
    item(&format!("{}{whose}", spot.label()), &show(from), &show(to))
}
