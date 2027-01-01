//! What a change needs before it is done for a browser. Who may ask at all is the web server's to say (os/plugins/airdrop/src/door.rs),
//! and with a drone about nothing of a guest without the password comes this far (`May::Read`).
//!
//! Who is logged in, or on the cable, changes everything, always: beside any receiver, and whatever flies.
//! What is refused here is refused to guests, and the right password makes one
//! known for the change that it came with: [`refused`] is the only place that asks.

use super::{service, streaming, May, HOLDS, JOINS, LOG_IN, MOVES, NEW_LINKS};
use crate::behind::{BLUR, DARKNESS, THROUGH};
use crate::fleet::Fleet;
use crate::home::{Home, Place, Typed, Wish};
use crate::parts::{BEHIND, FONTS, HOME, SOUNDS, UPDATE_BLOCKER};
use crate::plugins;
use crate::recordings::Wish as OfClip;
use crate::remote;
use crate::services::{Service, BACKPACK, FOLDER, NETWORK, PC, SHARE, TV};

/// Why a row is refused to a guest while a receiver of ours runs
pub const RECEIVES: &str = "Receiver on";
/// They work with a drone or its remote control
const FOR_DRONES: [&str; 2] = ["betaflight", BACKPACK];
/// AirPlay's "Pairing code": without it anybody in the network shows a picture on the goggles
const CODE: (&str, &str) = ("airplay", "code");
/// The settings that count beside a receiver, by part and key. Those of Display and Sound are with Home, or with a part of their own (parts::OWN)
const BESIDE: [(&str, &str); 25] = [
    (HOME, BLUR),
    (HOME, DARKNESS),
    (HOME, THROUGH),
    (HOME, "background"),
    (BEHIND, "picture"),
    (HOME, "volume"),
    (SOUNDS, "volume"),
    (HOME, "start_sound"),
    ("core.display", "status_icons"),
    (HOME, "bf_font"),
    (FONTS, "bf_font"),
    (HOME, "inav_font"),
    (FONTS, "inav_font"),
    (HOME, "goggles_font"),
    (FONTS, "goggles_font"),
    ("analog", "click_filter"),
    ("analog", "channel_filter"),
    ("analog", "weak_picture"),
    ("analog", "temporal_filter"),
    ("analog", "noise_level"),
    ("analog", "sharpness"),
    ("analog", "grain_filter"),
    ("analog", "grain_level"),
    ("analog", "cross_colour"),
    ("open_ofdm", "look"),
];
/// Switched on, or with each start, these let others in: to the recordings, to the picture, and with a picture of their own
const OPENS: [&str; 3] = [FOLDER, PC, "airplay"];
/// Of a service's rows: these forget something, and the goggles do not ask
const FORGET: [&str; 2] = ["forget", "clear"];
/// SMB share's "Write access"
const CHANGES: &str = "changes";
/// The list of drones is kept with the settings of all of them: those are no drone's
pub(super) const KEEPS: [Place; 4] = [Place::Receivers, Place::Part, Place::General, Place::Group];

/// A plain setting: the page may keep a guest's password for it. All else is what the goggles' buttons do, and it is typed each time
fn is_setting(h: &Home, place: Place, at: usize, wish: &Wish) -> bool {
    let of_drone = service(h, place, at).is_some_and(|s| FOR_DRONES.contains(&&*s.id));
    match wish {
        Wish::Set(..) | Wish::KeepOsd(_) | Wish::Tones(_) | Wish::OwnLook(_) | Wish::Region(_) | Wish::Leave => true,
        Wish::Keep(_) => KEEPS.contains(&place),
        Wish::Type { typed, .. } => !matches!(typed, Typed::Name | Typed::RadioName) && !of_drone,
        Wish::Ask { what: "press", a, .. } => service(h, place, at).is_some_and(|s| match &*s.id {
            NETWORK => a.starts_with(JOINS) || MOVES.iter().any(|(id, _)| id == a),
            id => id == SHARE && NEW_LINKS.contains(&&**a) || streaming::is_tv(s, a),
        }),
        Wish::Ask { .. } => !of_drone,
        _ => false,
    }
}

/// A receiver locks no page: each row says for itself whether it counts beside one, see [`is_free_beside`]
pub fn settled(may: May) -> May {
    match may {
        May::Beside => May::Change,
        May::BesideSure => May::Sure,
        May::BesideKept => May::Kept,
        May::BesideProven => May::Proven,
        other => other,
    }
}

