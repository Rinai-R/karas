//! Working with this computer's sessions from another device, such as a phone, and with those of
//! another computer from this one.

pub mod computers;
pub mod desk;
pub mod dial;
mod direct;
#[cfg(any(test, feature = "testing"))]
pub mod fake_relay;
mod guard;
pub mod link;
pub mod noise;
pub mod notes;
mod pages;
pub mod pairing;
pub mod phones;
mod pictures;
mod ports;
pub mod sketches;
pub mod streams;
pub mod told;
pub mod wire;
pub mod work;
