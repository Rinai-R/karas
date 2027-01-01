pub mod activity;
pub mod archive;
pub mod asks;
pub mod blobs;
pub mod briefing;
pub mod config;
pub mod core_setup;
pub mod embed;
pub mod far;
pub mod herdr;
mod hooks;
pub mod i18n;
pub mod live;
mod lock;
pub mod logging;
pub mod memory;
pub mod memory_cli;
pub mod message;
pub mod models;
pub mod openui;
pub mod outbox;
mod open_session;
pub mod prompt;
pub mod remote;
pub mod review;
pub mod review_drafts;
pub mod sender;
pub mod sessions;
pub mod skills;
#[cfg(test)]
mod testing;
pub mod topic;
pub mod topic_cli;
pub mod transcript;
pub mod triggers;
pub mod updates;
pub mod watch;
pub mod workspace;
pub mod workspace_cli;

/// The app people use day to day, as `package-macos.sh` builds it. Every other build is a
/// development one, which can run beside it.
pub const STABLE: bool = option_env!("KARAS_STABLE").is_some();
pub const APP_NAME: &str = if STABLE { "Karas" } else { "Karas Dev" };

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
