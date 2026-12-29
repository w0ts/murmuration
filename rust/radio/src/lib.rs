//! Who has the goggles' radio: DJI, or one of our receivers, never two at once. The design is in STAGE-D.md.
//!
//! In each round a [`Look`] is filled with what there is, and the [`Switch`] says what is to be written. What allows a request
//! are the look's proofs. They cannot be made otherwise, nor kept for the next round:
//!
//! ```compile_fail,E0451
//! use home_radio::{Holds, Look, Rx};
//! fn made_up(look: &Look) -> Holds<'_> { Holds { rx: Rx(0), _look: look } }
//! ```
//! ```compile_fail,E0505
//! use home_radio::Look;
//! fn kept(look: Look) { let proof = look.not_armed(); drop(look); drop(proof); }
//! ```
//! ```compile_fail,E0382
//! use home_radio::NotArmed;
//! fn twice(proof: NotArmed<'_>) { drop(proof); drop(proof); }
//! ```
//! A switch cannot be copied, so the one before a request is gone, and a request is made only here:
//! ```compile_fail,E0599
//! use home_radio::Switch;
//! fn two(switch: Switch) -> (Switch, Switch) { (switch.clone(), switch) }
//! ```
//! ```compile_fail,E0451
//! use home_radio::{Request, Want};
//! fn request(want: Want) -> Request { Request { want, first: true } }
//! ```
//! ```compile_fail,E0624
//! use home_radio::{Next, Request};
//! fn at_once(next: &Next) -> Request { Request::start(1, next, todo!(), todo!(), todo!()) }
//! ```
//! Stopping needs that nothing is armed, or the user's answer:
//! ```compile_fail,E0061
//! use home_radio::Switch;
//! fn just_stop(switch: Switch) { let _ = switch.stop(0); }
//! ```
//! Only a scan or a look needs neither, and nobody can call a channel one:
//! ```compile_fail,E0451
//! use home_radio::{ScanOrLook, Target};
//! fn channel(asked: &Target) -> ScanOrLook<'_> { ScanOrLook { _asked: asked } }
//! ```

mod look;
mod request;
mod switch;
mod want;

#[cfg(test)]
mod orders;

pub use look::{AllFree, Armed, Gone, Holds, Lets, Link, Look, NotArmed, Place, Reason, SameLink, Sure};
pub use request::{Because, Next, Request, ScanOrLook, Stop, StopAnyway, StopArmed};
pub use switch::{Choice, Ended, Failure, Pending, Phase, Step, Switch, CALM_MS, START_MS, STOP_MS};
pub use want::{Channel, Disk, Rx, Target, Want};
