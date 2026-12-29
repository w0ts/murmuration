//! Changes in words, for the page before each yes.

use crate::craft::Craft;
use crate::fc::u16_at;
use crate::values::{rates_name, shown, Hidden, Part, Spot, Values, Vtx, RATES_TYPE};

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

/// Compared as they are, not as they read: two powers can have the same label.
fn item<T: PartialEq>(what: &str, old: T, new: T, show: impl Fn(&T) -> String) -> Option<Item> {
    (old != new).then(|| (what.into(), format!("{} to {}", show(&old), show(&new))))
}

/// Everything that `to` changes.
pub fn changes(craft: &Craft, from: &Values, to: &Values) -> Vec<Item> {
    let parts = from.parts(to);
    let to = from.with(to);
    let name = |n: &Option<String>| match n.as_deref() {
        None => "?".into(),
        Some("") => "no name".into(),
        Some(name) => name.into(),
    };
    let profile = |p: &Option<u8>| p.map_or("?".into(), |p| shown(p).to_string());
    let mut all: Vec<Option<Item>> = vec![item("Craft name", &from.name, &to.name, |n| name(n))];
    if let (Some(old), Some(new)) = (&from.vtx, &to.vtx) {
        // without a band the frequency counts, with one it follows
        let at = |v: &Vtx| (v.band, v.channel, if v.band == 0 { v.mhz } else { 0 });
        all.push((at(old) != at(new)).then(|| {
            let to = format!("{} to {}", place(craft, old), place(craft, new));
            ("Channel".into(), to)
        }));
        let level = |v: &&Vtx| match power(craft, old) == power(craft, new) {
            true => format!("level {}", v.power),
            false => power(craft, v),
        };
        let powers = (old.power != new.power).then_some((old, new));
        all.extend(powers.map(|(o, n)| item("VTX power", o, n, level)));
        all.push(item("Pit mode", old.pit, new.pit, |on| on_off(*on).into()));
        let number = |n: &u16| n.to_string();
        let low = |v: &Vtx| u16::from(v.low_power_disarm);
        all.push(item("VTX low power disarm", low(old), low(new), number));
        all.push(item("Pit frequency", old.pit_mhz, new.pit_mhz, number));
    }
    if let (None, Some(new)) = (&from.vtx, &to.vtx) {
        let to = format!("? to {}, {}", place(craft, new), power(craft, new));
        all.push(Some(("VTX".into(), to)));
    }
    let spots: Vec<Spot> = Spot::all().collect();
    let of = |spot: &&Spot| spot.profile_kind();
    all.extend(
        spots
            .iter()
            .filter(|s| of(s).is_none())
            .map(|s| number(*s, from, &to, "")),
    );
    let bytes = |v: &Values| v.battery.as_ref().map(|b| b.bytes().to_vec());
    all.extend(hidden(Hidden::Battery, bytes(from), bytes(&to), ""));
    for (p, _) in to.rates.iter() {
        let (old, new) = (with_rates(from, *p), with_rates(&to, *p));
        let whose = format!(", profile {}", shown(*p));
        let rates = spots.iter().filter(|s| of(s) == Some(true));
        all.extend(rates.map(|s| number(*s, &old, &new, &whose)));
        let bytes = |v: &Values| v.rates.get(*p).map(|r| r.bytes().to_vec());
        all.extend(hidden(Hidden::Rates, bytes(from), bytes(&to), &whose));
    }
    for (p, _) in to.pids.iter() {
        let (old, new) = (with_pids(from, *p), with_pids(&to, *p));
        let whose = format!(", profile {}", shown(*p));
        let pids = spots.iter().filter(|s| of(s) == Some(false));
        all.extend(pids.map(|s| number(*s, &old, &new, &whose)));
        let bytes = |v: &Values| v.pids.get(*p).map(|r| r.bytes().to_vec());
        all.extend(hidden(Hidden::Pids, bytes(from), bytes(&to), &whose));
    }
    all.push(item(
        "Rate profile",
        from.rate_profile,
        to.rate_profile,
        profile,
    ));
    all.push(item(
        "PID profile",
        from.pid_profile,
        to.pid_profile,
        profile,
    ));
    let all: Vec<Item> = all.into_iter().flatten().collect();
    if all.is_empty() {
        // written, so it is on the page, whatever it is
        let name = |p: &Part| (p.label(), "other values".into());
        return parts.iter().map(name).collect();
    }
    all
}

/// The bytes that no row of this service changes: another program did, and the way back takes them along.
fn hidden(
    kind: Hidden,
    old: Option<Vec<u8>>,
    new: Option<Vec<u8>>,
    whose: &str,
) -> Vec<Option<Item>> {
    let new = new.unwrap_or_default();
    let old = old.unwrap_or_default();
    let mut all: Vec<Item> = vec![];
    for i in (0..new.len()).filter(|i| old.get(*i) != Some(&new[*i])) {
        let Some((name, wide)) = kind.name(i) else {
            continue;
        };
        let show = |bytes: &[u8]| {
            let number = match wide {
                Some(first) => u16_at(bytes, first),
                None => bytes.get(i).map(|b| u16::from(*b)),
            };
            match number {
                None => "?".into(),
                Some(n) if name == RATES_TYPE => rates_name(n as u8).into(),
                Some(n) => n.to_string(),
            }
        };
        let one = (
            format!("{name}{whose}"),
            format!("{} to {}", show(&old), show(&new)),
        );
        // two bytes of a number are one line
        if !all.contains(&one) {
            all.push(one);
        }
    }
    all.into_iter().map(Some).collect()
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
    let show = |n: &Option<u16>| n.map_or("?".into(), |n| spot.show(n));
    let what = format!("{}{whose}", spot.label());
    item(&what, from.get(spot), to.get(spot), show)
}

#[cfg(test)]
#[path = "list_tests.rs"]
mod tests;
