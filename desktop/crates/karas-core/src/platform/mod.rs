//! What differs between macOS, Linux and Windows. Each of them has the same functions here, so that
//! nothing else has to ask which one it runs on.

#[cfg(not(target_os = "macos"))]
mod changes;
#[cfg(target_os = "macos")]
mod kqueue;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod processes;
#[cfg(target_os = "macos")]
mod replace;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(not(target_os = "macos"))]
pub(crate) use changes::Queue;
#[cfg(target_os = "macos")]
pub(crate) use kqueue::Queue;
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(not(target_os = "macos"))]
pub(crate) use processes::{age_of, parents, processes};
#[cfg(target_os = "macos")]
pub use replace::{Fetched, Installed};
#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

/// What ended a wait for changes of files.
pub(crate) enum Woken {
    Changed,
    Stopped,
}

/// A program that waits for connections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Listener {
    pub pid: i32,
    pub program: String,
    pub port: u16,
}

/// The app this program runs from, if a newer one may take its place. That is only so on macOS.
#[cfg(not(target_os = "macos"))]
pub enum Installed {}

#[cfg(not(target_os = "macos"))]
pub struct Fetched {
    pub version: String,
    never: std::convert::Infallible,
}

#[cfg(not(target_os = "macos"))]
impl Installed {
    pub fn this() -> Option<Self> {
        None
    }

    pub fn fetch(&self, _: &crate::system::updates::Release) -> Result<Fetched, String> {
        match *self {}
    }
}

#[cfg(not(target_os = "macos"))]
impl Fetched {
    pub fn put_in_place(self) -> Result<(), String> {
        match self.never {}
    }
}
