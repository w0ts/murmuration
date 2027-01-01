//! Which drone of the list is on, for the settings that it keeps for itself (own_set.rs).
//!
//! The craft name first, when one drone of the running receiver has it. Then the tile that was started. A channel alone is never a drone: a
//! guest may fly on it. One that has another craft name than the drone says is never it. When it is not clear it is none, and the common
//! values count.

use crate::channels::Source;
use crate::fleet::{Craft, Fleet};
use crate::own_name::OwnName;
use crate::own_set::What;

/// `running`: what is received, with the name of the tile. `name`: what the drone calls itself
pub fn which(fleet: &Fleet, running: &Craft, name: Option<OwnName>) -> Option<usize> {
    if running.source == Source::Dji {
        return None;
    }
    let of_receiver = |c: &Craft| c.source == running.source;
    let only = |is: &dyn Fn(&Craft) -> bool| {
        let mut all = fleet.crafts.iter().enumerate().filter(|(_, c)| of_receiver(c) && is(c));
        all.next().filter(|_| all.next().is_none()).map(|(i, _)| i)
    };
    let has_name = |c: &Craft| name.is_some() && c.own_name == name;
    let is_tile = |c: &Craft| !running.name.is_empty() && c.name == running.name;
    if fleet.crafts.iter().any(|c| of_receiver(c) && has_name(c)) {
        return only(&has_name).or_else(|| only(&|c| has_name(c) && is_tile(c)));
    }
    let may_be = |c: &Craft| name.is_none() || c.own_name.is_none();
    // changed to another channel in flight it is still that one
    let tile = only(&|c| is_tile(c) && c.channel == running.channel).or_else(|| only(&is_tile));
    tile.filter(|i| may_be(&fleet.crafts[*i]))
}

/// The craft name that counts for a run of the receiver: the first one of each link. Two drones that take turns do not turn the picture back and
/// forth
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Named {
    pub name: Option<OwnName>,
    /// Its link has not ended
    goes_on: bool,
}

impl Named {
    /// As the receiver starts
    pub fn begin(heard: Option<OwnName>) -> Self {
        Self { name: heard, goes_on: heard.is_some() }
    }

    /// `None`: silent for some seconds (own_name.rs). The last name still counts: the telemetry has gaps, and the drone is the same
    pub fn hears(self, heard: Option<OwnName>) -> Self {
        match heard {
            None => Self { goes_on: false, ..self },
            Some(_) if self.goes_on => self,
            Some(_) => Self::begin(heard),
        }
    }
}

/// The drone that is on, as the pages show it
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct On {
    /// Its number in the list
    pub at: usize,
    pub name: String,
    /// What it keeps for itself
    pub has: [bool; 3],
    /// Its bandwidth counts from the next start: it was recognised after this one
    pub waits: bool,
}

pub const ALL_DRONES: &str = "All drones";

/// Whose settings are shown and changed
pub fn whose(on: Option<&On>, what: Option<What>) -> &str {
    on.filter(|on| what.is_some_and(|w| on.has[w as usize])).map_or(ALL_DRONES, |on| &on.name)
}

#[cfg(test)]
#[path = "on_now_test.rs"]
mod tests;