/// Whether all of it may be done beside a receiver of ours by a guest: the wearer may be in flight, and nobody knows
/// whether an Analog drone is armed. What is not named here is refused, and so is a setting that comes tomorrow. Of these none starts the
/// picture anew, takes the radio, or hides the battery or the signal
pub fn is_free_beside(h: &Home, wishes: &[Wish]) -> bool {
    wishes.iter().all(|w| match w {
        Wish::Leave | Wish::Tones(_) | Wish::OwnLook(_) => true,
        Wish::Set(part, all) => {
            let id = h.parts.list.get(*part).map(|p| &*p.id);
            id.is_some_and(|id| all.iter().all(|(key, _)| BESIDE.contains(&(id, key))))
        }
        // where the signs are and how large; not which, and not "OSD timeout"
        Wish::KeepOsd(set) => set.is_only_moved_from(&h.osd),
        // "Show on Home"
        Wish::Keep(fleet) => Fleet { hidden: h.fleet.hidden, ..(**fleet).clone() } == h.fleet,
        _ => false,
    })
}

/// Whether it is one of those that the goggles' buttons do, see [`is_setting`]
pub fn is_as_the_buttons(h: &Home, place: Place, at: usize, wishes: &[Wish]) -> bool {
    !wishes.iter().all(|w| is_setting(h, place, at, w))
}

/// Not for a guest of a trusted network without the password, which is typed each time: power, deleting, pairing and the drones, whose
/// rules count for the radio, and which TV shows the picture; nor what opens a door ([`is_door`]). Nor has he the goggles' buttons on the
/// page "Screen" (os/plugins/airdrop/src/serve.rs)
fn is_for_known(h: &Home, place: Place, at: usize, wishes: &[Wish]) -> bool {
    let is_kept = |w: &Wish| match w {
        Wish::Region(_) => true,
        // a guest does not let DJI's updater run again
        Wish::Set(part, _) => h.parts.list.get(*part).is_some_and(|p| p.id == UPDATE_BLOCKER),
        _ => false,
    };
    is_as_the_buttons(h, place, at, wishes) || wishes.iter().any(is_kept)
}

/// Whether this is refused, and why. Who is logged in, or on the cable, is only asked for the password before a new one
pub(super) fn refused(h: &Home, may: May, place: Place, at: usize, wishes: &[Wish]) -> Option<&'static str> {
    let why = if may < May::Kept { off(h, place, at, wishes) } else { None };
    why.or((may < needs(h, place, at, wishes)).then_some("Password required"))
}

/// Why it is refused to who gives no password. `None`: it is not
pub(super) fn off(h: &Home, place: Place, at: usize, wishes: &[Wish]) -> Option<&'static str> {
    if !h.is_guest {
        return None;
    }
    if h.receives().is_some() && !is_free_beside(h, wishes) {
        return Some(RECEIVES);
    }
    is_closed(h, place, at, wishes).then_some(LOG_IN)
}

fn is_closed(h: &Home, place: Place, at: usize, wishes: &[Wish]) -> bool {
    let is_door = |w: &Wish| is_door(h, place, at, w);
    !wishes.is_empty() && (streaming::is_closed(h, place, at) || is_for_known(h, place, at, wishes) || wishes.iter().any(is_door))
}

/// What lets more people in, or may lock out whose goggles these are: who may watch, the network, the firewall, who may change files, the
/// user name and the goggles' address. A guest types the password for each, as for power and deleting: a browser that somebody left open has
/// the one that is kept (2027-01-01)
fn is_door(h: &Home, place: Place, at: usize, wish: &Wish) -> bool {
    let of_service = || service(h, place, at).is_some_and(|s| OPENS.contains(&&*s.id));
    need(h, place, at, wish) >= May::Sure || matches!(wish, Wish::Ask { what: "on" | "power_on", .. } if of_service())
}

/// Of a service: who may watch, how the goggles are reached, which TV shows the picture, what works with a drone, and who may change files
fn holds(s: &Service, key: &str) -> bool {
    HOLDS.contains(&&*s.id) || FOR_DRONES.contains(&&*s.id) || s.id == TV || (s.id == FOLDER && key == CHANGES) || (&*s.id, key) == CODE
}

