pub mod agents;
pub mod bots;
pub mod cli;
pub mod herdr;
pub mod platform;
pub mod remote;
pub mod review;
pub mod sessions;
pub mod system;
pub mod transcript;
#[cfg(test)]
mod testing;

/// The app people use day to day, as `package-macos.sh` builds it. Every other build is a
/// development one, which can run beside it.
pub const STABLE: bool = option_env!("KARAS_STABLE").is_some();
pub const APP_NAME: &str = if STABLE { "Karas" } else { "Karas Dev" };

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