/// Every wish is here: a new one does not compile before somebody has decided who may have it
pub(super) fn need(h: &Home, place: Place, at: usize, wish: &Wish) -> May {
    let sure = |is: bool| if is { May::Sure } else { May::Change };
    let of_service = |key: &str| sure(service(h, place, at).is_some_and(|s| holds(s, key)));
    match wish {
        Wish::Type { typed, key, .. } => match typed {
            // the login itself: whoever finds an open browser does not get to keep the goggles
            Typed::Password if h.services.login.as_ref().is_some_and(|l| !l.has_password) => May::Sure,
            Typed::Password => May::Proven,
            Typed::Goggles | Typed::User | Typed::Name | Typed::RadioName => May::Sure,
            Typed::Service => of_service(key),
            Typed::Part(_) => May::Change,
        },
        Wish::Ask { a, .. } => of_service(a),
        Wish::Keep(_) => sure(!KEEPS.contains(&place)),
        Wish::Card(of) => match of {
            OfClip::AskDelete(_) | OfClip::Delete(_) => May::Sure,
            OfClip::Play(_) | OfClip::Open(_) | OfClip::Favourite(_) | OfClip::Share | OfClip::Leave | OfClip::Make(_) | OfClip::MakeBare(_) => May::Change,
        },
        Wish::Clear(on) => sure(*on),
        // power, the drones, their radios and keys, and who gets the card
        Wish::Power(_)
        | Wish::PowerYes(_)
        | Wish::Plugin(..)
        | Wish::Draft(_)
        | Wish::Called(_)
        | Wish::Remember(_)
        | Wish::Afresh(_)
        | Wish::Pair
        | Wish::TakePhoto
        | Wish::MakeKey(_)
        | Wish::KeepKey
        | Wish::DropRadio(_)
        | Wish::CardOverUsb(_)
        | Wish::Region(_)
        // the goggles' display, and who may watch: only in the panel over a page (app: top_panel.rs)
        | Wish::Display(..)
        | Wish::View(_)
        // the user's word that nothing is flying
        | Wish::Disarmed(_)
        | Wish::Make => May::Sure,
        // another page, a word, or what is looked at
        Wish::Go(..)
        | Wish::Enter(..)
        | Wish::Leave
        | Wish::Section(..)
        | Wish::TopPanel
        | Wish::Edit(_)
        | Wish::First
        | Wish::OpenPart(_)
        | Wish::Uncover(_)
        | Wish::Unwatch(_)
        | Wish::ShowLog(_)
        | Wish::OpenLog { .. }
        | Wish::Say(_)
        | Wish::Quiet
        | Wish::Settings
        | Wish::Service(_)
        | Wish::More
        | Wish::LookAtCard
        | Wish::About(_)
        | Wish::HomeAt(_)
        | Wish::Redraw
        | Wish::ShowPicture
        | Wish::LeavePlayer
        | Wish::BarSay(_)
        | Wish::Receiver(_)
        | Wish::Warn(_)
        // plain settings
        | Wish::KeepOsd(_)
        | Wish::Tones(_)
        | Wish::OwnLook(_)
        | Wish::Set(..)
        | Wish::Adjust(..)
        // receivers and programs: as all but the plain settings, they want a login by `is_as_the_buttons`
        | Wish::Scan(_)
        | Wish::Look
        | Wish::EndLink(_)
        | Wish::Program(..)
        | Wish::Press(..)
        | Wish::Start(_)
        | Wish::ScanFirst(_)
        | Wish::DjiLegacy
        | Wish::StartAgain
        | Wish::Channels(_)
        | Wish::PressTile
        | Wish::Lift(_)
        | Wish::Replay
        | Wish::Tune(_)
        | Wish::StopToPlay(..)
        | Wish::PlayOn => May::Change,
    }
}

/// How sure the web server has to be of who asks. Each change of a guest brings the password: over Wi-Fi a press
/// needs it. For plain settings the page asks him once and keeps it for a while, for all else each time
pub(super) fn needs(h: &Home, place: Place, at: usize, wishes: &[Wish]) -> May {
    let is_of_guest = h.is_guest && wishes.iter().any(|w| *w != Wish::Leave);
    let least = match is_of_guest {
        true if is_closed(h, place, at, wishes) => May::Proven,
        false if !is_for_known(h, place, at, wishes) => May::Change,
        _ => May::Sure,
    };
    wishes.iter().map(|w| need(h, place, at, w)).fold(least, May::max)
}

/// What the browser asks before it: the goggles have no question of their own for these
pub(super) fn question(h: &Home, place: Place, at: usize, wishes: &[Wish]) -> Option<&'static str> {
    wishes.iter().find_map(|w| match w {
        Wish::Ask { what: "press", a, .. } if FORGET.contains(&&**a) => Some("Cannot be undone"),
        Wish::Clear(true) => Some("Oldest recordings are deleted"),
        Wish::Plugin(id, false) if id == plugins::SERVICES => Some("Web page off after restart"),
        w => remote::cuts(h, place, at, w).map(|_| "Connection may close"),
    })
}
